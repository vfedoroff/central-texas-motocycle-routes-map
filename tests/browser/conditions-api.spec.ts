import { test, expect } from './fixtures';

const SAMPLE_BACKEND_CONDITIONS = {
  schema_version: 1,
  updated_at: '2026-12-16T18:30:00Z',
  updated_label: '12:30 PM CT',
  source: 'TxDOT DriveTexas',
  stale: false,
  total: 1,
  alerts: [
    {
      id: 'abc1234567890001',
      road: 'RM 336',
      type: 'C',
      severity: 'warning',
      seal: true,
      from: 'Leakey',
      to: 'PR 41',
      desc: 'Chip seal operations near north switchbacks',
      detour: false,
      lat: 29.73,
      lon: -99.75,
      route_ids: ['the-three-twisted-sisters-circuit'],
    },
  ],
  features: [
    {
      type: 'Feature',
      geometry: {
        type: 'LineString',
        coordinates: [[-99.75, 29.72], [-99.75, 29.74]],
      },
      properties: {
        id: 'abc1234567890001',
        road: 'RM 336',
        type: 'C',
        severity: 'warning',
        seal: true,
        from: 'Leakey',
        to: 'PR 41',
        desc: 'Chip seal operations near north switchbacks',
        detour: false,
        route_ids: ['the-three-twisted-sisters-circuit'],
      },
    },
  ],
};

test('makes zero conditions requests on initial /map/ load when alerts are off', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  let backendCalls = 0;
  let txdotCalls = 0;
  await page.route('**/api/v1/conditions', async (route) => {
    backendCalls += 1;
    await route.abort();
  });
  await page.route('**/HCRS_CC/FeatureServer/1/query**', async (route) => {
    txdotCalls += 1;
    await route.abort();
  });

  await page.goto('/map/');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await expect(panel.locator('.results-list')).toBeVisible();
  await page.waitForTimeout(300);

  expect(backendCalls).toBe(0);
  expect(txdotCalls).toBe(0);
});

test('uses /api/v1/conditions, links route_ids, and reuses localStorage cache across reload', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  let backendCalls = 0;
  await page.route('**/api/v1/conditions', async (route) => {
    backendCalls += 1;
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { ETag: '"cond-test-etag-1"' },
      body: JSON.stringify(SAMPLE_BACKEND_CONDITIONS),
    });
  });

  await page.goto('/map/?kind=route&id=the-three-twisted-sisters-circuit');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await expect(panel.locator('.detail-title')).toBeVisible();

  // Zero calls until Road alerts are actually requested
  expect(backendCalls).toBe(0);

  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  await page.locator('.map-layer-bar .layer-pill', { hasText: 'Road alerts' }).click();
  await expect.poll(() => backendCalls).toBe(1);

  const condBox = panel.locator('.detail-conditions-box');
  await expect(condBox).toBeVisible();
  await expect(condBox).toContainText('RM 336');
  await expect(condBox).toContainText('CHIP SEAL');
  const detailSourceLink = condBox.locator('.detail-condition-meta a', { hasText: 'TxDOT DriveTexas' });
  await expect(detailSourceLink).toHaveAttribute('href', 'https://drivetexas.org');
  await expect(detailSourceLink).toHaveAttribute('rel', 'noopener noreferrer');

  // Focus the alert on the map and click its marker to verify popup source link
  await condBox.locator('.btn-focus-condition').click();
  if (isMobile) {
    await page.waitForTimeout(450);
  }
  const warnMarker = page.locator('.condition-warn-icon').first();
  await expect(warnMarker).toBeVisible();
  await warnMarker.click();
  const popupSourceLink = page.locator('.maplibregl-popup .condition-popup-source a', { hasText: 'TxDOT DriveTexas' });
  await expect(popupSourceLink).toHaveAttribute('href', 'https://drivetexas.org');
  await expect(popupSourceLink).toHaveAttribute('rel', 'noopener noreferrer');

  // Reloading within the 15-minute client cache must hydrate immediately with 0 backend requests
  await page.reload();
  await expect(panel.locator('.detail-title')).toBeVisible();
  await expect(condBox).toBeVisible();
  await expect(condBox).toContainText('RM 336');
  expect(backendCalls).toBe(1);
});

