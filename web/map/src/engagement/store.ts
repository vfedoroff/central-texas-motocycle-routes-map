import { useEffect, useState } from 'preact/hooks';
import {
  deleteFirebaseUser,
  formatAuthError,
  getCurrentIdToken,
  hasStoredDevSession,
  isAuthMockActive,
  isDevAuthAllowed,
  signInWithProvider,
  signOutFirebase,
  subscribeAuthState,
  type AuthProviderKind,
  type AuthUserSession,
} from './firebaseAuth';
import type {
  ActiveDialog,
  BootstrapAuthConfig,
  BootstrapResponse,
  CreateReportRequest,
  CreateReportResponse,
  EngagementSummary,
  EntityKind,
  LocalCheckins,
  MeEngagement,
  ReportContext,
  UpdateEngagementResponse,
  UserProfile,
} from './types';

const LOCAL_CHECKINS_KEY = 'ride_atlas_local_checkins_v1';
const AUTH_HINT_KEY = 'ride_atlas_auth_hint';
const LOCAL_TIP_SESSION_KEY = 'ride_atlas_local_tip_seen';

const API_BASE = '/api/v1';

interface PendingAction {
  type: 'like';
  kind: EntityKind;
  id: string;
}

export interface EngagementState {
  initialized: boolean;
  engagementEnabled: boolean;
  reportsEnabled: boolean;
  authEnabled: boolean;
  authConfig: BootstrapAuthConfig | null;
  summary: EngagementSummary;
  localCheckins: LocalCheckins;
  user: AuthUserSession | null;
  me: MeEngagement | null;
  authBusy: boolean;
  authError: string | null;
  activeDialog: ActiveDialog;
  reportContext: ReportContext | null;
  pendingCount: number;
  toastMessage: string | null;
}

function emptySummary(): EngagementSummary {
  return {
    schema_version: 1,
    updated_at: '',
    routes: {},
    places: {},
    posts: {},
  };
}

function readLocalCheckins(): LocalCheckins {
  try {
    const raw = window.localStorage.getItem(LOCAL_CHECKINS_KEY);
    if (!raw) return { routes: [], places: [] };
    const parsed = JSON.parse(raw) as Partial<LocalCheckins>;
    return {
      routes: Array.isArray(parsed.routes)
        ? Array.from(new Set(parsed.routes.filter((x): x is string => typeof x === 'string')))
        : [],
      places: Array.isArray(parsed.places)
        ? Array.from(new Set(parsed.places.filter((x): x is string => typeof x === 'string')))
        : [],
    };
  } catch {
    return { routes: [], places: [] };
  }
}

function writeLocalCheckins(next: LocalCheckins): void {
  try {
    window.localStorage.setItem(LOCAL_CHECKINS_KEY, JSON.stringify(next));
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

let state: EngagementState = {
  initialized: false,
  engagementEnabled: false,
  reportsEnabled: false,
  authEnabled: false,
  authConfig: null,
  summary: emptySummary(),
  localCheckins: typeof window !== 'undefined' ? readLocalCheckins() : { routes: [], places: [] },
  user: null,
  me: null,
  authBusy: false,
  authError: null,
  activeDialog: null,
  reportContext: null,
  pendingCount: 0,
  toastMessage: null,
};

let initOncePromise: Promise<void> | null = null;
let syncInFlight: Promise<void> | null = null;
let authUnsubscribe: (() => void) | null = null;
let pendingAction: PendingAction | null = null;
let toastTimer: number | null = null;
const listeners = new Set<(s: EngagementState) => void>();

function emit(patch: Partial<EngagementState>): void {
  state = { ...state, ...patch };
  for (const listener of listeners) {
    listener(state);
  }
}

function showToast(message: string): void {
  if (toastTimer !== null) {
    window.clearTimeout(toastTimer);
  }
  emit({ toastMessage: message });
  toastTimer = window.setTimeout(() => {
    toastTimer = null;
    emit({ toastMessage: null });
  }, 4500);
}

async function fetchJson<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, init);
  if (!resp.ok) {
    let message = `Request failed (${resp.status})`;
    try {
      const errBody = (await resp.json()) as { message?: string };
      if (errBody?.message) message = errBody.message;
    } catch {
      // ignore non-JSON errors
    }
    const err = new Error(message) as Error & { status?: number };
    err.status = resp.status;
    throw err;
  }
  return (await resp.json()) as T;
}

async function authedFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
  const token = await getCurrentIdToken(state.authConfig);
  if (!token) {
    throw new Error('Sign in required.');
  }
  const headers = new Headers(init.headers ?? {});
  headers.set('Authorization', `Bearer ${token}`);
  if (init.body && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  return fetchJson<T>(`${API_BASE}${path}`, { ...init, headers });
}

