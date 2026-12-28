import { test, expect } from './fixtures';

test.describe('site hub, blog, about, and legacy redirects', () => {
  test('root renders Home Hub with clear purpose, featured routes, and navigation', async ({ page }) => {
    await page.goto('/');

    await expect(page).toHaveTitle(/Ride Atlas/);
    await expect(page.locator('h1')).toContainText('Curated Paved Motorcycle Routes in Central Texas');
    await expect(page.locator('#pillars-heading')).toHaveCount(0);
    await expect(page.locator('#featured-heading')).toHaveCount(0);
    await expect(page.locator('.hero-preview-img')).toBeVisible();
    await expect(page.locator('.hero-actions a[href="/routes/"]')).toContainText('Browse all routes');

    // Top bar links present
    await expect(page.locator('.site-header a[href="/routes/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/places/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/alerts/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/map/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/blog/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/about/"]').first()).toBeVisible();

    // Footer links present (including Report bug and Data Sources)
    await expect(page.locator('.site-footer a[href="/routes/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/places/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/alerts/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/map/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/blog/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/about/"]')).toBeVisible();
    await expect(page.locator('.site-footer a[href="/sources/"]')).toBeVisible();
    await expect(page.locator('.site-footer a', { hasText: 'Report bug' })).toBeVisible();

    // Hero secondary CTA opens /routes/ and links into static route detail pages
    await page.locator('.hero-actions a[href="/routes/"]').click();
    await expect(page).toHaveURL(/\/routes\/$/);
    const routeCards = page.locator('#routes-grid .route-card');
    await expect(routeCards.first()).toHaveAttribute('href', /^\/routes\/[^/]+\/$/);
    await routeCards.first().click();
    await expect(page).toHaveURL(/\/routes\/[^/]+\/$/);
    await expect(page.getByRole('link', { name: 'Download GPX' }).first()).toBeVisible();
    await expect(page.getByRole('link', { name: 'Open on interactive map' })).toBeVisible();
  });

  test('routes and places directory pages list catalog entries and filter by category', async ({ page, request }) => {
    const index = await (await request.get('/catalog-index.json')).json();
    const expectedRoutes = index.objects.filter((o: any) => o.key.kind === 'route').length;
    const expectedPlaces = index.objects.filter((o: any) => o.key.kind === 'place').length;

    const routesResp = await page.goto('/routes/');
    expect(routesResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText('Central Texas Motorcycle Routes');
    const allRouteCards = page.locator('#routes-grid .route-card');
    await expect(allRouteCards).toHaveCount(expectedRoutes);
    await expect(allRouteCards.first()).toHaveAttribute('href', /^\/routes\/[^/]+\/$/);

    const routeFilterTabs = page.locator('.filter-tab[data-filter]');
    const firstNonAllRouteFilter = routeFilterTabs.nth(1);
    const routeFilterSlug = await firstNonAllRouteFilter.getAttribute('data-filter');
    await firstNonAllRouteFilter.click();
    await expect(page).toHaveURL(new RegExp(`/routes/\\?category=${routeFilterSlug}`));
    const visibleRoutes = page.locator(`#routes-grid .route-card[data-category="${routeFilterSlug}"]`);
    expect(await visibleRoutes.count()).toBeGreaterThan(0);
    expect(await visibleRoutes.count()).toBeLessThan(expectedRoutes);

    // Search combines with category reset and duration / starting town filters
    await routeFilterTabs.first().click();
    await page.locator('#routes-search').fill('Twisted Sisters');
    await expect(page.locator('#routes-visible-count')).toContainText(`Showing 1 of ${expectedRoutes}`);
    await page.locator('#routes-search').fill('');
    await page.locator('.filter-tab[data-duration="full-day"]').click();
    await expect(page).toHaveURL(/duration=full-day/);
    await page.locator('.filter-tab[data-duration="all"]').click();
    await expect(page.locator('#routes-start-town')).toBeVisible();

    // Static paginated Places directory (24 per page, own URLs, cross-page filter & search)
    const placesResp = await page.goto('/places/');
    expect(placesResp?.status()).toBe(200);
    await expect(page.locator('h1')).toContainText('Central Texas Stops & Places');
    const page1Cards = page.locator('#places-grid .place-card');
    await expect(page1Cards).toHaveCount(24);
    await expect(page1Cards.first()).toHaveAttribute('href', /^\/places\/[^/]+\/$/);
    await expect(page.locator('#places-pagination a[href="/places/page/2/"]').first()).toBeVisible();

    await page.locator('#places-pagination a[href="/places/page/2/"]').first().click();
    await expect(page).toHaveURL(/\/places\/page\/2\/$/);
    await expect(page.locator('#places-grid .place-card')).toHaveCount(24);

    // Filter across ALL places from page 2
    await page.goto('/places/');
    const placeFilterTabs = page.locator('.filter-tab[data-filter]');
    const firstNonAllPlaceFilter = placeFilterTabs.nth(1);
    const placeFilterSlug = await firstNonAllPlaceFilter.getAttribute('data-filter');
    await firstNonAllPlaceFilter.click();
    await expect(page).toHaveURL(new RegExp(`/places/\\?category=${placeFilterSlug}`));
    const visiblePlaces = page.locator(`#places-grid .place-card[data-category="${placeFilterSlug}"]`);
    expect(await visiblePlaces.count()).toBeGreaterThan(0);
    expect(await visiblePlaces.count()).toBeLessThanOrEqual(24);

    // Search filters across all places (including items beyond page 1)
    await placeFilterTabs.first().click();
    await page.locator('#places-search').fill('Wedding Oak');
    await expect(page.locator('#places-visible-count')).toContainText(new RegExp(`Showing [1-9]\\d* of ${expectedPlaces}`));
    await expect(page.locator('#places-grid .place-card').first()).toContainText('Wedding Oak');

    // Cross-links on route and place pages
    await page.goto('/routes/the-three-twisted-sisters-circuit/');
    await expect(page.locator('.more-routes a[href^="/routes/"]').first()).toBeVisible();
    await page.goto('/places/bankersmith-ghost-town-saloon/');
    await expect(page.locator('h1')).toContainText('Bankersmith');
    if (await page.locator('.place-routes').count() > 0) {
      await expect(page.locator('.place-routes a[href^="/routes/"]').first()).toBeVisible();
    }
  });

  test('legacy root query ?kind=route&id=... redirects cleanly to /map/', async ({ page, isMobile }) => {
    await page.goto('/?kind=route&id=the-three-twisted-sisters-circuit');
    await expect(page).toHaveURL(/\/map\/\?kind=route&id=the-three-twisted-sisters-circuit/);

    const panel = page.locator(isMobile ? '.bottom-panel' : '.sidebar');
    await expect(panel.locator('.detail-title')).toContainText('The Three Twisted Sisters');
  });

  test('blog archive, post detail, RSS feed, posts JSON, and about page load cleanly', async ({ page, request }) => {
    await page.goto('/blog/');
    await expect(page.locator('h1')).toContainText('Ride Log');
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
