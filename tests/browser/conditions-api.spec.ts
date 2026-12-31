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

test('alerts default on and ?layers=routes,places suppresses initial conditions requests', async ({ page, isMobile }) => {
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
    await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ schema_version: 1, updated_at: '2026-12-16T18:30:00Z', updated_label: '12:30 PM CT', source: 'TxDOT DriveTexas', stale: false, total: 0, alerts: [], features: [] }) });
  });
  await page.route('**/HCRS_CC/FeatureServer/1/query**', async (route) => {
    txdotCalls += 1;
    await route.abort();
  });

  // Explicit layers without alerts suppresses conditions requests
  await page.goto('/map/?layers=routes,places');
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await expect(panel.locator('.results-list')).toBeVisible();
  await page.waitForTimeout(300);

  expect(backendCalls).toBe(0);
  expect(txdotCalls).toBe(0);

  // Default /map/ load has alerts ON and fetches /api/v1/conditions automatically
  await page.goto('/map/');
  await expect(panel.locator('.results-list')).toBeVisible();
  await expect.poll(() => backendCalls).toBeGreaterThanOrEqual(1);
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

  // Selecting a route automatically fetches /api/v1/conditions once and reveals matching alerts on the map
  await expect.poll(() => backendCalls).toBe(1);

  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const condBox = panel.locator('.detail-conditions-box');
  await expect(condBox).toBeVisible();
  await expect(condBox).toContainText('RM 336');
  await expect(condBox).toContainText('CHIP SEAL');
  const detailSourceLink = condBox.locator('.detail-condition-meta a', { hasText: 'TxDOT DriveTexas' });
  await expect(detailSourceLink).toHaveAttribute('href', 'https://drivetexas.org');
  await expect(detailSourceLink).toHaveAttribute('rel', 'noopener noreferrer');

  const warnMarker = page.locator('.condition-warn-icon').first();
  await expect(warnMarker).toBeVisible();

  // Focus the alert on the map and verify it stays zoomed in on the road with popup open after 600ms
  await condBox.locator('.btn-focus-condition').click();
  await page.waitForTimeout(600);

  const viewState = await page.evaluate(() => {
    const container = document.getElementById('map-canvas') as any;
    const map = container?._rideAtlasAdapter?.map;
    if (!map) return null;
    const c = map.getCenter();
    return { zoom: map.getZoom(), lng: c.lng, lat: c.lat };
  });
  expect(viewState).not.toBeNull();
  expect(viewState!.zoom).toBeGreaterThanOrEqual(11.5);
  expect(Math.abs(viewState!.lng - (-99.75))).toBeLessThan(0.05);
  expect(Math.abs(viewState!.lat - 29.73)).toBeLessThan(0.05);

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

  // Toggle conditions overlay on and focus the alert to verify map popup opens with source + verified date
  await condPanel.locator('.checkbox-conditions').check();
  await condPanel.locator('.condition-card', { hasText: 'Willow City Loop' }).click();
  if (isMobile) {
    await page.waitForTimeout(450);
  }
  const curatedMarker = page.locator('.condition-warn-icon').first();
  await expect(curatedMarker).toBeVisible();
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

