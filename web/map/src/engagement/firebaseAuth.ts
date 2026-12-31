import type { AuthMockUser, BootstrapAuthConfig } from './types';

export interface AuthUserSession {
  uid: string;
  displayName: string | null;
}

export type AuthProviderKind = 'apple' | 'google' | 'dev';

const DEV_SESSION_KEY = 'ride_atlas_dev_session_v1';
const DEV_DEFAULT_USER = {
  uid: 'local-dev-rider',
  displayName: 'Local Dev Rider',
  idToken: 'dev:local-dev-rider:Local Dev Rider',
};

type FirebaseAppModule = typeof import('firebase/app');
type FirebaseAuthModule = typeof import('firebase/auth');

let cachedApp: import('firebase/app').FirebaseApp | null = null;
let cachedAuth: import('firebase/auth').Auth | null = null;
let cachedAuthMod: FirebaseAuthModule | null = null;
let initPromise: Promise<{ auth: import('firebase/auth').Auth; mod: FirebaseAuthModule }> | null =
  null;
const devListeners = new Set<(user: AuthUserSession | null) => void>();

function getMock() {
  if (typeof window === 'undefined') return null;
  return window.__RIDE_ATLAS_AUTH_MOCK__ ?? null;
}

export function isAuthMockActive(): boolean {
  return getMock() !== null;
}

export function isDevAuthAllowed(config: BootstrapAuthConfig | null): boolean {
  if (!config || !config.enabled || !config.providers.includes('dev')) {
    return false;
  }
  if (typeof window === 'undefined') {
    return false;
  }
  const host = window.location.hostname;
  return host === 'localhost' || host === '127.0.0.1';
}

