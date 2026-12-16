import { test, expect } from './fixtures';

test.describe('site hub, blog, about, and legacy redirects', () => {
  test('root renders Home Hub with clear purpose, featured routes, and navigation', async ({ page }) => {
    await page.goto('/');

    await expect(page).toHaveTitle(/Ride Atlas/);
    await expect(page.locator('h1')).toContainText('Curated Paved Motorcycle Routes in Central Texas');
    await expect(page.locator('#pillars-heading')).toContainText('What You Can Do on Ride Atlas');
    await expect(page.locator('#featured-heading')).toContainText('Featured Starter Rides');
    await expect(page.locator('.route-card')).toHaveCount(4);

    // Top bar links present
    await expect(page.locator('.site-header a[href="/map/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/blog/"]').first()).toBeVisible();
    await expect(page.locator('.site-header a[href="/about/"]').first()).toBeVisible();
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
    await expect(page.locator('.post-card').first()).toBeVisible();

    // Filter tabs work
    await page.locator('.filter-tab[data-filter="story"]').click();
    await expect(page.locator('#blog-filter-empty')).toBeVisible();
    await page.locator('.filter-tab[data-filter="announcement"]').click();
    await expect(page.locator('.post-card[data-kind="announcement"]').first()).toBeVisible();

    // Open published welcome post
    await page.locator('.post-card-title a').first().click();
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
  });
});