test('clicking alert pins, dashed alert lines, keyboard activation, and panning preserve details popup', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  await page.route('**/api/v1/conditions', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-16T18:30:00Z',
        updated_label: '12:30 PM CT',
        source: 'TxDOT DriveTexas',
        stale: false,
        total: 2,
        alerts: [
          {
            id: 'alert-us87',
            road: 'US 87',
            type: 'C',
            severity: 'warning',
            seal: true,
            from: 'Eden',
            to: 'Brady',
            desc: 'Seal coat operations on eastbound lane',
            detour: false,
            lat: 30.45,
            lon: -98.55,
            route_ids: [],
          },
          {
            id: 'alert-us83',
            road: 'US 83',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: 'Menard',
            to: 'Kimble',
            desc: 'Bridge deck repair closure',
            detour: true,
            lat: 30.35,
            lon: -98.35,
            route_ids: [],
          },
        ],
        features: [
          {
            type: 'Feature',
            geometry: {
              type: 'LineString',
              coordinates: [[-98.70, 30.45], [-98.55, 30.45], [-98.40, 30.45]],
            },
            properties: {
              id: 'alert-us87',
              road: 'US 87',
              type: 'C',
              severity: 'warning',
              seal: true,
              from: 'Eden',
              to: 'Brady',
              desc: 'Seal coat operations on eastbound lane',
              detour: false,
              route_ids: [],
            },
          },
          {
            type: 'Feature',
            geometry: {
              type: 'LineString',
              coordinates: [[-98.45, 30.35], [-98.35, 30.35], [-98.25, 30.35]],
            },
            properties: {
              id: 'alert-us83',
              road: 'US 83',
              type: 'Z',
              severity: 'critical',
              seal: false,
              from: 'Menard',
              to: 'Kimble',
              desc: 'Bridge deck repair closure',
              detour: true,
              route_ids: [],
            },
          },
        ],
      }),
    });
  });

  await page.goto('/map/');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  await page.locator('.btn-map-layers').click();
  const alertsToggle = page.locator('#map-layers-popover label', { hasText: 'Road Alerts' }).locator('input');
  await expect(alertsToggle).toBeChecked();
  await page.locator('.btn-map-layers').click();
  if (isMobile) {
    await page.locator('.btn-toggle-view').click();
    await page.waitForTimeout(450);
  }
  const markers = page.locator('.condition-warn-icon');
  await expect(markers).toHaveCount(2);

  const firstMarker = markers.nth(0);
  const secondMarker = markers.nth(1);
  await expect(firstMarker).toBeVisible();
  await expect(secondMarker).toBeVisible();

  // 1. Clicking first marker opens its details popup
  await firstMarker.click();
  const popups = page.locator('.maplibregl-popup');
  await expect(popups).toHaveCount(1);
  await expect(popups.first()).toContainText('US 87');
  await expect(popups.first()).toContainText('Eden → Brady');
  await expect(popups.first()).toContainText('Seal coat operations on eastbound lane');
  await expect(popups.first().locator('.condition-popup-source a', { hasText: 'TxDOT DriveTexas' })).toHaveAttribute(
    'href',
    'https://drivetexas.org',
  );

  // 2. Clicking the same marker again toggles the popup closed
  await firstMarker.click();
  await expect(popups).toHaveCount(0);

  // 3. Opening first marker then clicking second marker replaces the popup (never duplicates)
  await firstMarker.click();
  await expect(popups).toHaveCount(1);
  await secondMarker.click();
  await expect(popups).toHaveCount(1);
  await expect(popups.first()).toContainText('US 83');
  await expect(popups.first()).toContainText('Bridge deck repair closure');

  // 4. Keyboard Enter on focused marker toggles/opens popup cleanly
  await secondMarker.click();
  await expect(popups).toHaveCount(0);
  await firstMarker.focus();
  await page.keyboard.press('Enter');
  await expect(popups).toHaveCount(1);
  await expect(popups.first()).toContainText('US 87');

  // 5. Panning the map keeps the open alert popup visible
  const mapBox = await page.locator('#map-canvas').boundingBox();
  expect(mapBox).not.toBeNull();
  const panStartX = mapBox!.x + mapBox!.width * 0.65;
  const panStartY = mapBox!.y + mapBox!.height * 0.25;
  await page.mouse.move(panStartX, panStartY);
  await page.mouse.down();
  await page.mouse.move(panStartX + 45, panStartY + 25, { steps: 5 });
  await page.mouse.up();
  await page.waitForTimeout(300);
  await expect(popups).toHaveCount(1);
  await expect(popups.first()).toContainText('US 87');

  // Close current popup cleanly before testing dashed line click
  await popups.first().locator('.maplibregl-popup-close-button').click();
  await expect(popups).toHaveCount(0);

  // 6. Clicking a dashed road-alert line away from the triangle marker opens its popup
  const linePoint = await page.evaluate(() => {
    const container = document.getElementById('map-canvas') as any;
    const map = container && container._rideAtlasAdapter && container._rideAtlasAdapter.map;
    if (!map) return null;
    const rect = container.getBoundingClientRect();
    const p = map.project([-98.65, 30.45]);
    return { x: rect.left + p.x, y: rect.top + p.y };
  });
  expect(linePoint).not.toBeNull();
  if (isMobile) {
    await page.touchscreen.tap(linePoint!.x, linePoint!.y);
  } else {
    await page.mouse.click(linePoint!.x, linePoint!.y);
  }
  await expect(popups).toHaveCount(1);
  await expect(popups.first()).toContainText('US 87');
  await expect(popups.first()).toContainText('Seal coat operations on eastbound lane');
});

