import { test, expect } from './fixtures';

test.describe('map-first UX restructure verification', () => {
  test('home renders live hero map, locked 5-item header, no banner or jump pills, and carries URL state', async ({ page, isMobile }) => {
    await page.goto('/');

    // Verbatim headline, no welcome banner, no jump pills
    await expect(page.locator('h1')).toHaveText('An Atlas of Central Texas Motorcycle Roads');
    await expect(page.locator('.welcome-banner')).toHaveCount(0);
    await expect(page.locator('.jump-links, .jump-pills')).toHaveCount(0);

    // 6-item header (desktop or 1:1 mobile drawer, zero ⋯)
    const expected = ['Map', 'Rides', 'Stops', 'Road Alerts', 'Blog', 'Links'];
    if (isMobile) {
      await expect(page.locator('.site-header')).not.toContainText('⋯');
      await page.locator('#btn-mobile-menu').click();
      const drawerLinks = page.locator('#mobile-nav-drawer a');
      await expect(drawerLinks).toHaveCount(6);
      for (let i = 0; i < expected.length; i++) {
        await expect(drawerLinks.nth(i)).toHaveText(expected[i]);
      }
      await page.locator('#btn-mobile-menu').click();
    } else {
      const navLinks = page.locator('.site-nav a');
      await expect(navLinks).toHaveCount(6);
      for (let i = 0; i < expected.length; i++) {
        await expect(navLinks.nth(i)).toHaveText(expected[i]);
      }
    }

    // Live interactive hero map mounted with "Open the full map" link carrying URL state
    await expect(page.locator('#hero-map-root #map-canvas')).toBeVisible();
    const fullMapLink = page.locator('.btn-open-full-map');
    await expect(fullMapLink).toBeVisible();
    await expect(fullMapLink).toContainText('Open the full map');
    const href = await fullMapLink.getAttribute('href');
    expect(href).toMatch(/^\/map\/\?/);
    expect(href).toContain('lat=');
    expect(href).toContain('lng=');
  });

  test('unified search matches road numbers (1431), towns (Fredericksburg), and ZIP handoff (78701)', async ({ page, isMobile }) => {
    await page.goto('/');
    const searchInput = page.locator('[data-site-search="hero"] input[type="search"], [data-site-search="hero"] input').first();
    await expect(searchInput).toBeVisible();

    // Road number search
    await searchInput.fill('1431');
    const dropdown = page.locator('[data-site-search="hero"] [role="listbox"], [data-site-search="hero"] .search-results').first();
    await expect(dropdown).toBeVisible();
    await expect(dropdown).toContainText(/Rides|Routes/i);
    await expect(dropdown).toContainText(/Balcones Escarpment|Austin to Llano/i);

    // Town search
    await searchInput.fill('Fredericksburg');
    await expect(dropdown).toContainText(/Stops|Places/i);
    await expect(dropdown).toContainText(/Fredericksburg/i);

    // 5-digit ZIP handoff
    await searchInput.fill('78701');
    await searchInput.press('Enter');
    if (!isMobile) {
      await expect(page).toHaveURL(/zip=78701|near=/);
    }
  });

  test('offline TX ZIP 78701 sorts routes and out-of-Texas ZIP 90210 shows Central Texas coverage message', async ({ page, isMobile }) => {
    await page.goto('/map/');
    const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
    await expect(panel.locator('.results-list')).toBeVisible();

    await panel.locator('.btn-toggle-filters').click();
    const zipInput = panel.locator('.input-zip');
    await expect(zipInput).toBeVisible();

    // Out-of-Texas ZIP shows human message
    await zipInput.fill('90210');
    await panel.locator('.btn-zip-go').click();
    await expect(panel.locator('.inline-error')).toContainText(/Central Texas|Texas/i);

    // Valid TX ZIP 78701 filters, shows distance badges, and renders routes on the map
    await zipInput.fill('78701');
    await panel.locator('.btn-zip-go').click();
    await expect(panel.locator('.chip-active-category', { hasText: 'ZIP 78701' })).toBeVisible();
    await expect(panel.locator('.badge-proximity').first()).toContainText('mi away');
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const map = (document.getElementById('map-canvas') as any)?._rideAtlasAdapter?.map;
          let count = 0;
          map?.eachLayer?.((layer: any) => {
            if (layer.feature?.geometry?.type === 'LineString' && layer.options.weight < 6) count++;
          });
          return count;
        }),
      )
      .toBeGreaterThan(0);

    // URL carries zip state and restores identically on reload
    await expect(page).toHaveURL(/zip=78701/);
    await page.reload();
    const reloadedPanel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
    await expect(reloadedPanel.locator('.chip-active-category', { hasText: 'ZIP 78701' })).toBeVisible();

    // Typing a 5-digit ZIP slowly into the sidebar search box clears partial digits and keeps routes on map
    await reloadedPanel.locator('.chip-active-category', { hasText: 'ZIP 78701' }).click();
    const sidebarSearch = reloadedPanel.locator('.input-search');
    await sidebarSearch.fill('7870');
    await page.waitForTimeout(200);
    await sidebarSearch.type('1');
    await expect(reloadedPanel.locator('.chip-active-category', { hasText: 'ZIP 78701' })).toBeVisible();
    await expect(sidebarSearch).toHaveValue('');
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const map = (document.getElementById('map-canvas') as any)?._rideAtlasAdapter?.map;
          let count = 0;
          map?.eachLayer?.((layer: any) => {
            if (layer.feature?.geometry?.type === 'LineString' && layer.options.weight < 6) count++;
          });
          return count;
        }),
      )
      .toBeGreaterThan(0);
  });

  test('/how-to-use-gpx/ and /alerts/ load cleanly with expected content', async ({ page }) => {
    const gpxResp = await page.goto('/how-to-use-gpx/');
    expect(gpxResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText(/GPX/i);
    await expect(page.locator('body')).toContainText(/Garmin|Kurviger|Rever|Calimoto/i);

    const linksResp = await page.goto('/links/');
    expect(linksResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText('Rider Links');
    await expect(page.locator('body')).toContainText('Harley-Davidson Ride Planner');
    await expect(page.locator('body')).toContainText('Two Wheeled Texans');

    const alertsResp = await page.goto('/alerts/');
    expect(alertsResp?.status()).toBe(200);
    await expect(page).toHaveURL(/\/alerts\/$/);
    await expect(page.locator('#live-txdot-heading')).toBeVisible();
    await expect(page.locator('body')).toContainText(/TxDOT/i);
    await expect(page.locator('body')).toContainText(/Curated/i);
  });

  test('rendered HTML pages pass copy hygiene (no raw (* markdown or path eyebrows)', async ({ request }) => {
    for (const path of ['/', '/routes/', '/places/', '/blog/']) {
      const resp = await request.get(path);
      expect(resp.status(), path).toBe(200);
      const html = await resp.text();
      expect(html, `${path} should not contain raw (* markdown`).not.toContain('(*');
      expect(html, `${path} should not contain (/map/) eyebrow`).not.toContain('(/map/)');
      expect(html, `${path} should not contain (/blog/) eyebrow`).not.toContain('(/blog/)');
    }
  });

  test('No Cell quick-toggle pill activates dead zones layer, updates URL, and shows legend pill', async ({ page, isMobile }) => {
    await page.goto('/map/');
    const toggle = page.locator('.btn-map-nocell');
    await expect(toggle).toBeVisible();
    await expect(toggle).toHaveAttribute('aria-pressed', 'false');

    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-pressed', 'true');
    await expect(page).toHaveURL(/nocell/);

    if (!isMobile) {
      const legend = page.locator('.nocell-legend-pill');
      await expect(legend).toBeVisible();
      await expect(legend.getByRole('button', { name: 'Show zones' })).toBeVisible();
    }
  });

  test('header navigation stays aligned with zero jump across map and static pages', async ({ page, isMobile }) => {
    if (isMobile) {
      test.skip();
      return;
    }

    const pages = ['/map/', '/routes/', '/places/', '/alerts/', '/blog/', '/links/'];
    const metrics: Array<{ path: string; headerH: number; mapX: number; mapY: number; linksX: number; linksY: number }> = [];

    for (const path of pages) {
      await page.goto(path);
      const header = page.locator('.site-header');
      const mapLink = page.locator('.site-nav a', { hasText: 'Map' }).first();
      const linksLink = page.locator('.site-nav a', { hasText: 'Links' }).first();
      await expect(header).toBeVisible();
      await expect(mapLink).toBeVisible();
      await expect(linksLink).toBeVisible();

      if (path === '/map/') {
        await expect(mapLink).toHaveAttribute('aria-current', 'page');
        const borderColor = await mapLink.evaluate((el) => getComputedStyle(el).borderBottomColor);
        expect(borderColor).not.toBe('rgba(0, 0, 0, 0)');
      }

      const hBox = await header.boundingBox();
      const mBox = await mapLink.boundingBox();
      const lBox = await linksLink.boundingBox();
      expect(hBox && mBox && lBox).toBeTruthy();

      metrics.push({
        path,
        headerH: hBox!.height,
        mapX: mBox!.x,
        mapY: mBox!.y,
        linksX: lBox!.x,
        linksY: lBox!.y,
      });
    }

    const base = metrics[0];
    for (const cur of metrics.slice(1)) {
      expect(Math.abs(cur.headerH - base.headerH), `${cur.path} header height`).toBeLessThanOrEqual(1);
      expect(Math.abs(cur.mapX - base.mapX), `${cur.path} Map link X`).toBeLessThanOrEqual(2);
      expect(Math.abs(cur.mapY - base.mapY), `${cur.path} Map link Y`).toBeLessThanOrEqual(2);
      expect(Math.abs(cur.linksX - base.linksX), `${cur.path} Links link X`).toBeLessThanOrEqual(2);
      expect(Math.abs(cur.linksY - base.linksY), `${cur.path} Links link Y`).toBeLessThanOrEqual(2);
    }
  });

  test('ZIP Codes layer toggles lazily, updates URL, and shows active radius ring', async ({ page }) => {
    let zipsStatus = 0;
    page.on('response', (res) => {
      if (res.url().includes('/data/zips.json')) zipsStatus = res.status();
    });

    await page.goto('/map/?zip=78701&radius=50');
    await page.locator('.btn-map-layers').click();
    const zipsToggle = page.locator('#map-layers-popover').getByLabel('ZIP Codes');
    await expect(zipsToggle).toBeVisible();
    await zipsToggle.check();

    await expect(page).toHaveURL(/layers=[^&]*zips/);
    await expect.poll(() => zipsStatus).toBe(200);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const map = (document.getElementById('map-canvas') as any)?._rideAtlasAdapter?.map;
          if (!map) return false;
          return (
            map.getLayoutProperty?.('zips-dots', 'visibility') === 'visible' &&
            map.getLayoutProperty?.('zips-labels', 'visibility') === 'visible' &&
            map.getLayoutProperty?.('zips-radius-line', 'visibility') === 'visible'
          );
        }),
      )
      .toBe(true);
  });
});
