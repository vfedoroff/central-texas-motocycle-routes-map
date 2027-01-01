import { test, expect } from './fixtures';

test.describe('site hub, blog, about, and legacy redirects', () => {
  test('root renders Home Hub with clear purpose, featured routes, and navigation', async ({ page }) => {
    await page.goto('/');

    await expect(page).toHaveTitle(/Ride Atlas/);
    await expect(page.locator('h1')).toContainText('An Atlas of Central Texas Motorcycle Roads');
    await expect(page.locator('#pillars-heading')).toHaveCount(0);
    await expect(page.locator('#hero-map-root')).toBeVisible();
    await expect(page.locator('.hero-actions a[href="/routes/"]')).toContainText('Browse Rides');
    await expect(page.locator('.hero-actions a[href="/map/"]')).toContainText('Open Interactive Map');

    // 6-item header (Map · Rides · Stops · Road Alerts · Blog · Links)
    const headerLinks = page.locator('.site-nav a');
    await expect(headerLinks).toHaveCount(6);
    await expect(headerLinks.nth(0)).toHaveText('Map');
    await expect(headerLinks.nth(1)).toHaveText('Rides');
    await expect(headerLinks.nth(2)).toHaveText('Stops');
    await expect(headerLinks.nth(3)).toHaveText('Road Alerts');
    await expect(headerLinks.nth(4)).toHaveText('Blog');
    await expect(headerLinks.nth(5)).toHaveText('Links');

    // Footer links hold utilities (About, How to use GPX, Data Sources, Privacy, RSS, Report bug, GitHub)
    await expect(page.locator('.site-footer a[href="/about/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/how-to-use-gpx/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/links/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/sources/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/privacy/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/blog/feed.xml"]')).toBeVisible();
    await expect(page.locator('.site-footer a', { hasText: 'Report bug' })).toBeVisible();
    await expect(page.locator('.site-footer a', { hasText: 'GitHub' })).toBeVisible();

    // Hero CTA opens /routes/ and links into static route detail pages
    await page.locator('.hero-actions a[href="/routes/"]').click();
    await expect(page).toHaveURL(/\/routes\/$/);
    const routeCards = page.locator('.route-card a.route-card-link');
    await expect(routeCards.first()).toHaveAttribute('href', /^\/routes\/[^/]+\/$/);
    await routeCards.first().click();
    await expect(page).toHaveURL(/\/routes\/[^/]+\/$/);
    await expect(page.getByRole('link', { name: 'Download GPX' }).first()).toBeVisible();
    await expect(page.getByRole('link', { name: 'Open on map' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'How to use GPX' }).first()).toBeVisible();
  });

  test('routes and places directory pages list catalog entries and filter by category', async ({ page, request }) => {
    const index = await (await request.get('/catalog-index.json')).json();
    const expectedRoutes = index.objects.filter((o: any) => o.key.kind === 'route').length;
    const expectedPlaces = index.objects.filter((o: any) => o.key.kind === 'place').length;

    const routesResp = await page.goto('/routes/');
    expect(routesResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText('Central Texas Motorcycle Rides');
    const allRouteCards = page.locator('.routes-directory-grid .route-card');
    await expect(allRouteCards).toHaveCount(24);
    await expect(allRouteCards.first().locator('a.route-card-link')).toHaveAttribute('href', /^\/routes\/[^/]+\/$/);
    // Starting city filter is removed (Fix 4)
    await expect(page.locator('#routes-start-town')).toHaveCount(0);
    await expect(page.locator('.pagination-nav a[href="/routes/page/2/"]').first()).toBeVisible();

    await page.locator('.pagination-nav a[href="/routes/page/2/"]').first().click();
    await expect(page).toHaveURL(/\/routes\/page\/2\/(?:\?.*)?$/);
    await expect(page.locator('.routes-directory-grid .route-card')).toHaveCount(24);
    expect(expectedRoutes).toBeGreaterThan(24);

    // Hydrated offline TX ZIP filter works on /routes/ (Fix 5)
    const dirZip = page.locator('[data-routes-directory] input[placeholder*="ZIP"]').first();
    if (await dirZip.count() > 0) {
      await dirZip.fill('78701');
      await dirZip.press('Enter');
      await expect(page.locator('[data-routes-directory] .route-card').first()).toBeVisible();
    }

    // Static paginated Places directory (24 per page, own URLs)
    const placesResp = await page.goto('/places/');
    expect(placesResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText('Central Texas Stops & Places');
    const page1Cards = page.locator('.places-grid .place-card');
    await expect(page1Cards).toHaveCount(24);
    await expect(page1Cards.first().locator('a.place-card-link')).toHaveAttribute('href', /^\/places\/[^/]+\/$/);
    await expect(page.locator('.pagination-nav a[href="/places/page/2/"]').first()).toBeVisible();

    await page.locator('.pagination-nav a[href="/places/page/2/"]').first().click();
    await expect(page).toHaveURL(/\/places\/page\/2\/(?:\?.*)?$/);
    await expect(page.locator('.places-grid .place-card')).toHaveCount(24);

    // Cross-links on route and place pages
    await page.goto('/routes/the-three-twisted-sisters-circuit/');
    await expect(page.locator('.more-routes a[href^="/routes/"]').first()).toBeVisible();
    await page.goto('/places/bankersmith-ghost-town-saloon/');
    await expect(page.locator('h1')).toContainText('Bankersmith');
    if (await page.locator('.place-routes').count() > 0) {
      await expect(page.locator('.place-routes a[href^="/routes/"]').first()).toBeVisible();
    }
    expect(expectedPlaces).toBeGreaterThan(0);
  });

  test('legacy root query ?kind=route&id=... redirects cleanly to /map/', async ({ page, isMobile }) => {
    await page.goto('/?kind=route&id=the-three-twisted-sisters-circuit');
    await expect(page).toHaveURL(/\/map\/\?kind=route&id=the-three-twisted-sisters-circuit/);

    const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
    await expect(panel.locator('.detail-title')).toContainText('The Three Twisted Sisters');
  });

  test('blog archive, post detail, RSS feed, posts JSON, and about page load cleanly', async ({ page, request }) => {
    await page.goto('/blog/');
    await expect(page.locator('h1')).toContainText('Blog');
    await expect(page.locator('.breadcrumb')).toContainText('Blog');
    await expect(page.locator('.post-card').first()).toBeVisible();

    // Filter tabs work
    await page.locator('.filter-tab[data-filter="story"]').click();
    await expect(page.locator('.post-card[data-kind="story"]').first()).toBeVisible();
    await expect(page.locator('.post-card[data-kind="announcement"]').first()).toBeHidden();
    await page.locator('.filter-tab[data-filter="announcement"]').click();
    await expect(page.locator('.post-card[data-kind="announcement"]').first()).toBeVisible();

    // Open published welcome post
    await page.locator('.post-card-title a[href="/blog/welcome-to-ride-atlas/"]').click();
    await expect(page).toHaveURL(/\/blog\/welcome-to-ride-atlas\//);
    await expect(page.locator('h1')).toContainText('Welcome to Ride Atlas');
    await expect(page.locator('.related-routes-box')).toBeVisible();

    // RSS feed & iOS JSON endpoints
    const rssResp = await request.get('/blog/feed.xml');
    expect(rssResp.status()).toBe(200);
    expect(await rssResp.text()).toContain('<rss version="2.0"');

    const postJsonResp = await request.get('/data/posts/welcome-to-ride-atlas.json');
    expect(postJsonResp.status()).toBe(200);
    const postJson = await postJsonResp.json();
    expect(postJson.id).toBe('welcome-to-ride-atlas');
    expect(postJson.body_markdown).toContain('Ride Atlas');

    // About page
    await page.goto('/about/');
    await expect(page.locator('h1')).toContainText('About Ride Atlas');
    await expect(page.locator('.breadcrumb')).toContainText('About');
  });
});