async function refreshSummary(): Promise<void> {
  try {
    const summary = await fetchJson<EngagementSummary>(`${API_BASE}/engagement`);
    emit({ summary });
  } catch {
    // Graceful degradation when engagement API is unavailable
  }
}

function loadUserStateAndSync(): Promise<void> {
  if (syncInFlight) return syncInFlight;
  syncInFlight = (async () => {
    try {
      const local = readLocalCheckins();
      let me: MeEngagement;
      if (local.routes.length > 0 || local.places.length > 0) {
        me = await authedFetch<MeEngagement>('/me/sync-local', {
          method: 'POST',
          body: JSON.stringify({
            rode_routes: local.routes,
            been_places: local.places,
          }),
        });
        // Refresh public counts after syncing local check-ins
        void refreshSummary();
      } else {
        me = await authedFetch<MeEngagement>('/me/engagement');
      }

      // Seed profile display name from Apple/Google once if still default "Rider"
      const providerName = state.user?.displayName?.trim();
      if (
        providerName &&
        providerName !== 'Rider' &&
        me.profile.display_name === 'Rider'
      ) {
        try {
          const updatedProfile = await authedFetch<UserProfile>('/me/profile', {
            method: 'PUT',
            body: JSON.stringify({
              display_name: providerName.slice(0, 40),
              bike: me.profile.bike ?? null,
            }),
          });
          me = { ...me, profile: updatedProfile };
        } catch {
          // Non-fatal
        }
      }

      emit({ me });

      // Execute any pending like action initiated before sign-in
      if (pendingAction && pendingAction.type === 'like') {
        const act = pendingAction;
        pendingAction = null;
        emit({ pendingCount: 0 });
        await executeVote(act.kind, act.id, { liked: true });
      }
    } catch {
      // Keep UI functional even if sync fails temporarily
    } finally {
      syncInFlight = null;
    }
  })();
  return syncInFlight;
}

async function ensureAuthListener(): Promise<void> {
  if (authUnsubscribe || !state.authEnabled) return;
  try {
    authUnsubscribe = await subscribeAuthState(state.authConfig, (user) => {
      if (user) {
        try {
          window.localStorage.setItem(AUTH_HINT_KEY, '1');
        } catch {
          // ignore
        }
        emit({ user, authError: null });
        void loadUserStateAndSync();
      } else {
        try {
          window.localStorage.removeItem(AUTH_HINT_KEY);
        } catch {
          // ignore
        }
        emit({ user: null, me: null });
      }
    });
  } catch {
    // Ignore Firebase lazy-load failure offline
  }
}

export function initEngagement(): Promise<void> {
  if (initOncePromise) return initOncePromise;
  initOncePromise = (async () => {
    const localCheckins = readLocalCheckins();
    emit({ localCheckins });

    try {
      const bootstrap = await fetchJson<BootstrapResponse>(`${API_BASE}/bootstrap`);
      const engagementEnabled = Boolean(bootstrap.features?.engagement);
      const reportsEnabled = Boolean(bootstrap.features?.reports);
      const authConfig = bootstrap.auth ?? null;
      const devAllowed = isDevAuthAllowed(authConfig);
      const authEnabled = Boolean(
        (authConfig?.enabled && (!authConfig.providers.includes('dev') || devAllowed)) ||
          isAuthMockActive(),
      );

      emit({
        initialized: true,
        engagementEnabled,
        reportsEnabled,
        authEnabled,
        authConfig,
      });

      const tasks: Promise<unknown>[] = [];
      if (engagementEnabled) {
        tasks.push(refreshSummary());
      }
      const hasHint = (() => {
        try {
          return window.localStorage.getItem(AUTH_HINT_KEY) === '1';
        } catch {
          return false;
        }
      })();
      if (authEnabled && (hasHint || isAuthMockActive() || hasStoredDevSession(authConfig))) {
        tasks.push(ensureAuthListener());
      }
      await Promise.all(tasks);
    } catch {
      emit({ initialized: true });
    }
  })();
  return initOncePromise;
}

export function getEngagementSnapshot(): EngagementState {
  return state;
}

export function useEngagement(): EngagementState {
  const [snap, setSnap] = useState<EngagementState>(state);
  useEffect(() => {
    const listener = (next: EngagementState) => setSnap(next);
    listeners.add(listener);
    // Sync immediately in case initEngagement() resolved before useEffect ran
    setSnap(state);
    void initEngagement();
    return () => {
      listeners.delete(listener);
    };
  }, []);
  return snap;
}

export function openSignInDialog(pending?: PendingAction): void {
  if (pending) {
    pendingAction = pending;
    emit({ pendingCount: 1, authError: null, activeDialog: 'signin' });
  } else {
    emit({ authError: null, activeDialog: 'signin' });
  }
}

export function openProfileDialog(): void {
  emit({ authError: null, activeDialog: 'profile' });
}

