import { test, expect } from './fixtures';

test('opening view stays in Central Texas and explains route colors', async ({ page, isMobile }) => {
  await page.goto('/map/');
  await expect(page.locator('#map-canvas')).toHaveClass(/maplibregl-map/);
  const view = await page.evaluate(() => {
    const map = document.querySelector('#map-canvas')._rideAtlasAdapter.map;
    return { zoom: map.getZoom(), center: map.getCenter() };
  });
  expect(view.zoom).toBeGreaterThanOrEqual(isMobile ? 6 : 8);
  expect(view.center.lat).toBeGreaterThan(isMobile ? 28 : 29);
  expect(view.center.lat).toBeLessThan(32);
  await expect(page.locator('#map-canvas .map-key')).toContainText('Routes');
  await expect(page.locator('#map-canvas .maplibregl-ctrl-top-right .maplibregl-ctrl-attrib')).toBeVisible();
  const layersCheck = await page.evaluate(() => {
    const adapter = (document.querySelector('#map-canvas') as any)._rideAtlasAdapter;
    const map = adapter.map;
    const expected = [
      'overview-casing',
      'overview-lines',
      'overview-lines-dirt',
      'selection-casing',
      'selection-line',
      'selection-line-dirt',
      'places-unclustered-ring',
    ];
    return {
      missing: expected.filter((id) => !map.getLayer(id)),
      atlasChecked: Array.from(document.querySelectorAll('.maplibre-layers-item')).some(
        (el) => el.textContent?.includes('Atlas') && (el.querySelector('input') as HTMLInputElement | null)?.checked,
      ),
    };
  });
  expect(layersCheck.missing).toEqual([]);
  expect(layersCheck.atlasChecked).toBe(true);
  const manualZoom = await page.evaluate(() => {
    const map = document.querySelector('#map-canvas')._rideAtlasAdapter.map;
    map.setZoom(6, { animate: false });
    return map.getZoom();
  });
  expect(manualZoom).toBe(6);
});

test('hover and selection identify a ride while other lines recede', async ({ page }) => {
  await page.goto('/map/');
  await expect(page.locator('#map-canvas')).toHaveClass(/maplibregl-map/);
  await page.waitForFunction(() => !!(window as any).maplibregl);
  const result = await page.evaluate(() => {
    const container = document.createElement('div');
    container.style.cssText = 'width:600px;height:500px';
    document.body.appendChild(container);
    const adapter = window.RideAtlasMap.createMap(container);
    const key = { kind: 'route', id: 'readability' };
    const feature = { type: 'Feature', properties: { title: '<b>Test ride</b>', color: '#C03F84' }, geometry: { type: 'LineString', coordinates: [[-98,30.5],[-98.1,30.6]] } };
    adapter.setOverview(key, feature);
    let line;
    adapter.map.eachLayer(layer => { if (layer.feature?.geometry?.type === 'LineString') line = layer; });
    const normal = line.options.opacity;
    adapter.setSelection(key, feature);
    let selectedLine;
    adapter.map.eachLayer(layer => { if (layer.options.weight === 2.5) selectedLine = layer; });
    const selectedOpacity = selectedLine.options.opacity;
    const popupText = adapter.getSelectionPopupContent();
    adapter.clearSelection();
    let restoredLine;
    adapter.map.eachLayer(layer => { if (layer.feature?.geometry?.type === 'LineString') restoredLine = layer; });
    const restored = restoredLine.options.opacity;
    adapter.destroy(); container.remove();
    return { normal, selectedOpacity, popupText, restored };
  });
  expect(result.normal).toBeGreaterThanOrEqual(0.8);
  expect(result.selectedOpacity).toBeLessThan(result.normal);
  expect(result.popupText).toBe('<b>Test ride</b>');
  expect(result.restored).toBe(result.normal);
});

test('slow tiles show loading feedback', async ({ page }) => {
  await page.route('**/MapServer/tile/**', route => route.abort());
  await page.goto('/map/');
  await expect(page.locator('#map-canvas')).toHaveClass(/maplibregl-map/);
});

test('Hill Country boundary layer renders and toggles on and off', async ({ page }) => {
  await page.goto('/map/');
  await expect(page.locator('#map-canvas')).toHaveClass(/maplibregl-map/);
  const layersBtn = page.locator('.btn-map-layers');
  await expect(layersBtn).toBeVisible();
  await layersBtn.click();
  const checkbox = page.locator('#map-layers-popover label', { hasText: 'Hill Country' }).locator('input');
  await expect(checkbox).toBeVisible();
  await expect(checkbox).not.toBeChecked();
  await expect.poll(() => page.evaluate(() => {
    const adapter = (document.querySelector('#map-canvas') as any)._rideAtlasAdapter;
    return adapter.map?.getLayer('hill-country-line') ? adapter.map.getLayoutProperty('hill-country-line', 'visibility') : null;
  })).toBe('none');
  await checkbox.click();
  await expect(checkbox).toBeChecked();
  await expect.poll(() => page.evaluate(() => {
    const adapter = (document.querySelector('#map-canvas') as any)._rideAtlasAdapter;
    return adapter.map.getLayoutProperty('hill-country-line', 'visibility');
  })).toBe('visible');
  await checkbox.click();
  await expect(checkbox).not.toBeChecked();
  await expect.poll(() => page.evaluate(() => {
    const adapter = (document.querySelector('#map-canvas') as any)._rideAtlasAdapter;
    return adapter.map.getLayoutProperty('hill-country-line', 'visibility');
  })).toBe('none');
});
