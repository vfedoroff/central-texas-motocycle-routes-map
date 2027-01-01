import { test, expect } from '@playwright/test';

function parseJpegDimensions(bytes: Buffer): { width: number; height: number } | null {
  if (bytes.length < 4 || bytes[0] !== 0xff || bytes[1] !== 0xd8) return null;
  let offset = 2;
  while (offset + 9 < bytes.length) {
    if (bytes[offset] !== 0xff) {
      offset += 1;
      continue;
    }
    const marker = bytes[offset + 1];
    if (marker === 0xd8 || marker === 0xd9) {
      offset += 2;
      continue;
    }
    const segLen = bytes.readUInt16BE(offset + 2);
    if (marker === 0xc0 || marker === 0xc1 || marker === 0xc2) {
      const height = bytes.readUInt16BE(offset + 5);
      const width = bytes.readUInt16BE(offset + 7);
      return { width, height };
    }
    if (segLen < 2) break;
    offset += 2 + segLen;
  }
  return null;
}

test('all route sharing pages expose complete static preview images', async ({ request }) => {
  const index = await (await request.get('/catalog-index.json')).json();
  const routes = index.objects.filter((object: any) => object.key.kind === 'route');
  expect(routes.length).toBeGreaterThan(0);
  for (const route of routes) {
    const id = route.key.id;
    const response = await request.get(`/routes/${id}/`);
    expect(response.ok(), id).toBeTruthy();
    const html = await response.text();
    expect(html).toContain('route on a geographic map');
    expect(html).toContain(`id=${id}`);
    expect(html).toContain('property="og:image:type" content="image/jpeg"');
    const ogMatch = html.match(new RegExp(`property="og:image" content="https://[^" ]+(/social/routes/${id}-og\\.[a-f0-9]{12}\\.jpg)"`));
    expect(ogMatch, id).not.toBeNull();
    const image = await request.get(ogMatch![1]);
    expect(image.ok(), id).toBeTruthy();
    const bytes = await image.body();
    expect(bytes.subarray(0, 3).toString('hex')).toBe('ffd8ff');
    expect(parseJpegDimensions(bytes)).toEqual({ width: 1200, height: 630 });
    expect(bytes.length, id).toBeGreaterThan(15_000);
  }
});

for (const id of ['triangle', 'the-three-twisted-sisters-circuit']) {
  test(`${id} preview is visible without JavaScript and opens the selected ride`, async ({ browser, page, isMobile, baseURL }, testInfo) => {
    const context = await browser.newContext({ baseURL, javaScriptEnabled: false,
      viewport: isMobile ? { width: 393, height: 851 } : { width: 1280, height: 900 } });
    const staticPage = await context.newPage();
    await staticPage.goto(`/routes/${id}/`);
    const preview = staticPage.locator('.route-preview');
    await expect(preview).toBeVisible();
    await expect(preview).toHaveAttribute('alt', /geographic map/);
    await expect.poll(() => preview.evaluate((img: HTMLImageElement) => img.naturalHeight)).toBe(630);
    await staticPage.screenshot({ path: testInfo.outputPath(`${id}-static.png`), fullPage: true });
    await context.close();
    await page.goto(`/routes/${id}/`);
    await expect(page).toHaveURL(new RegExp(`/routes/${id}/$`));
    await expect(page.locator('.route-preview')).toBeVisible();
    await expect(page.getByRole('link', { name: 'Download GPX' }).first()).toBeVisible();
    await page.getByRole('link', { name: 'Open on map' }).click();
    await expect(page).toHaveURL(new RegExp(`/map/\\?kind=route&id=${id}`));
    const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
    await expect(panel.locator('.detail-title')).toBeVisible();
    await expect(panel.getByRole('button', { name: 'Share ride', exact: true })).toBeVisible();
  });
}

