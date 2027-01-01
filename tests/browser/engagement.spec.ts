import { expect, test, type Page } from '@playwright/test';

const ROUTE_ID = 'austin-to-llano-hill-country-blast';
const PLACE_ID = 'alamo-springs-cafe';
const FUEL_ID = 'fuel-curated-foodie-s-corner';
const POST_ID = '2026-12-22-five-new-routes-out-west';

interface MockState {
  routes: Record<string, { likes: number; rode: number }>;
  places: Record<string, { likes: number; been_here: number }>;
  posts: Record<string, { likes: number }>;
  me: {
    uid: string;
    profile: { display_name: string; bike: string | null };
    routes: Record<string, { liked: boolean; rode: boolean; bookmarked?: boolean }>;
    places: Record<string, { liked: boolean; been_here: boolean; bookmarked?: boolean }>;
    posts: Record<string, { liked: boolean; bookmarked?: boolean }>;
  };
  reports: unknown[];
  syncCalls: unknown[];
}

function createInitialMockState(): MockState {
  return {
    routes: {
      [ROUTE_ID]: { likes: 7, rode: 19 },
    },
    places: {
      [PLACE_ID]: { likes: 4, been_here: 11 },
      [FUEL_ID]: { likes: 5, been_here: 12 },
    },
    posts: {
      [POST_ID]: { likes: 3 },
    },
    me: {
      uid: 'mock-uid-1',
      profile: { display_name: 'Rider', bike: null },
      routes: {},
      places: {},
      posts: {},
    },
    reports: [],
    syncCalls: [],
  };
}

async function installAuthMock(page: Page, initialSignedIn = false) {
  await page.addInitScript((startSignedIn: boolean) => {
    let currentUser: { uid: string; displayName: string; idToken: string } | null = startSignedIn
      ? { uid: 'mock-uid-1', displayName: 'Alex Rider', idToken: 'dev:mock-uid-1:Alex' }
      : null;
    const listeners = new Set<(u: typeof currentUser) => void>();

    (window as unknown as Record<string, unknown>).__RIDE_ATLAS_AUTH_MOCK__ = {
      getCurrentUser: () => currentUser,
      signIn: async () => {
        currentUser = {
          uid: 'mock-uid-1',
          displayName: 'Alex Rider',
          idToken: 'dev:mock-uid-1:Alex',
        };
        listeners.forEach((cb) => cb(currentUser));
        return currentUser;
      },
      signOut: async () => {
        currentUser = null;
        listeners.forEach((cb) => cb(currentUser));
      },
      deleteUser: async () => {
        currentUser = null;
        listeners.forEach((cb) => cb(currentUser));
      },
      onAuthStateChanged: (cb: (u: typeof currentUser) => void) => {
        listeners.add(cb);
        cb(currentUser);
        return () => listeners.delete(cb);
      },
    };
  }, initialSignedIn);
}