export function openReportDialog(context: ReportContext): void {
  emit({ authError: null, reportContext: context, activeDialog: 'report' });
}

export function closeDialogs(): void {
  pendingAction = null;
  emit({ activeDialog: null, authError: null, pendingCount: 0 });
}

export async function signIn(provider: AuthProviderKind): Promise<boolean> {
  emit({ authBusy: true, authError: null });
  try {
    await ensureAuthListener();
    const user = await signInWithProvider(state.authConfig, provider);
    try {
      window.localStorage.setItem(AUTH_HINT_KEY, '1');
    } catch {
      // ignore
    }
    const wasInReport = state.activeDialog === 'report';
    emit({
      user,
      authBusy: false,
      authError: null,
      activeDialog: wasInReport ? 'report' : null,
    });
    await loadUserStateAndSync();
    return true;
  } catch (err) {
    const msg = formatAuthError(err);
    emit({ authBusy: false, authError: msg || null });
    return false;
  }
}

export async function signOut(): Promise<void> {
  emit({ authBusy: true, authError: null });
  try {
    await signOutFirebase(state.authConfig);
  } finally {
    try {
      window.localStorage.removeItem(AUTH_HINT_KEY);
    } catch {
      // ignore
    }
    emit({ user: null, me: null, authBusy: false, activeDialog: null });
  }
}

export async function updateProfile(displayName: string, bike: string): Promise<UserProfile> {
  const profile = await authedFetch<UserProfile>('/me/profile', {
    method: 'PUT',
    body: JSON.stringify({
      display_name: displayName,
      bike: bike.trim() ? bike.trim() : null,
    }),
  });
  if (state.me) {
    emit({ me: { ...state.me, profile } });
  }
  return profile;
}

export async function deleteAccount(): Promise<void> {
  emit({ authBusy: true, authError: null });
  try {
    const token = await getCurrentIdToken(state.authConfig);
    if (!token) throw new Error('Sign in required.');
    const resp = await fetch(`${API_BASE}/me`, {
      method: 'DELETE',
      headers: { Authorization: `Bearer ${token}` },
    });
    if (!resp.ok && resp.status !== 204) {
      throw new Error('Could not delete account data right now.');
    }
    await deleteFirebaseUser(state.authConfig);
    try {
      window.localStorage.removeItem(AUTH_HINT_KEY);
      window.localStorage.removeItem(LOCAL_CHECKINS_KEY);
    } catch {
      // ignore
    }
    emit({
      user: null,
      me: null,
      localCheckins: { routes: [], places: [] },
      authBusy: false,
      activeDialog: null,
    });
    void refreshSummary();
    showToast('Your account and saved reactions have been deleted.');
  } catch (err) {
    const msg = formatAuthError(err) || (err instanceof Error ? err.message : 'Delete failed.');
    emit({ authBusy: false, authError: msg });
    throw err;
  }
}

export function getPublicCounts(
  snap: EngagementState,
  kind: EntityKind,
  id: string,
): { likes: number; checkins: number } {
  if (kind === 'route') {
    const r = snap.summary.routes[id];
    return { likes: r?.likes ?? 0, checkins: r?.rode ?? 0 };
  }
  if (kind === 'place') {
    const p = snap.summary.places[id];
    return { likes: p?.likes ?? 0, checkins: p?.been_here ?? 0 };
  }
  const post = snap.summary.posts[id];
  return { likes: post?.likes ?? 0, checkins: 0 };
}

export function getUserFlags(
  snap: EngagementState,
  kind: EntityKind,
  id: string,
): { liked: boolean; checkedIn: boolean } {
  if (kind === 'route') {
    const server = snap.me?.routes[id];
    return {
      liked: Boolean(server?.liked),
      checkedIn: Boolean(server?.rode || snap.localCheckins.routes.includes(id)),
    };
  }
  if (kind === 'place') {
    const server = snap.me?.places[id];
    return {
      liked: Boolean(server?.liked),
      checkedIn: Boolean(server?.been_here || snap.localCheckins.places.includes(id)),
    };
  }
  return {
    liked: Boolean(snap.me?.posts[id]?.liked),
    checkedIn: false,
  };
}