test('clicking an alert card keeps the map focused on the road without resetting', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  await page.route('**/api/v1/conditions', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-17T14:50:00Z',
        updated_label: '8:50 AM CT',
        source: 'TxDOT DriveTexas',
        stale: false,
        total: 2,
        alerts: [
          {
            id: 'williamson-cr-267-leander-closure',
            road: 'CR 267',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: '0.5 mi south of Equine Rd',
            to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
            desc: 'CR 267 in Leander is closed while the county rebuilds the road.',
            detour: true,
            lat: 30.62271,
            lon: -97.84015,
            route_ids: [],
            source: 'curated',
            source_label: 'Williamson County Road & Bridge',
            source_url: 'https://www.wilcotx.gov/657/Road-Closures-Detours',
            verified_on: '2026-12-16',
            valid_until: '2099-12-31',
          },
          {
            id: 'txdot-rm-336-seal',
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
              type: 'Point',
              coordinates: [-97.84015, 30.62271],
            },
            properties: {
              id: 'williamson-cr-267-leander-closure',
              road: 'CR 267',
              type: 'Z',
              severity: 'critical',
              seal: false,
              from: '0.5 mi south of Equine Rd',
              to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
              desc: 'CR 267 in Leander is closed while the county rebuilds the road.',
              detour: true,
              route_ids: [],
              source: 'curated',
              source_label: 'Williamson County Road & Bridge',
              source_url: 'https://www.wilcotx.gov/657/Road-Closures-Detours',
              verified_on: '2026-12-16',
              valid_until: '2099-12-31',
            },
          },
          {
            type: 'Feature',
            geometry: {
              type: 'LineString',
              coordinates: [[-99.76, 29.71], [-99.75, 29.73], [-99.74, 29.75]],
            },
            properties: {
              id: 'txdot-rm-336-seal',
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
      }),
    });
  });

  await page.goto('/map/');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await panel.getByRole('tab', { name: 'Alerts' }).click();
  const condPanel = panel.locator('.conditions-panel');
  await expect(condPanel.locator('.condition-card')).toHaveCount(2);

  // 1. Click Point alert card (CR 267) and verify map stays zoomed on CR 267 after 600ms
  const cr267Card = condPanel.locator('.condition-card', { hasText: 'CR 267' });
  await cr267Card.click();
  await page.waitForTimeout(600);

  const cr267View = await page.evaluate(() => {
    const container = document.getElementById('map-canvas') as any;
    const map = container?._rideAtlasAdapter?.map;
    if (!map) return null;
    const c = map.getCenter();
    return { zoom: map.getZoom(), lng: c.lng, lat: c.lat };
  });
  expect(cr267View).not.toBeNull();
  expect(cr267View!.zoom).toBeGreaterThanOrEqual(12);
  expect(Math.abs(cr267View!.lng - (-97.84015))).toBeLessThan(0.02);
  expect(Math.abs(cr267View!.lat - 30.62271)).toBeLessThan(0.02);

  await expect(page.locator('.maplibregl-popup')).toContainText('CR 267');
  await expect(page.locator('.condition-warn-icon.is-active')).toHaveCount(1);
  if (isMobile) {
    await panel.locator('.btn-toggle-view').click();
    await page.waitForTimeout(350);
  }
  await expect(cr267Card).toHaveClass(/is-active/);

  // 2. Click LineString alert card (RM 336) and verify map stays framed on RM 336 after 600ms
  const rm336Card = condPanel.locator('.condition-card', { hasText: 'RM 336' });
  await rm336Card.click();
  await page.waitForTimeout(600);

  const rm336View = await page.evaluate(() => {
    const container = document.getElementById('map-canvas') as any;
    const map = container?._rideAtlasAdapter?.map;
    if (!map) return null;
    const c = map.getCenter();
    return { zoom: map.getZoom(), lng: c.lng, lat: c.lat };
  });
  expect(rm336View).not.toBeNull();
  expect(rm336View!.zoom).toBeGreaterThanOrEqual(11.5);
  expect(Math.abs(rm336View!.lng - (-99.75))).toBeLessThan(0.05);
  expect(Math.abs(rm336View!.lat - 29.73)).toBeLessThan(0.05);
  await expect(page.locator('.maplibregl-popup')).toContainText('RM 336');
});

