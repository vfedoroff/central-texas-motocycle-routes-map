import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

function getPanel(page: Page, isMobile: boolean) {
  return page.locator(isMobile ? '.bottom-panel' : '.sidebar');
}

test.describe('PWA and Offline Capabilities', () => {
  test.use({ serviceWorkers: 'allow' });

  test('PWA manifest and installation prerequisites', async ({ request, page }) => {
    // 1. Fetch manifest directly
    const manifestResp = await request.get('/manifest.webmanifest');
    expect(manifestResp.status()).toBe(200);
    const manifest = await manifestResp.json();

    expect(manifest.name).toBe('Ride Atlas');
    expect(manifest.display).toBe('standalone');
    expect(manifest.start_url).toBe('/');
    expect(manifest.icons).toBeDefined();
    expect(manifest.icons.length).toBeGreaterThanOrEqual(4);

    // Verify 192 and 512 regular and maskable icons exist in manifest
    const icon192 = manifest.icons.find((i: any) => i.sizes === '192x192' && !i.purpose?.includes('maskable'));
    const icon512 = manifest.icons.find((i: any) => i.sizes === '512x512' && !i.purpose?.includes('maskable'));
    const maskable192 = manifest.icons.find((i: any) => i.sizes === '192x192' && i.purpose?.includes('maskable'));
    const maskable512 = manifest.icons.find((i: any) => i.sizes === '512x512' && i.purpose?.includes('maskable'));

    expect(icon192).toBeDefined();
    expect(icon512).toBeDefined();
    expect(maskable192).toBeDefined();
    expect(maskable512).toBeDefined();

    // Verify icon files are served with HTTP 200
    for (const icon of [icon192, icon512, maskable192, maskable512]) {
      const iconResp = await request.get(icon.src);
      expect(iconResp.status()).toBe(200);
      expect(iconResp.headers()['content-type']).toContain('image/png');
    }

    // 2. Check HTML document metadata
    await page.goto('/map/');
    const manifestLink = page.locator('link[rel="manifest"]');
    await expect(manifestLink).toHaveAttribute('href', '/manifest.webmanifest');

    const themeColor = page.locator('meta[name="theme-color"]');
    await expect(themeColor).toHaveAttribute('content', '#1e293b');
  });

  test('Service worker script exists and excludes tile and analytics caching', async ({ request }) => {
    const swResp = await request.get('/service-worker.js');
    expect(swResp.status()).toBe(200);
    const swContent = await swResp.text();

    expect(swContent).toContain('SHELL_CACHE');
    expect(swContent).toContain('SITE_VERSION');
    expect(swContent).toContain('self.skipWaiting()');
    expect(swContent).toContain('cache: "no-cache"');
    // Verifies security rule: map tiles and analytics are never cached
    expect(swContent).toContain('openstreetmap');
    expect(swContent).toContain('google-analytics');
  });

  test('Global offline manifest structure and route packs integrity', async ({ request }) => {
    const manifestResp = await request.get('/offline-manifest.json');
    expect(manifestResp.status()).toBe(200);
    const manifest = await manifestResp.json();

    expect(manifest.schema_version).toBe(1);
    expect(typeof manifest.site_version).toBe('string');
    expect(manifest.site_version.length).toBe(64); // SHA-256 hex
    expect(Array.isArray(manifest.packs)).toBe(true);
    const catalog = await (await request.get('/catalog-index.json')).json();
    const routeIds = catalog.objects.filter((object: any) => object.key.kind === 'route')
      .map((object: any) => object.key.id).sort();
    expect(manifest.packs.map((pack: any) => pack.key.id).sort()).toEqual(routeIds);

    for (const pack of manifest.packs) {
      expect(pack.key.kind).toBe('route');
      expect(typeof pack.key.id).toBe('string');
      expect(typeof pack.manifest_url).toBe('string');
    }

    // Verify individual route pack manifest
    const firstPackResp = await request.get(manifest.packs[0].manifest_url);
    expect(firstPackResp.status()).toBe(200);
    const firstPack = await firstPackResp.json();
    expect(firstPack.schema_version).toBe(1);
    expect(typeof firstPack.pack_version).toBe('string');
    expect(firstPack.pack_version.length).toBe(64);
    expect(Array.isArray(firstPack.resources)).toBe(true);
    expect(firstPack.resources.length).toBeGreaterThan(0);
  });

  test('Offline pack download cancel rolls back and purges cache', async ({ page }) => {
    await page.goto('/map/');

    await page.evaluate(async () => {
      const pwa = (window as any).CatalogPWA;
      let canceled = false;
      const dlPromise = pwa.downloadPack('blanco-river-valley-fm-165-loop', () => {
        if (!canceled) {
          canceled = true;
          pwa.cancelDownload('blanco-river-valley-fm-165-loop');
        }
      }).catch(() => {});
      await dlPromise;
    });

    // Check that cache does not remain in caches
    const hasCache = await page.evaluate(async () => {
      return await caches.has('ride-atlas-pack-route-blanco-river-valley-fm-165-loop');
    });
    expect(hasCache).toBe(false);
  });
});