test('alerts sharing page exposes static preview image and opens Alerts on the map', async ({ browser, page, request, isMobile, baseURL }) => {
  const response = await request.get('/alerts/');
  expect(response.ok()).toBeTruthy();
  const html = await response.text();
  expect(html).toMatch(/property="og:title" content="Central Texas Road Alerts (?:&#38;|&amp;) Closures"/);
  expect(html).toContain('property="og:description"');
  expect(html).toMatch(/property="og:url" content="https:\/\/[^" ]+\/alerts\/"/);
  expect(html).toContain('property="og:image:type" content="image/jpeg"');
  const ogMatch = html.match(/property="og:image" content="https:\/\/[^" ]+(\/social\/alerts-og\.[a-f0-9]{12}\.jpg)"/);
  expect(ogMatch).not.toBeNull();
  expect(html).toContain('name="twitter:card" content="summary_large_image"');
  expect(html).toContain('/map/?tab=alerts');

  const image = await request.get(ogMatch![1]);
  expect(image.ok()).toBeTruthy();
  const bytes = await image.body();
  expect(bytes.subarray(0, 3).toString('hex')).toBe('ffd8ff');
  expect(parseJpegDimensions(bytes)).toEqual({ width: 1200, height: 630 });
  expect(bytes.length).toBeGreaterThan(15_000);

  const context = await browser.newContext({
    baseURL,
    javaScriptEnabled: false,
    viewport: isMobile ? { width: 393, height: 851 } : { width: 1280, height: 900 },
  });
  const staticPage = await context.newPage();
  await staticPage.goto('/alerts/');
  const preview = staticPage.locator('.alerts-preview');
  await expect(preview).toBeVisible();
  await expect.poll(() => preview.evaluate((img: HTMLImageElement) => img.naturalHeight)).toBe(630);
  await context.close();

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
        total: 1,
        alerts: [
          {
            id: 'share-alerts-rm336',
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
              id: 'share-alerts-rm336',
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

  await page.goto('/alerts/');
  await expect(page).toHaveURL(/\/alerts\/$/);
  await expect(page.locator('.alerts-preview')).toBeVisible();
  await page.getByRole('link', { name: 'Open on map' }).click();
  await expect(page).toHaveURL(/\/map\/\?.*tab=alerts/);
  const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
  await expect(panel.locator('.conditions-panel')).toBeVisible();
  await expect(panel.locator('.conditions-panel')).toContainText('RM 336');
  await expect(panel.getByRole('button', { name: 'Share alerts', exact: true })).toBeVisible();
  await page.locator('.btn-map-layers').click();
  await expect(page.locator('#map-layers-popover label', { hasText: 'Road Alerts' }).locator('input')).toBeChecked();
  await page.locator('.btn-map-layers').click();
  await expect(page.locator('.condition-warn-icon').first()).toBeVisible();
});

test('static route page exposes top-level GPX download and Share ride (native share + clipboard + manual fallback)', async ({ browser, baseURL }) => {
  const id = 'the-three-twisted-sisters-circuit';
  const routePath = `/routes/${id}/`;

  // 1. Native share path (leaves cancellation quiet)
  const nativeCtx = await browser.newContext({ baseURL });
  await nativeCtx.addInitScript(() => {
    Object.defineProperty(navigator, 'share', {
      configurable: true,
      value: async (data: ShareData) => {
        (window as any).__sharedStaticRide = data;
        throw new DOMException('Cancelled', 'AbortError');
      },
    });
  });
  const nativePage = await nativeCtx.newPage();
  await nativePage.goto(routePath);
  const gpxBtn = nativePage.locator('.detail-actions .btn-download-gpx');
  await expect(gpxBtn).toBeVisible();
  await expect(gpxBtn).toHaveAttribute('href', `/downloads/routes/${id}.gpx`);
  await nativePage.getByRole('button', { name: 'Share ride', exact: true }).click();
  await expect.poll(() => nativePage.evaluate(() => (window as any).__sharedStaticRide?.url)).toContain(routePath);
  await expect(nativePage.locator('#route-share-status')).toBeEmpty();
  await expect(nativePage.locator('#route-manual-copy')).toBeHidden();
  await nativeCtx.close();

  // 2. Clipboard fallback path
  const clipCtx = await browser.newContext({ baseURL, permissions: ['clipboard-read', 'clipboard-write'] });
  await clipCtx.addInitScript(() => {
    Object.defineProperty(navigator, 'share', { configurable: true, value: undefined });
  });
  const clipPage = await clipCtx.newPage();
  await clipPage.goto(routePath);
  await clipPage.getByRole('button', { name: 'Share ride', exact: true }).click();
  await expect(clipPage.locator('#route-share-status')).toHaveText('Link copied');
  const copied = await clipPage.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain(routePath);
  await clipCtx.close();

  // 3. Manual copy fallback path when clipboard write fails
  const manualCtx = await browser.newContext({ baseURL });
  await manualCtx.addInitScript(() => {
    Object.defineProperty(navigator, 'share', { configurable: true, value: undefined });
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: () => Promise.reject(new Error('Permission denied')) },
    });
  });
  const manualPage = await manualCtx.newPage();
  await manualPage.goto(routePath);
  await manualPage.getByRole('button', { name: 'Share ride', exact: true }).click();
  await expect(manualPage.locator('#route-manual-copy')).toBeVisible();
  await expect(manualPage.locator('#route-manual-copy-input')).toHaveValue(new RegExp(routePath));
  await manualCtx.close();
});

test('static place page exposes preview map, OG image, and Share place button', async ({ browser, request, baseURL }) => {
  const id = 'wedding-oak';
  const placePath = `/places/${id}/`;

  const response = await request.get(placePath);
  expect(response.ok()).toBeTruthy();
  const html = await response.text();
  expect(html).toContain('property="og:image:type" content="image/jpeg"');
  const ogMatch = html.match(new RegExp(`property="og:image" content="https://[^" ]+(/social/places/${id}-og\\.[a-f0-9]{12}\\.jpg)"`));
  expect(ogMatch).not.toBeNull();
  expect(html).toContain('name="twitter:card" content="summary_large_image"');

  const image = await request.get(ogMatch![1]);
  expect(image.ok()).toBeTruthy();
  const bytes = await image.body();
  expect(bytes.subarray(0, 3).toString('hex')).toBe('ffd8ff');
  expect(parseJpegDimensions(bytes)).toEqual({ width: 1200, height: 630 });

  const clipCtx = await browser.newContext({ baseURL, permissions: ['clipboard-read', 'clipboard-write'] });
  await clipCtx.addInitScript(() => {
    Object.defineProperty(navigator, 'share', { configurable: true, value: undefined });
  });
  const clipPage = await clipCtx.newPage();
  await clipPage.goto(placePath);
  await expect(clipPage.locator('.place-preview')).toBeVisible();
  await expect.poll(() => clipPage.locator('.place-preview').evaluate((img: HTMLImageElement) => img.naturalHeight)).toBe(630);
  await clipPage.getByRole('button', { name: 'Share place', exact: true }).click();
  await expect(clipPage.locator('#place-share-status')).toHaveText('Link copied');
  const copied = await clipPage.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain(placePath);
  await clipCtx.close();
});