test('links alerts and routes bidirectionally across Alerts tab, popup, route detail, and route cards', async ({ page, isMobile }) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  await page.route('**/api/v1/conditions', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-17T14:50:00Z',
        updated_label: '8:50 AM CT',
        source: 'TxDOT DriveTexas',
        stale: false,
        total: 2,
        alerts: [
          {
            id: 'txdot-rm-336-seal',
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
          {
            id: 'off-route-county-closure',
            road: 'CR 267',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: 'Equine Rd',
            to: 'Larkspur Park Blvd',
            desc: 'Off-route county rebuild',
            detour: true,
            lat: 30.62271,
            lon: -97.84015,
            route_ids: [],
            source: 'curated',
            source_label: 'Williamson County Road & Bridge',
            verified_on: '2026-12-16',
            valid_until: '2099-12-31',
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
              id: 'txdot-rm-336-seal',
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
          {
            type: 'Feature',
            geometry: {
              type: 'Point',
              coordinates: [-97.84015, 30.62271],
            },
            properties: {
              id: 'off-route-county-closure',
              road: 'CR 267',
              type: 'Z',
              severity: 'critical',
              seal: false,
              from: 'Equine Rd',
              to: 'Larkspur Park Blvd',
              desc: 'Off-route county rebuild',
              detour: true,
              route_ids: [],
              source: 'curated',
              source_label: 'Williamson County Road & Bridge',
              verified_on: '2026-12-16',
              valid_until: '2099-12-31',
            },
          },
        ],
      }),
    });
  });

  await page.goto('/map/');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await panel.getByRole('tab', { name: 'Alerts' }).click();
  await expect(page).toHaveURL(/\/map\/\?.*tab=alerts/);

  // Verify Share alerts copies /alerts/ (with native share or clipboard)
  await page.evaluate(() => {
    if (navigator.clipboard) {
      navigator.clipboard.writeText = async (text: string) => {
        (window as any).__copiedAlertsUrl = text;
      };
    }
  });
  await panel.getByRole('button', { name: 'Share alerts', exact: true }).click();
  await expect(panel.locator('.conditions-share-status')).toHaveText('Link copied');
  const copiedAlertsUrl = await page.evaluate(() => (window as any).__copiedAlertsUrl);
  expect(copiedAlertsUrl).toMatch(/\/alerts\/$/);

  const condPanel = panel.locator('.conditions-panel');
  await expect(condPanel.locator('.condition-card')).toHaveCount(2);

  // Verify Sources section includes state/regional and Hill Country county links
  const sourcesBox = condPanel.locator('.conditions-sources');
  await expect(sourcesBox).toContainText('State & Regional');
  await expect(sourcesBox).toContainText('Hill Country Counties');
  await expect(sourcesBox).toContainText('ATXFloods');
  for (const county of [
    'Williamson County',
    'Kerr County',
    'Gillespie County',
    'Llano County',
    'Burnet County',
    'Blanco County',
    'Bandera County',
    'Medina County',
    'Kimble County',
    'Real County',
    'Mason County',
  ]) {
    await expect(sourcesBox).toContainText(county);
  }
  const wilcoClosures = sourcesBox.locator('a[href="https://www.wilcotx.gov/657/Road-Closures-Detours"]');
  await expect(wilcoClosures).toHaveAttribute('target', '_blank');
  await expect(wilcoClosures).toHaveAttribute('rel', 'noopener noreferrer');
  const kerrClosures = sourcesBox.locator(
    'a[href="https://kerrcountytx.gov/kerr-county-all-departments/kerr-county-road-and-bridge"]',
  );
  await expect(kerrClosures).toHaveAttribute('target', '_blank');
  await expect(kerrClosures).toHaveAttribute('rel', 'noopener noreferrer');

  // Filter to alerts affecting catalog routes
  await condPanel.locator('.cond-chip', { hasText: 'On routes' }).click();
  await expect(condPanel.locator('.condition-card')).toHaveCount(1);
  await expect(condPanel.locator('.condition-card')).toContainText('RM 336');

  const routeChip = condPanel.locator('.condition-card .condition-route-chip', {
    hasText: 'The Three Twisted Sisters',
  });
  await expect(routeChip).toBeVisible();

  // Focus the alert card -> popup lists affected route and clicking it opens the route details
  await condPanel.locator('.condition-card', { hasText: 'RM 336' }).click();
  await page.waitForTimeout(450);

  const popupRouteBtn = page.locator('.maplibregl-popup .condition-popup-route-btn', {
    hasText: 'The Three Twisted Sisters',
  });
  await expect(popupRouteBtn).toBeVisible();
  await popupRouteBtn.click();

  await expect(panel.locator('.detail-title')).toContainText('The Three Twisted Sisters');
  await expect(panel.locator('.detail-conditions-box')).toContainText('RM 336');
  await expect(page.locator('.condition-warn-icon').first()).toBeVisible();

  // Return to Routes list and verify route card displays the alert badge
  await panel.locator('.btn-back-to-results').click();
  await panel.getByRole('tab', { name: 'Rides' }).click();
  await panel.locator('.input-search').fill('Three Twisted Sisters');
  const routeCard = panel.locator('.result-card[data-id="the-three-twisted-sisters-circuit"]');
  await expect(routeCard.locator('.badge-route-alert')).toContainText('1 alert');
});