test('sends If-None-Match for expired cache and refreshes timestamp on 304 Not Modified', async ({ page, isMobile }) => {
  const staleFetchedAt = Date.now() - 20 * 60 * 1000;
  await page.addInitScript(({ cached, ts }) => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
    if (!localStorage.getItem('ride_atlas_conditions_cache_v1')) {
      localStorage.setItem('ride_atlas_conditions_cache_v1', JSON.stringify({
        version: 1,
        apiBaseUrl: '/api/v1',
        fetchedAt: ts,
        etag: '"cond-cached-1"',
        updatedLabel: cached.updated_label,
        alerts: cached.alerts,
        features: cached.features,
      }));
    }
  }, { cached: SAMPLE_BACKEND_CONDITIONS, ts: staleFetchedAt });

  let seenIfNoneMatch: string | undefined;
  await page.route('**/api/v1/conditions', async (route) => {
    seenIfNoneMatch = route.request().headers()['if-none-match'];
    await route.fulfill({
      status: 304,
      headers: { ETag: '"cond-cached-1"' },
      body: '',
    });
  });

  await page.goto('/map/');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await panel.getByRole('tab', { name: 'Alerts' }).click();

  await expect.poll(() => seenIfNoneMatch).toBe('"cond-cached-1"');
  await expect(panel.locator('.conditions-panel')).toContainText('RM 336');
  await expect.poll(() => page.evaluate(() => {
    const raw = localStorage.getItem('ride_atlas_conditions_cache_v1');
    return raw ? JSON.parse(raw).fetchedAt : 0;
  })).toBeGreaterThan(staleFetchedAt);
});

test('falls back to TxDOT on 503 Retry-After and skips /api/v1/conditions during cooldown', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  let backendCalls = 0;
  let txdotCalls = 0;
  await page.route('**/api/v1/conditions', async (route) => {
    backendCalls += 1;
    await route.fulfill({
      status: 503,
      contentType: 'application/json',
      headers: { 'Retry-After': '300' },
      body: JSON.stringify({ error: 'budget_guard_active', message: 'Daily limit reached' }),
    });
  });
  await page.route('**/HCRS_CC/FeatureServer/1/query**', async (route) => {
    txdotCalls += 1;
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        type: 'FeatureCollection',
        features: [
          {
            type: 'Feature',
            geometry: {
              type: 'LineString',
              coordinates: [[-98.70, 30.40], [-98.71, 30.41]],
            },
            properties: {
              CNSTRNT_TYPE_CD: 'Z',
              RTE_NM: 'FM1431',
              COND_LMT_FROM_DSCR: 'Marble Falls',
              COND_LMT_TO_DSCR: 'Balcones',
              COND_DSCR: 'Road closed for culvert replacement',
              CNSTRNT_DETOUR_FLAG: 'Y',
            },
          },
        ],
      }),
    });
  });

  await page.goto('/map/');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await panel.getByRole('tab', { name: 'Alerts' }).click();
  await expect.poll(() => backendCalls).toBe(1);
  await expect.poll(() => txdotCalls).toBe(1);
  await expect(panel.locator('.conditions-panel')).toContainText('FM1431');
  await expect(panel.locator('.conditions-panel')).toContainText('CLOSED');
  const txdotCardLink = panel.locator('.conditions-panel .condition-card .condition-meta a', { hasText: 'TxDOT DriveTexas' });
  await expect(txdotCardLink).toHaveAttribute('href', 'https://drivetexas.org');

  // Even if cached alerts are cleared, active Retry-After cooldown skips /api/v1/conditions completely
  await page.evaluate(() => localStorage.removeItem('ride_atlas_conditions_cache_v1'));
  await page.reload();
  await panel.getByRole('tab', { name: 'Alerts' }).click();
  await expect.poll(() => txdotCalls).toBe(2);
  expect(backendCalls).toBe(1);
});