async function mockEngagementApi(page: Page, state: MockState, failSummary = false) {
  await page.route('**/api/v1/bootstrap', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        catalog_version: 'test',
        site_url: 'http://127.0.0.1:8000',
        endpoints: {
          catalog_index: '/catalog-index.json',
          posts_index: '/data/posts-index.json',
          conditions: '/api/v1/conditions',
          health: '/api/v1/health',
          engagement: '/api/v1/engagement',
          reports: '/api/v1/reports',
        },
        features: {
          blog: true,
          conditions_api: true,
          offline_packs: true,
          engagement: !failSummary,
          reports: !failSummary,
        },
        auth: failSummary
          ? null
          : {
              enabled: true,
              project_id: 'mock-project',
              api_key: 'mock-key',
              auth_domain: 'mock.example.com',
              providers: ['apple', 'google'],
            },
      }),
    });
  });

  await page.route('**/api/v1/engagement', async (route) => {
    if (failSummary) {
      await route.fulfill({
        status: 503,
        contentType: 'application/json',
        body: JSON.stringify({ error: 'engagement_unavailable', message: 'Offline' }),
      });
      return;
    }
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        schema_version: 1,
        updated_at: '2026-12-31T12:00:00Z',
        routes: state.routes,
        places: state.places,
        posts: state.posts,
      }),
    });
  });

  await page.route('**/api/v1/engagement/*/*', async (route) => {
    const req = route.request();
    const url = new URL(req.url());
    const parts = url.pathname.split('/').filter(Boolean);
    const kind = parts[parts.length - 2] as 'route' | 'place' | 'post';
    const id = parts[parts.length - 1];
    const body = req.postDataJSON() as {
      liked?: boolean;
      rode?: boolean;
      been_here?: boolean;
      bookmarked?: boolean;
    };

    if (kind === 'route') {
      const prev = state.me.routes[id] ?? { liked: false, rode: false, bookmarked: false };
      const counts = state.routes[id] ?? { likes: 0, rode: 0 };
      const liked = body.liked ?? prev.liked;
      const rode = body.rode ?? prev.rode;
      const bookmarked = body.bookmarked ?? Boolean(prev.bookmarked);
      if (liked !== prev.liked) counts.likes = Math.max(0, counts.likes + (liked ? 1 : -1));
      if (rode !== prev.rode) counts.rode = Math.max(0, counts.rode + (rode ? 1 : -1));
      if (!liked && !rode && !bookmarked) delete state.me.routes[id];
      else state.me.routes[id] = { liked, rode, bookmarked };
      state.routes[id] = counts;
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          kind,
          id,
          liked,
          rode,
          bookmarked,
          likes: counts.likes,
          rode_count: counts.rode,
        }),
      });
      return;
    }

    if (kind === 'place') {
      const prev = state.me.places[id] ?? { liked: false, been_here: false, bookmarked: false };
      const counts = state.places[id] ?? { likes: 0, been_here: 0 };
      const liked = body.liked ?? prev.liked;
      const been = body.been_here ?? prev.been_here;
      const bookmarked = body.bookmarked ?? Boolean(prev.bookmarked);
      if (liked !== prev.liked) counts.likes = Math.max(0, counts.likes + (liked ? 1 : -1));
      if (been !== prev.been_here) counts.been_here = Math.max(0, counts.been_here + (been ? 1 : -1));
      if (!liked && !been && !bookmarked) delete state.me.places[id];
      else state.me.places[id] = { liked, been_here: been, bookmarked };
      state.places[id] = counts;
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          kind,
          id,
          liked,
          been_here: been,
          bookmarked,
          likes: counts.likes,
          been_here_count: counts.been_here,
        }),
      });
      return;
    }

    const prev = state.me.posts[id] ?? { liked: false, bookmarked: false };
    const counts = state.posts[id] ?? { likes: 0 };
    const liked = body.liked ?? prev.liked;
    const bookmarked = body.bookmarked ?? Boolean(prev.bookmarked);
    if (liked !== prev.liked) counts.likes = Math.max(0, counts.likes + (liked ? 1 : -1));
    if (!liked && !bookmarked) delete state.me.posts[id];
    else state.me.posts[id] = { liked, bookmarked };
    state.posts[id] = counts;
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ kind, id, liked, bookmarked, likes: counts.likes }),
    });
  });

  await page.route('**/api/v1/me/engagement', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify(state.me),
    });
  });

  await page.route('**/api/v1/me/sync-local', async (route) => {
    const payload = route.request().postDataJSON() as {
      rode_routes?: string[];
      been_places?: string[];
      bookmarked_routes?: string[];
      bookmarked_places?: string[];
    };
    state.syncCalls.push(payload);
    for (const rid of payload.rode_routes ?? []) {
      const prev = state.me.routes[rid] ?? { liked: false, rode: false, bookmarked: false };
      if (!prev.rode) {
        state.routes[rid] = {
          likes: state.routes[rid]?.likes ?? 0,
          rode: (state.routes[rid]?.rode ?? 0) + 1,
        };
      }
      state.me.routes[rid] = { liked: prev.liked, rode: true, bookmarked: Boolean(prev.bookmarked) };
    }
    for (const pid of payload.been_places ?? []) {
      const prev = state.me.places[pid] ?? { liked: false, been_here: false, bookmarked: false };
      if (!prev.been_here) {
        state.places[pid] = {
          likes: state.places[pid]?.likes ?? 0,
          been_here: (state.places[pid]?.been_here ?? 0) + 1,
        };
      }
      state.me.places[pid] = {
        liked: prev.liked,
        been_here: true,
        bookmarked: Boolean(prev.bookmarked),
      };
    }
    for (const rid of payload.bookmarked_routes ?? []) {
      const prev = state.me.routes[rid] ?? { liked: false, rode: false, bookmarked: false };
      state.me.routes[rid] = { liked: prev.liked, rode: prev.rode, bookmarked: true };
    }
    for (const pid of payload.bookmarked_places ?? []) {
      const prev = state.me.places[pid] ?? { liked: false, been_here: false, bookmarked: false };
      state.me.places[pid] = { liked: prev.liked, been_here: prev.been_here, bookmarked: true };
    }
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify(state.me),
    });
  });

  await page.route('**/api/v1/me/profile', async (route) => {
    const payload = route.request().postDataJSON() as { display_name: string; bike?: string | null };
    state.me.profile = {
      display_name: payload.display_name,
      bike: payload.bike ?? null,
    };
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify(state.me.profile),
    });
  });

  await page.route('**/api/v1/me', async (route) => {
    if (route.request().method() === 'DELETE') {
      await route.fulfill({ status: 204 });
      return;
    }
    await route.continue();
  });

  await page.route('**/api/v1/reports', async (route) => {
    const payload = route.request().postDataJSON();
    state.reports.push(payload);
    await route.fulfill({
      status: 201,
      contentType: 'application/json',
      body: JSON.stringify({
        status: 'submitted',
        issue_number: 42,
      }),
    });
  });
}