test('sorts alerts by proximity when geolocation permission is granted and toggles back to severity order', async ({
  context,
  page,
  isMobile,
}) => {
  await context.grantPermissions(['geolocation']);
  await context.setGeolocation({ latitude: 30.6227, longitude: -97.8401 });

  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  await page.route('**/api/v1/conditions', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-17T14:50:00Z',
        updated_label: '8:50 AM CT',
        source: 'TxDOT DriveTexas',
        stale: false,
        total: 3,
        alerts: [
          {
            id: 'kerr-cade-loop-bridge-repairs',
            road: 'Cade Loop Bridge',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: 'Ingram',
            to: 'Hunt',
            desc: 'Far closed bridge in Kerr County',
            detour: false,
            lat: 30.0703,
            lon: -99.25431,
            route_ids: [],
            source: 'curated',
            source_label: 'Kerr County Road & Bridge',
            verified_on: '2026-12-16',
            valid_until: '2099-12-31',
          },
          {
            id: 'txdot-i35-austin-work',
            road: 'I-35',
            type: 'C',
            severity: 'info',
            seal: false,
            from: 'Martin Luther King Jr Blvd',
            to: 'Cesar Chavez St',
            desc: 'Austin lane closure',
            detour: false,
            lat: 30.2672,
            lon: -97.7431,
            route_ids: [],
          },
          {
            id: 'williamson-cr-267-leander-closure',
            road: 'CR 267',
            type: 'C',
            severity: 'info',
            seal: false,
            from: '0.5 mi south of Equine Rd',
            to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
            desc: 'Road rebuild right next to user location in Leander',
            detour: true,
            lat: 30.62271,
            lon: -97.84015,
            route_ids: [],
            source: 'curated',
            source_label: 'Williamson County Road & Bridge',
            verified_on: '2026-12-16',
            valid_until: '2099-12-31',
          },
        ],
        features: [
          {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [-99.25431, 30.0703] },
            properties: {
              id: 'kerr-cade-loop-bridge-repairs',
              road: 'Cade Loop Bridge',
              type: 'Z',
              severity: 'critical',
              seal: false,
              from: 'Ingram',
              to: 'Hunt',
              desc: 'Far closed bridge in Kerr County',
              detour: false,
              route_ids: [],
              source: 'curated',
              source_label: 'Kerr County Road & Bridge',
              verified_on: '2026-12-16',
              valid_until: '2099-12-31',
            },
          },
          {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [-97.7431, 30.2672] },
            properties: {
              id: 'txdot-i35-austin-work',
              road: 'I-35',
              type: 'C',
              severity: 'info',
              seal: false,
              from: 'Martin Luther King Jr Blvd',
              to: 'Cesar Chavez St',
              desc: 'Austin lane closure',
              detour: false,
              route_ids: [],
            },
          },
          {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [-97.84015, 30.62271] },
            properties: {
              id: 'williamson-cr-267-leander-closure',
              road: 'CR 267',
              type: 'C',
              severity: 'info',
              seal: false,
              from: '0.5 mi south of Equine Rd',
              to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
              desc: 'Road rebuild right next to user location in Leander',
              detour: true,
              route_ids: [],
              source: 'curated',
              source_label: 'Williamson County Road & Bridge',
              verified_on: '2026-12-16',
              valid_until: '2099-12-31',
            },
          },
        ],
      }),
    });
  });

  await page.goto('/map/?tab=alerts');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  const condPanel = panel.locator('.conditions-panel');
  await expect(condPanel.locator('.condition-card')).toHaveCount(3);

  const nearestBtn = condPanel.locator('.cond-sort-btn', { hasText: 'Nearest' });
  const severityBtn = condPanel.locator('.cond-sort-btn', { hasText: 'Severity & road' });

  // Geolocation permission is already granted -> Nearest activates automatically
  await expect(nearestBtn).toHaveClass(/is-active/);
  await expect(nearestBtn).toHaveAttribute('aria-pressed', 'true');

  await expect(condPanel.locator('.condition-card .condition-road')).toHaveText([
    'CR 267',
    'I-35',
    'Cade Loop Bridge',
  ]);
  await expect(condPanel.locator('.condition-distance-badge').first()).toContainText('mi away');

  // Switch to Severity & road -> closed Kerr County alert moves first
  await severityBtn.click();
  await expect(severityBtn).toHaveClass(/is-active/);
  await expect(condPanel.locator('.condition-card .condition-road')).toHaveText([
    'Cade Loop Bridge',
    'CR 267',
    'I-35',
  ]);

  // Switch back to Nearest -> CR 267 returns to first
  await nearestBtn.click();
  await expect(nearestBtn).toHaveClass(/is-active/);
  await expect(condPanel.locator('.condition-card .condition-road')).toHaveText([
    'CR 267',
    'I-35',
    'Cade Loop Bridge',
  ]);
});