test('merges curated /data/manual-conditions.json alerts and hides expired advisories', async ({ page, isMobile }) => {
  await page.route('**/api/v1/conditions', async (route) => {
    await route.abort();
  });

  await page.route('**/HCRS_CC/FeatureServer/1/query**', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        type: 'FeatureCollection',
        features: [],
      }),
    });
  });

  await page.route('**/data/manual-conditions.json', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        advisories: [
          {
            id: 'active-willow-city-culvert',
            road: 'Willow City Loop',
            type: 'C',
            severity: 'info',
            seal: false,
            from: 'TX-16',
            to: 'FM 1323',
            desc: 'County crew grading north crossing gravel.',
            detour: false,
            lat: 30.4374,
            lon: -98.8486,
            route_ids: ['willow-city-loop-enchanted-rock-run'],
            source: 'curated',
            source_label: 'Gillespie County Road Dept',
            source_url: 'https://www.gillespiecounty.org/',
            verified_on: '2026-12-16',
            valid_until: '2099-12-31',
          },
          {
            id: 'expired-county-notice',
            road: 'CR 308',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: 'Gate A',
            to: 'Gate B',
            desc: 'Expired winter closure should stay hidden.',
            detour: false,
            route_ids: [],
            source: 'curated',
            source_label: 'Old County Notice',
            verified_on: '2020-01-01',
            valid_until: '2020-01-15',
          },
        ],
      }),
    });
  });

  await page.goto('/map/');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await panel.getByRole('tab', { name: 'Alerts' }).click();

  const condPanel = panel.locator('.conditions-panel');
  await expect(condPanel).toContainText('Willow City Loop');
  await expect(condPanel).toContainText('County crew grading north crossing gravel.');
  const cardSourceLink = condPanel.locator('.condition-meta a', { hasText: 'Gillespie County Road Dept' });
  await expect(cardSourceLink).toHaveAttribute('href', 'https://www.gillespiecounty.org/');
  await expect(cardSourceLink).toHaveAttribute('rel', 'noopener noreferrer');
  await expect(condPanel).toContainText('Verified 2026-12-16 · valid thru 2099-12-31');
  await expect(condPanel).not.toContainText('CR 308');
  await expect(condPanel).not.toContainText('Expired winter closure');

  // Toggle conditions overlay on and focus the alert to verify map popup source + verified date
  await condPanel.locator('.checkbox-conditions').check();
  await condPanel.locator('.condition-card', { hasText: 'Willow City Loop' }).click();
  if (isMobile) {
    await page.waitForTimeout(450);
  }
  const curatedMarker = page.locator('.condition-warn-icon').first();
  await expect(curatedMarker).toBeVisible();
  await curatedMarker.click();
  const popupSource = page.locator('.maplibregl-popup .condition-popup-source');
  await expect(popupSource.locator('a', { hasText: 'Gillespie County Road Dept' })).toHaveAttribute(
    'href',
    'https://www.gillespiecounty.org/',
  );
  await expect(popupSource).toContainText('Verified 2026-12-16');

  // Route details box also displays linked curated source and verified date
  await page.goto('/map/?kind=route&id=willow-city-loop-enchanted-rock-run');
  await expect(panel.locator('.detail-title')).toBeVisible();
  const detailBox = panel.locator('.detail-conditions-box');
  await expect(detailBox).toBeVisible();
  const detailCuratedLink = detailBox.locator('.detail-condition-meta a', { hasText: 'Gillespie County Road Dept' });
  await expect(detailCuratedLink).toHaveAttribute('href', 'https://www.gillespiecounty.org/');
  await expect(detailBox).toContainText('Verified 2026-12-16');
});