test('route page shows public counts, requires sign-in for check-in and like, and updates profile', async ({
  page,
}) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto(`/routes/${ROUTE_ID}/`);

  const likeBtn = page.locator('.engagement-bar .engagement-btn', { hasText: 'Like' }).first();
  const rideBtn = page.locator('.engagement-bar .engagement-btn', { hasText: 'I rode this' }).first();
  await expect(likeBtn).toContainText('7');
  await expect(rideBtn).toContainText('19 rode');

  // Clicking "I rode this" while signed out opens native <dialog> Sign-in modal
  await rideBtn.click();
  const signInDialog = page.locator('#ra-signin-dialog');
  await expect(signInDialog).toBeVisible();
  await expect(signInDialog.getByRole('button', { name: 'Continue with Apple' })).toBeVisible();
  await expect(signInDialog.getByRole('button', { name: 'Continue with Google' })).toBeVisible();

  // Sign in via Google -> applies pending "I rode this" check-in (19 -> 20)
  await signInDialog.getByRole('button', { name: 'Continue with Google' }).click();
  await expect(signInDialog).toBeHidden();
  await expect(page.locator('.engagement-bar .engagement-btn.is-checked')).toContainText('20 rode');

  // Clicking Like while signed in updates counter immediately (7 -> 8)
  await page.locator('.engagement-bar .engagement-btn', { hasText: 'Like' }).first().click();
  await expect(page.locator('.engagement-bar .engagement-btn.is-liked')).toContainText('8');

  // Edit profile and verify updated display name in header
  await page.locator('.btn-account-pill.is-signed-in').click();
  const profileDialog = page.locator('#ra-profile-dialog');
  await expect(profileDialog).toBeVisible();
  await profileDialog.getByLabel('Display name').fill('Hill Country Alex');
  await profileDialog.getByLabel('Bike (optional)').fill('Triumph Tiger 900');
  await profileDialog.getByRole('button', { name: 'Save profile' }).click();
  await expect(profileDialog.getByText('Profile saved.')).toBeVisible();
  await profileDialog.getByRole('button', { name: 'Close' }).click();
  await expect(page.locator('.btn-account-pill.is-signed-in')).toContainText('Hill Country Alex');
});

test('in-app report flow submits issue from route page and footer link', async ({ page }) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto(`/routes/${ROUTE_ID}/`);
  await page.getByRole('button', { name: 'Report issue' }).click();

  const reportDialog = page.locator('#ra-report-dialog');
  await expect(reportDialog).toBeVisible();
  await reportDialog.locator('textarea').fill('Low-water crossing closed after storms near mile 6.');

  // Signed-out inline sign-in preserves typed text
  await reportDialog.getByRole('button', { name: 'Continue with Apple' }).click();
  await expect(reportDialog.locator('textarea')).toHaveValue(
    'Low-water crossing closed after storms near mile 6.',
  );

  await reportDialog.getByRole('button', { name: 'Send report' }).click();
  await expect(reportDialog.getByText('Report submitted (#42).')).toBeVisible();
  expect(state.reports.length).toBe(1);
});

test('place page handles 503 degradation gracefully without page errors', async ({
  page,
}) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state, true);

  const errors: string[] = [];
  page.on('pageerror', (err) => errors.push(err.message));

  await page.goto(`/places/${PLACE_ID}/`);
  const beenBtn = page.locator('.engagement-bar .engagement-btn', { hasText: 'Been here' });
  await expect(beenBtn).toBeVisible();
  expect(errors).toEqual([]);
});