test('invalidates fresh localStorage conditions cache when advisories_version changes', async ({
  page,
  isMobile,
}) => {
  await page.addInitScript(({ cached }) => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
      advisories_version: 'new-version-2222',
    };
    if (!localStorage.getItem('ride_atlas_conditions_cache_v1')) {
      localStorage.setItem('ride_atlas_conditions_cache_v1', JSON.stringify({
        version: 1,
        apiBaseUrl: '/api/v1',
        advisoriesVersion: 'old-version-1111',
        fetchedAt: Date.now(),
        etag: '"cond-old-etag"',
        updatedLabel: '8:50 AM CT',
        alerts: [
          {
            id: 'old-stale-alert',
            road: 'OLD ROAD 999',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: 'Old A',
            to: 'Old B',
            desc: 'Stale cached alert from previous build',
            detour: false,
            lat: 30.6309,
            lon: -97.8471,
            route_ids: [],
          },
        ],
        features: cached.features,
      }));
    }
  }, { cached: SAMPLE_BACKEND_CONDITIONS });

  let backendCalls = 0;
  await page.route('**/api/v1/conditions', async (route) => {
    backendCalls += 1;
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { ETag: '"cond-fresh-etag"' },
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-17T15:30:00Z',
        updated_label: '9:30 AM CT',
        source: 'TxDOT DriveTexas',
        stale: false,
        total: 1,
        alerts: [
          {
            id: 'fresh-cr-267',
            road: 'CR 267',
            type: 'Z',
            severity: 'critical',
            seal: false,
            from: '0.5 mi south of Equine Rd',
            to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
            desc: 'Fresh build alert coordinates',
            detour: true,
            lat: 30.62271,
            lon: -97.84015,
            route_ids: [],
          },
        ],
        features: [
          {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [-97.84015, 30.62271] },
            properties: {
              id: 'fresh-cr-267',
              road: 'CR 267',
              type: 'Z',
              severity: 'critical',
              seal: false,
              from: '0.5 mi south of Equine Rd',
              to: 'Larkspur Park Blvd / Bar W Ranch Blvd',
              desc: 'Fresh build alert coordinates',
              detour: true,
              route_ids: [],
            },
          },
        ],
      }),
    });
  });

  await page.goto('/map/?tab=alerts');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  const condPanel = panel.locator('.conditions-panel');
  await expect.poll(() => backendCalls).toBe(1);
  await expect(condPanel).toContainText('CR 267');
  await expect(condPanel).not.toContainText('OLD ROAD 999');

  const storedVersion = await page.evaluate(() => {
    const raw = localStorage.getItem('ride_atlas_conditions_cache_v1');
    return raw ? JSON.parse(raw).advisoriesVersion : null;
  });
  expect(storedVersion).toBe('new-version-2222');
});

test('switching away from Alerts and back keeps live status instead of getting stuck loading', async ({
  page,
  isMobile,
}) => {
  await page.addInitScript(() => {
    (window as any).__CATALOG_CONFIG__ = {
      environment: 'development',
      analytics: { enabled: false, measurement_id: null, production_host: 'ride.v79tx.com' },
      api_base_url: '/api/v1',
    };
  });

  await page.route('**/api/v1/conditions', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { ETag: '"cond-tab-switch-1"' },
      body: JSON.stringify(SAMPLE_BACKEND_CONDITIONS),
    });
  });

  await page.goto('/map/?tab=alerts');
  const consentDecline = page.locator('.consent-btn-decline');
  if (await consentDecline.isVisible()) {
    await consentDecline.click();
  }

  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  const condPanel = panel.locator('.conditions-panel');
  await expect(condPanel).toContainText('Live · updated');
  await expect(condPanel).not.toContainText('Loading live conditions…');

  await panel.getByRole('tab', { name: 'Rides' }).click();
  await expect(panel.locator('.results-list')).toBeVisible();

  await panel.getByRole('tab', { name: 'Alerts' }).click();
  await expect(condPanel).toContainText('Live · updated');
  await expect(condPanel).not.toContainText('Loading live conditions…');
});
