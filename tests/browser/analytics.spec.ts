import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

function getPanel(page: Page, isMobile: boolean) {
  return page.locator(isMobile ? '.bottom-panel' : '.sidebar');
}

test.describe('catalog analytics', () => {
  test('zero Google network requests on default local preview (dev build)', async ({ page, isMobile }) => {
    const googleRequests: string[] = [];

    // Intercept any potential Google Analytics / GTM requests
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    // Perform interactions: select route, apply filter, search
    const firstCard = panel.locator('.result-card').first();
    await expect(firstCard).toBeVisible();
    await firstCard.scrollIntoViewIfNeeded();
    await firstCard.click();
    await expect(panel.locator('.detail-title')).toBeVisible();
    await panel.locator('.btn-back-to-results').click();

    await panel.locator('.btn-toggle-filters').click();
    const twistiesPill = panel.locator('.inline-category-pills .cat-pill', { hasText: 'Twisties' });
    if (await twistiesPill.isVisible()) {
      await twistiesPill.click();
    }

    const searchInput = panel.locator('.input-search');
    await searchInput.fill('river');
    await page.waitForTimeout(300);

    expect(googleRequests).toHaveLength(0);
  });

  test('zero Google requests on static route page in local preview and when declined', async ({ page }) => {
    const googleRequests: string[] = [];
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    await page.goto('/routes/the-three-twisted-sisters-circuit/');
    await expect(page.locator('h1')).toBeVisible();
    await page.waitForTimeout(200);
    expect(googleRequests).toHaveLength(0);

    await page.addInitScript(() => {
      localStorage.setItem('catalog_analytics_consent', 'declined');
    });
    await page.goto('/routes/the-three-twisted-sisters-circuit/');
    await expect(page.locator('h1')).toBeVisible();
    await page.waitForTimeout(200);
    expect(googleRequests).toHaveLength(0);
  });

  test('zero Google requests when consent is explicitly declined', async ({ page, isMobile }) => {
    const googleRequests: string[] = [];
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    // Pre-seed localStorage with declined consent
    await page.addInitScript(() => {
      localStorage.setItem('catalog_analytics_consent', 'declined');
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    await panel.locator('.result-card').first().click();
    await expect(panel.locator('.detail-title')).toBeVisible();

    expect(googleRequests).toHaveLength(0);
  });

  test('zero Google requests when analytics is disabled in config', async ({ page, isMobile }) => {
    const googleRequests: string[] = [];
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    await page.addInitScript(() => {
      localStorage.setItem('catalog_analytics_consent', 'allowed');
      window['__CATALOG_CONFIG__'] = {
        environment: 'production',
        analytics: {
          enabled: false,
          measurement_id: 'G-TEST1234',
          production_host: '127.0.0.1',
        },
      };
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    await panel.locator('.result-card').first().click();
    await expect(panel.locator('.detail-title')).toBeVisible();

    expect(googleRequests).toHaveLength(0);
  });

  test('zero Google requests when environment is not production', async ({ page, isMobile }) => {
    const googleRequests: string[] = [];
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    await page.addInitScript(() => {
      localStorage.setItem('catalog_analytics_consent', 'allowed');
      window['__CATALOG_CONFIG__'] = {
        environment: 'development',
        analytics: {
          enabled: true,
          measurement_id: 'G-TEST1234',
          production_host: '127.0.0.1',
        },
      };
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    await panel.locator('.result-card').first().click();
    await expect(panel.locator('.detail-title')).toBeVisible();

    expect(googleRequests).toHaveLength(0);
  });

  test('zero Google requests when hostname mismatches production_host', async ({ page, isMobile }) => {
    const googleRequests: string[] = [];
    await page.route(/(googletagmanager|google-analytics)\.com/, (route) => {
      googleRequests.push(route.request().url());
      return route.abort();
    });

    await page.addInitScript(() => {
      localStorage.setItem('catalog_analytics_consent', 'allowed');
      window['__CATALOG_CONFIG__'] = {
        environment: 'production',
        analytics: {
          enabled: true,
          measurement_id: 'G-TEST1234',
          production_host: 'central-texas-routes-map.netlify.app', // differs from 127.0.0.1
        },
      };
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    await panel.locator('.result-card').first().click();
    await expect(panel.locator('.detail-title')).toBeVisible();

    expect(googleRequests).toHaveLength(0);
  });

  test('consent banner is not shown on /map/ under default-on opt-out model', async ({ page, isMobile }) => {
    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    await expect(page.locator('.consent-banner')).toHaveCount(0);
  });

  test('privacy settings modal defaults to allowed and toggles declined/allowed preference', async ({ page, isMobile }) => {
    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    // Open Privacy Settings dialog
    if (isMobile) {
      const mobilePrivacy = page.locator('.mobile-panel-footer .btn-mobile-privacy');
      await mobilePrivacy.scrollIntoViewIfNeeded();
      await mobilePrivacy.click();
    } else {
      await page.locator('.sidebar-footer .btn-privacy-settings').click();
    }

    const dialog = page.locator('.privacy-dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog.locator('.privacy-status-value')).toContainText('Analytics Allowed (default)');

    // Decline analytics
    await dialog.locator('.btn-toggle-consent-decline').click();
    await expect(dialog.locator('.privacy-status-value')).toContainText('Analytics Declined');
    let stored = await page.evaluate(() => localStorage.getItem('catalog_analytics_consent'));
    expect(stored).toBe('declined');

    // Allow analytics
    await dialog.locator('.btn-toggle-consent-allow').click();
    await expect(dialog.locator('.privacy-status-value')).toContainText('Analytics Allowed');
    stored = await page.evaluate(() => localStorage.getItem('catalog_analytics_consent'));
    expect(stored).toBe('allowed');

    // Close dialog
    await dialog.locator('.btn-close-privacy').click();
    await expect(dialog).not.toBeVisible();
  });

  test('static privacy page renders opt-out policy details and interactive consent controls', async ({ page }) => {
    await page.goto('/privacy/');
    await expect(page.locator('h1')).toHaveText('Privacy Policy');

    // Check event documentation
    await expect(page.locator('body')).toContainText('page_view');
    await expect(page.locator('body')).toContainText('catalog_object_open');
    await expect(page.locator('body')).toContainText('catalog_filter_apply');
    await expect(page.locator('body')).toContainText('catalog_search_empty');
    await expect(page.locator('body')).toContainText('catalog_maps_click');
    await expect(page.locator('body')).toContainText('catalog_gpx_download');
    await expect(page.locator('body')).toContainText('catalog_share');
    await expect(page.locator('body')).toContainText('catalog_open_map_click');

    // Default state is Allowed (default)
    const badge = page.locator('#consent-status-badge');
    await expect(badge).toHaveText('Allowed (default)');

    // Decline then Allow
    const btnDecline = page.locator('#btn-decline-consent');
    await btnDecline.click();
    await expect(badge).toHaveText('Declined');

    const btnAllow = page.locator('#btn-allow-consent');
    await btnAllow.click();
    await expect(badge).toHaveText('Allowed');
  });

  test('production fixture on /map/ enables default-on page_view and triggers sanitized events', async ({ page, isMobile }) => {
    // Stub gtag to capture events and payloads in window.__gtag_calls without pre-seeding consent
    await page.addInitScript(() => {
      window['__CATALOG_DISABLE_SCRIPT_INJECTION__'] = true;
      localStorage.removeItem('catalog_analytics_consent');

      window['__CATALOG_CONFIG__'] = {
        environment: 'production',
        analytics: {
          enabled: true,
          measurement_id: 'G-PROD1234',
          production_host: window.location.hostname || '127.0.0.1',
        },
      };

      window['__gtag_calls'] = [];
      window['gtag'] = function (...args: any[]) {
        window['__gtag_calls'].push(args);
      };
    });

    await page.goto('/map/');
    const panel = getPanel(page, isMobile);
    await expect(panel.locator('.results-list')).toBeVisible();

    // Verify config was initialized with page_view enabled and privacy-preserving settings
    const initialConfigCalls = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'config');
    });
    expect(initialConfigCalls.length).toBeGreaterThanOrEqual(1);
    expect(initialConfigCalls[0][1]).toBe('G-PROD1234');
    expect(initialConfigCalls[0][2]).toMatchObject({
      send_page_view: true,
      allow_google_signals: false,
      restricted_data_processing: true,
    });

    // 1. catalog_object_open event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    await panel.locator('.result-card').first().click();
    await expect(panel.locator('.detail-title')).toBeVisible();

    const openEvents = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_object_open');
    });
    expect(openEvents).toHaveLength(1);
    expect(openEvents[0][2]).toHaveProperty('object_kind');
    expect(openEvents[0][2]).toHaveProperty('object_id');
    expect(Object.keys(openEvents[0][2]).sort()).toEqual(['object_id', 'object_kind']);

    // 2. catalog_maps_click event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    const mapsLink = panel.locator('.detail-maps-link').first();
    if (await mapsLink.isVisible()) {
      await mapsLink.evaluate((el) => el.addEventListener('click', (e) => e.preventDefault(), { once: true }));
      await mapsLink.click();
      const mapsEvents = await page.evaluate(() => {
        return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_maps_click');
      });
      expect(mapsEvents).toHaveLength(1);
      expect(mapsEvents[0][2]).toHaveProperty('object_kind');
      expect(mapsEvents[0][2]).toHaveProperty('object_id');
      expect(Object.keys(mapsEvents[0][2]).sort()).toEqual(['object_id', 'object_kind']);
    }

    // 3. catalog_gpx_download event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    const gpxLink = panel.locator('.detail-gpx-download');
    if (await gpxLink.isVisible()) {
      await gpxLink.evaluate((el) => el.addEventListener('click', (e) => e.preventDefault(), { once: true }));
      await gpxLink.click();
      const gpxEvents = await page.evaluate(() => {
        return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_gpx_download');
      });
      expect(gpxEvents).toHaveLength(1);
      expect(gpxEvents[0][2]).toEqual({
        object_kind: 'route',
        object_id: expect.any(String),
      });
    }

    // 4. catalog_share event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    const shareBtn = panel.locator('.btn-copy-route-link');
    if (await shareBtn.isVisible()) {
      await shareBtn.click();
      const shareEvents = await page.evaluate(() => {
        return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_share');
      });
      expect(shareEvents).toHaveLength(1);
      expect(Object.keys(shareEvents[0][2]).sort()).toEqual(['object_id', 'object_kind']);
    }

    // Close details
    await panel.locator('.btn-back-to-results').click();
    await expect(panel.locator('.results-list')).toBeVisible();

    // 5. catalog_filter_apply event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    await panel.locator('.btn-toggle-filters').click();
    const twistiesPill = panel.locator('.inline-category-pills .cat-pill', { hasText: 'Twisties' });
    await twistiesPill.click();

    const filterEvents = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_filter_apply');
    });
    expect(filterEvents).toHaveLength(1);
    expect(filterEvents[0][2]).toEqual({
      category: 'Twisties & Canyons',
    });

    // 6. catalog_search_empty event
    await page.evaluate(() => { window['__gtag_calls'] = []; });
    const searchInput = panel.locator('.input-search');
    await searchInput.fill('nonexistent-query-xyz-999');

    await expect.poll(async () => {
      return page.evaluate(() => {
        return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_search_empty');
      });
    }).toHaveLength(1);

    const emptyEvents = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event' && call[1] === 'catalog_search_empty');
    });
    expect(emptyEvents[0][2]).toEqual({
      result_count: 0,
    });

    // 7. Declining consent sends consent update 'denied' and halts further events
    await page.evaluate(() => {
      window['__gtag_calls'] = [];
      window['CatalogAnalytics'].setConsent('declined');
    });
    const denyConsentCalls = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'consent' && call[1] === 'update');
    });
    expect(denyConsentCalls).toHaveLength(1);
    expect(denyConsentCalls[0][2]).toEqual({ analytics_storage: 'denied' });

    await page.evaluate(() => { window['__gtag_calls'] = []; });
    await searchInput.fill('');
    await page.waitForTimeout(300);
    const postCard = panel.locator('.result-card').first();
    await postCard.scrollIntoViewIfNeeded();
    await postCard.click({ force: true });

    const postDeclineEvents = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event');
    });
    expect(postDeclineEvents).toHaveLength(0);

    // 8. Re-allowing consent sends consent update 'granted'
    await page.evaluate(() => {
      window['__gtag_calls'] = [];
      window['CatalogAnalytics'].setConsent('allowed');
    });
    const grantConsentCalls = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'consent' && call[1] === 'update');
    });
    expect(grantConsentCalls).toHaveLength(1);
    expect(grantConsentCalls[0][2]).toEqual({ analytics_storage: 'granted' });
  });

  test('production fixture on static route page enables page_view and tracks delegated clicks', async ({ page }) => {
    await page.addInitScript(() => {
      window['__CATALOG_DISABLE_SCRIPT_INJECTION__'] = true;
      localStorage.removeItem('catalog_analytics_consent');

      window['__CATALOG_CONFIG__'] = {
        environment: 'production',
        analytics: {
          enabled: true,
          measurement_id: 'G-PROD1234',
          production_host: window.location.hostname || '127.0.0.1',
        },
      };

      window['__gtag_calls'] = [];
      window['gtag'] = function (...args: any[]) {
        window['__gtag_calls'].push(args);
      };
    });

    await page.goto('/routes/the-three-twisted-sisters-circuit/');
    await expect(page.locator('h1')).toBeVisible();

    const configCalls = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'config');
    });
    expect(configCalls.length).toBeGreaterThanOrEqual(1);
    expect(configCalls[0][1]).toBe('G-PROD1234');
    expect(configCalls[0][2]).toMatchObject({
      send_page_view: true,
      allow_google_signals: false,
      restricted_data_processing: true,
    });

    // Prevent navigation/downloads before clicking tracked elements
    await page.evaluate(() => {
      window['__gtag_calls'] = [];
      document.addEventListener('click', (e) => {
        const target = e.target as HTMLElement | null;
        if (target && target.closest('a, button')) {
          e.preventDefault();
        }
      }, true);
    });

    await page.locator('.btn-download-gpx').click();
    await page.locator('.btn-google-maps').click();
    await page.locator('#btn-share-route').click();
    await page.locator('.cta-open-map').click();

    const events = await page.evaluate(() => {
      return (window['__gtag_calls'] || []).filter((call: any[]) => call[0] === 'event');
    });

    const byName = new Map<string, any>();
    for (const ev of events) {
      byName.set(ev[1], ev[2]);
    }

    const expectedPayload = {
      object_kind: 'route',
      object_id: 'the-three-twisted-sisters-circuit',
    };
    expect(byName.get('catalog_gpx_download')).toEqual(expectedPayload);
    expect(byName.get('catalog_maps_click')).toEqual(expectedPayload);
    expect(byName.get('catalog_share')).toEqual(expectedPayload);
    expect(byName.get('catalog_open_map_click')).toEqual(expectedPayload);
  });
});