function patchSummaryAndMe(res: UpdateEngagementResponse): void {
  const nextSummary: EngagementSummary = {
    ...state.summary,
    routes: { ...state.summary.routes },
    places: { ...state.summary.places },
    posts: { ...state.summary.posts },
  };
  const nextMe: MeEngagement | null = state.me
    ? {
        ...state.me,
        routes: { ...state.me.routes },
        places: { ...state.me.places },
        posts: { ...state.me.posts },
      }
    : null;

  if (res.kind === 'route') {
    const rodeCount = res.rode_count ?? 0;
    if (res.likes === 0 && rodeCount === 0) {
      delete nextSummary.routes[res.id];
    } else {
      nextSummary.routes[res.id] = { likes: res.likes, rode: rodeCount };
    }
    if (nextMe) {
      if (!res.liked && !res.rode) delete nextMe.routes[res.id];
      else nextMe.routes[res.id] = { liked: res.liked, rode: Boolean(res.rode) };
    }
  } else if (res.kind === 'place') {
    const beenCount = res.been_here_count ?? 0;
    if (res.likes === 0 && beenCount === 0) {
      delete nextSummary.places[res.id];
    } else {
      nextSummary.places[res.id] = { likes: res.likes, been_here: beenCount };
    }
    if (nextMe) {
      if (!res.liked && !res.been_here) delete nextMe.places[res.id];
      else nextMe.places[res.id] = { liked: res.liked, been_here: Boolean(res.been_here) };
    }
  } else {
    if (res.likes === 0) {
      delete nextSummary.posts[res.id];
    } else {
      nextSummary.posts[res.id] = { likes: res.likes };
    }
    if (nextMe) {
      if (!res.liked) delete nextMe.posts[res.id];
      else nextMe.posts[res.id] = { liked: true };
    }
  }

  emit({ summary: nextSummary, ...(nextMe ? { me: nextMe } : {}) });
}

async function executeVote(
  kind: EntityKind,
  id: string,
  body: { liked?: boolean; rode?: boolean; been_here?: boolean },
): Promise<void> {
  const prevSummary = state.summary;
  const prevMe = state.me;
  try {
    const res = await authedFetch<UpdateEngagementResponse>(
      `/engagement/${encodeURIComponent(kind)}/${encodeURIComponent(id)}`,
      {
        method: 'PUT',
        body: JSON.stringify(body),
      },
    );
    patchSummaryAndMe(res);
  } catch (err) {
    emit({ summary: prevSummary, me: prevMe });
    const msg = err instanceof Error ? err.message : 'Could not save your reaction.';
    showToast(msg);
  }
}

export async function toggleLike(kind: EntityKind, id: string): Promise<void> {
  await initEngagement();
  if (!state.user) {
    openSignInDialog({ type: 'like', kind, id });
    return;
  }
  const current = getUserFlags(state, kind, id);
  const nextLiked = !current.liked;

  // Optimistic update
  const prevCounts = getPublicCounts(state, kind, id);
  const optimisticLikes = Math.max(0, prevCounts.likes + (nextLiked ? 1 : -1));
  patchSummaryAndMe({
    kind,
    id,
    liked: nextLiked,
    ...(kind === 'route' ? { rode: current.checkedIn, rode_count: prevCounts.checkins } : {}),
    ...(kind === 'place'
      ? { been_here: current.checkedIn, been_here_count: prevCounts.checkins }
      : {}),
    likes: optimisticLikes,
  });

  await executeVote(kind, id, { liked: nextLiked });
}

export async function toggleCheckin(kind: 'route' | 'place', id: string): Promise<void> {
  const current = getUserFlags(state, kind, id);
  const nextChecked = !current.checkedIn;

  // Always update localStorage immediately so personal checklist works offline / signed out
  const local = readLocalCheckins();
  const listKey = kind === 'route' ? 'routes' : 'places';
  const filtered = local[listKey].filter((x) => x !== id);
  const nextLocal: LocalCheckins = {
    ...local,
    [listKey]: nextChecked ? [...filtered, id] : filtered,
  };
  writeLocalCheckins(nextLocal);
  emit({ localCheckins: nextLocal });

  if (!state.user) {
    if (nextChecked && state.authEnabled) {
      try {
        if (!window.sessionStorage.getItem(LOCAL_TIP_SESSION_KEY)) {
          window.sessionStorage.setItem(LOCAL_TIP_SESSION_KEY, '1');
          showToast('Saved in this browser. Sign in anytime to sync & add to the rider count.');
        }
      } catch {
        // ignore
      }
    }
    return;
  }

  const prevCounts = getPublicCounts(state, kind, id);
  const optimisticCheckins = Math.max(0, prevCounts.checkins + (nextChecked ? 1 : -1));
  patchSummaryAndMe({
    kind,
    id,
    liked: current.liked,
    ...(kind === 'route' ? { rode: nextChecked, rode_count: optimisticCheckins } : {}),
    ...(kind === 'place'
      ? { been_here: nextChecked, been_here_count: optimisticCheckins }
      : {}),
    likes: prevCounts.likes,
  });

  await executeVote(kind, id, kind === 'route' ? { rode: nextChecked } : { been_here: nextChecked });
}

export async function submitReport(req: CreateReportRequest): Promise<CreateReportResponse> {
  return authedFetch<CreateReportResponse>('/reports', {
    method: 'POST',
    body: JSON.stringify(req),
  });
}