test('map header shows account pill and details panel displays engagement bar', async ({
  page,
}, testInfo) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto(`/map/?kind=route&id=${ROUTE_ID}`);
  await expect(page.locator('.map-site-header .btn-account-pill')).toContainText('Sign in');
  const scope =
    testInfo.project.name === 'mobile-chrome'
      ? '.panel-content .detail-view .engagement-bar'
      : '.sidebar .detail-view .engagement-bar';
  await expect(page.locator(scope)).toBeVisible();
});

test('map list card shows quick-like and quick-checkin buttons and clicking opens sign-in without opening details', async ({
  page,
}, testInfo) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto('/map/');
  const listScope = testInfo.project.name === 'mobile-chrome' ? '.panel-content' : '.sidebar';
  const card = page.locator(`${listScope} .result-card[data-id="${ROUTE_ID}"]`);
  const cardLike = card.locator('.btn-card-like');
  const cardCheckin = card.locator('.btn-card-checkin');
  await expect(cardLike).toContainText('7');
  await expect(cardCheckin).toContainText('19');
  await cardLike.click();
  await expect(page.locator('#ra-signin-dialog')).toBeVisible();
  await expect(page.locator(`${listScope} .detail-view`)).toHaveCount(0);

  await page.locator('#ra-signin-dialog .ra-dialog-close').click();
  await expect(page.locator('#ra-signin-dialog')).toBeHidden();
  await cardCheckin.click();
  await expect(page.locator('#ra-signin-dialog')).toBeVisible();
  await expect(page.locator(`${listScope} .detail-view`)).toHaveCount(0);
});

test('fuel tab cards show quick-like and quick-checkin buttons and clicking opens sign-in', async ({
  page,
}, testInfo) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto('/map/');
  const listScope = testInfo.project.name === 'mobile-chrome' ? '.panel-content' : '.sidebar';
  await page.locator(`${listScope}`).getByRole('tab', { name: 'Fuel' }).click();

  const fuelCard = page
    .locator(`${listScope} .fuel-panel-card`)
    .filter({ hasText: "Foodie's Corner" })
    .first();
  await expect(fuelCard.locator('.btn-card-like')).toContainText('5');
  await expect(fuelCard.locator('.btn-card-checkin')).toContainText('12');
  await fuelCard.locator('.btn-card-checkin').click();
  await expect(page.locator('#ra-signin-dialog')).toBeVisible();
});

test('compact bookmark button on map card requires sign-in, syncs with detail view, and filters Bookmarked only', async ({
  page,
}, testInfo) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto('/map/');
  const listScope = testInfo.project.name === 'mobile-chrome' ? '.panel-content' : '.sidebar';
  const card = page.locator(`${listScope} .result-card[data-id="${ROUTE_ID}"]`);
  const cardBookmark = card.locator('.btn-card-bookmark');

  await expect(cardBookmark).toBeVisible();
  await expect(cardBookmark).toHaveAttribute('aria-pressed', 'false');

  // Clicking bookmark while signed out opens sign-in dialog without opening details
  await cardBookmark.click();
  const signInDialog = page.locator('#ra-signin-dialog');
  await expect(signInDialog).toBeVisible();
  await expect(signInDialog).toContainText('bookmark this item');
  await expect(page.locator(`${listScope} .detail-view`)).toHaveCount(0);

  // Signing in applies pending bookmark; bookmarks live inside Rider Profile, not in header
  await signInDialog.getByRole('button', { name: 'Continue with Google' }).click();
  await expect(signInDialog).toBeHidden();
  await expect(cardBookmark).toHaveClass(/is-bookmarked/);
  await expect(cardBookmark).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.map-site-header .btn-account-bookmarks')).toHaveCount(0);

  await page.locator('.map-site-header .btn-account-pill.is-signed-in').click();
  const profileDialog = page.locator('#ra-profile-dialog');
  await expect(profileDialog.locator('.ra-profile-stat-link[href="/bookmarks/"]')).toContainText('1');
  await expect(profileDialog.locator('.ra-profile-bookmarks-link')).toHaveAttribute(
    'href',
    '/bookmarks/',
  );
  await profileDialog.getByRole('button', { name: 'Close' }).click();
  await expect(profileDialog).toBeHidden();

  // Filter by "Bookmarked only"
  await page.locator(`${listScope} .btn-toggle-filters`).click();
  await page.locator(`${listScope} .checkbox-saved`).check();
  await page.locator(`${listScope} .btn-done-filters`).click();
  await expect(page.locator(`${listScope} .result-card`)).toHaveCount(1);
  await expect(page.locator(`${listScope} .result-card`).first()).toHaveAttribute('data-id', ROUTE_ID);

  // Opening details shows synced Bookmarked state in engagement bar
  await card.click();
  const detailBookmark = page.locator(`${listScope} .detail-view .engagement-btn.is-bookmarked`);
  await expect(detailBookmark).toContainText('Bookmarked');
});