function readDevSession(): { uid: string; displayName: string; idToken: string } | null {
  try {
    const raw = window.sessionStorage.getItem(DEV_SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { uid?: unknown; displayName?: unknown; idToken?: unknown };
    if (typeof parsed.uid === 'string' && typeof parsed.idToken === 'string') {
      return {
        uid: parsed.uid,
        displayName:
          typeof parsed.displayName === 'string' ? parsed.displayName : DEV_DEFAULT_USER.displayName,
        idToken: parsed.idToken,
      };
    }
    return null;
  } catch {
    return null;
  }
}

function writeDevSession(session: { uid: string; displayName: string; idToken: string } | null) {
  try {
    if (session) {
      window.sessionStorage.setItem(DEV_SESSION_KEY, JSON.stringify(session));
    } else {
      window.sessionStorage.removeItem(DEV_SESSION_KEY);
    }
  } catch {
    // ignore storage errors
  }
  const emitted = session ? { uid: session.uid, displayName: session.displayName } : null;
  for (const cb of devListeners) {
    cb(emitted);
  }
}

export function hasStoredDevSession(config: BootstrapAuthConfig | null): boolean {
  return isDevAuthAllowed(config) && readDevSession() !== null;
}

async function ensureFirebase(config: BootstrapAuthConfig) {
  if (cachedAuth && cachedAuthMod) {
    return { auth: cachedAuth, mod: cachedAuthMod };
  }
  if (!initPromise) {
    initPromise = (async () => {
      const [appMod, authMod]: [FirebaseAppModule, FirebaseAuthModule] = await Promise.all([
        import('firebase/app'),
        import('firebase/auth'),
      ]);
      const existing = appMod.getApps();
      const { project_id: projectId, api_key: apiKey, auth_domain: authDomain } = config;
      cachedApp =
        existing.length > 0
          ? existing[0]
          : appMod.initializeApp({
              projectId,
              apiKey,
              authDomain,
            });
      cachedAuth = authMod.getAuth(cachedApp);
      cachedAuthMod = authMod;
      return { auth: cachedAuth, mod: authMod };
    })();
  }
  return initPromise;
}

export async function subscribeAuthState(
  config: BootstrapAuthConfig | null,
  cb: (user: AuthUserSession | null) => void,
): Promise<() => void> {
  const mock = getMock();
  if (mock) {
    return mock.onAuthStateChanged((u: AuthMockUser | null) => {
      cb(u ? { uid: u.uid, displayName: u.displayName ?? null } : null);
    });
  }
  if (isDevAuthAllowed(config)) {
    devListeners.add(cb);
    const current = readDevSession();
    cb(current ? { uid: current.uid, displayName: current.displayName } : null);
    return () => {
      devListeners.delete(cb);
    };
  }
  if (!config || !config.enabled) {
    return () => {};
  }
  const { auth, mod } = await ensureFirebase(config);
  return mod.onAuthStateChanged(auth, (user) => {
    cb(user ? { uid: user.uid, displayName: user.displayName ?? null } : null);
  });
}

export async function signInWithProvider(
  config: BootstrapAuthConfig | null,
  provider: AuthProviderKind,
): Promise<AuthUserSession> {
  const mock = getMock();
  if (mock && provider !== 'dev') {
    const user = await mock.signIn(provider);
    return { uid: user.uid, displayName: user.displayName ?? null };
  }
  if (provider === 'dev') {
    if (!isDevAuthAllowed(config)) {
      throw new Error('Local dev sign-in is only available on localhost with memory backend.');
    }
    writeDevSession(DEV_DEFAULT_USER);
    return { uid: DEV_DEFAULT_USER.uid, displayName: DEV_DEFAULT_USER.displayName };
  }
  if (!config || !config.enabled) {
    throw new Error('Sign-in is not configured right now.');
  }
  const { auth, mod } = await ensureFirebase(config);
  const authProvider =
    provider === 'apple'
      ? (() => {
          const p = new mod.OAuthProvider('apple.com');
          p.addScope('email');
          p.addScope('name');
          return p;
        })()
      : (() => {
          const p = new mod.GoogleAuthProvider();
          p.setCustomParameters({ prompt: 'select_account' });
          return p;
        })();

  const result = await mod.signInWithPopup(auth, authProvider);
  return {
    uid: result.user.uid,
    displayName: result.user.displayName ?? null,
  };
}

export async function getCurrentIdToken(
  config: BootstrapAuthConfig | null,
  forceRefresh = false,
): Promise<string | null> {
  const mock = getMock();
  if (mock) {
    return mock.getCurrentUser()?.idToken ?? null;
  }
  if (isDevAuthAllowed(config)) {
    return readDevSession()?.idToken ?? null;
  }
  if (!config || !config.enabled || !cachedAuth) {
    return null;
  }
  const user = cachedAuth.currentUser;
  if (!user) return null;
  return user.getIdToken(forceRefresh);
}

export async function signOutFirebase(config: BootstrapAuthConfig | null): Promise<void> {
  const mock = getMock();
  if (mock) {
    await mock.signOut();
    return;
  }
  if (isDevAuthAllowed(config)) {
    writeDevSession(null);
    return;
  }
  if (!config || !config.enabled) return;
  const { auth, mod } = await ensureFirebase(config);
  await mod.signOut(auth);
}

export async function deleteFirebaseUser(config: BootstrapAuthConfig | null): Promise<void> {
  const mock = getMock();
  if (mock) {
    await mock.deleteUser();
    return;
  }
  if (isDevAuthAllowed(config)) {
    writeDevSession(null);
    return;
  }
  if (!config || !config.enabled || !cachedAuth?.currentUser) return;
  const { mod } = await ensureFirebase(config);
  await mod.deleteUser(cachedAuth.currentUser);
}

export function formatAuthError(err: unknown): string {
  const code =
    typeof err === 'object' && err !== null && 'code' in err
      ? String((err as { code?: unknown }).code ?? '')
      : '';
  if (code === 'auth/popup-closed-by-user' || code === 'auth/cancelled-popup-request') {
    return '';
  }
  if (code === 'auth/popup-blocked') {
    return 'Your browser blocked the sign-in popup. Please allow popups for this site and try again.';
  }
  if (code === 'auth/requires-recent-login') {
    return 'For security, please sign out and sign back in before deleting your account.';
  }
  if (code === 'auth/unauthorized-domain') {
    return 'Sign-in is not authorized for this domain yet.';
  }
  return 'Could not complete sign-in right now. Please try again.';
}