test('legacy IndexedDB saved objects migrate to account bookmarks on sign-in', async ({ page }) => {
  const state = createInitialMockState();
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto('/map/');
  await page.evaluate(async (routeId) => {
    await (window as any).CatalogPWA.saveObject('route', routeId);
  }, ROUTE_ID);

  await page.locator('.map-site-header .btn-account-pill').click();
  await page.locator('#ra-signin-dialog').getByRole('button', { name: 'Continue with Google' }).click();
  await expect(page.locator('#ra-signin-dialog')).toBeHidden();

  await expect.poll(() => state.syncCalls.length).toBeGreaterThan(0);
  expect(state.syncCalls[0]).toMatchObject({
    bookmarked_routes: [ROUTE_ID],
    bookmarked_places: [],
  });
  expect(state.me.routes[ROUTE_ID]?.bookmarked).toBe(true);

  await expect
    .poll(async () =>
      page.evaluate(async () => await (window as any).CatalogPWA.getSavedKeys()),
    )
    .toEqual([]);
});

test('bookmarks page prompts sign-in, displays routes/stops/posts with tabs, and supports removing', async ({
  page,
}) => {
  const state = createInitialMockState();
  state.me.routes[ROUTE_ID] = { liked: false, rode: false, bookmarked: true };
  state.me.places[PLACE_ID] = { liked: false, been_here: false, bookmarked: true };
  state.me.posts[POST_ID] = { liked: false, bookmarked: true };
  await installAuthMock(page, false);
  await mockEngagementApi(page, state);

  await page.goto('/bookmarks/');
  await expect(page.locator('.bookmarks-signed-out')).toBeVisible();

  await page.locator('.bookmarks-signed-out').getByRole('button', { name: 'Sign in' }).click();
  await page.locator('#ra-signin-dialog').getByRole('button', { name: 'Continue with Google' }).click();

  await expect(page.locator('.btn-account-bookmarks')).toHaveCount(0);
  await expect(page.locator('.bookmarks-tabs')).toBeVisible();
  await expect(page.locator('.bookmarks-tabs').getByRole('tab', { name: 'All (3)' })).toBeVisible();
  await expect(page.locator('.bookmarks-tabs').getByRole('tab', { name: 'Rides (1)' })).toBeVisible();
  await expect(page.locator('.bookmarks-tabs').getByRole('tab', { name: 'Stops (1)' })).toBeVisible();
  await expect(page.locator('.bookmarks-tabs').getByRole('tab', { name: 'Posts (1)' })).toBeVisible();

  await expect(page.locator('.bookmarks-section .route-card')).toHaveCount(1);
  await expect(page.locator('.bookmarks-section .place-card')).toHaveCount(1);
  await expect(page.locator('.bookmarks-section .post-card')).toHaveCount(1);

  // Switch to Posts tab and remove the post bookmark
  await page.locator('.bookmarks-tabs').getByRole('tab', { name: 'Posts (1)' }).click();
  await expect(page.locator('.bookmarks-section .post-card')).toHaveCount(1);
  await page.locator('.bookmarks-section .post-card .btn-card-bookmark').click();

  // Tabs update and profile count drops to 2
  await expect(page.locator('.bookmarks-tabs').getByRole('tab', { name: 'All (2)' })).toBeVisible();

  // Profile dialog shows clickable Bookmarks stat tile and link to /bookmarks/
  await page.locator('.btn-account-pill.is-signed-in').click();
  const profileDialog = page.locator('#ra-profile-dialog');
  await expect(profileDialog.locator('.ra-profile-stat-link[href="/bookmarks/"]')).toContainText(
    'Bookmarks',
  );
  await expect(profileDialog.locator('.ra-profile-stat-link[href="/bookmarks/"]')).toContainText(
    '2',
  );
  await expect(profileDialog.locator('.ra-profile-bookmarks-link')).toHaveAttribute(
    'href',
    '/bookmarks/',
  );
});
