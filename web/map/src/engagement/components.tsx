import { useEffect, useRef, useState } from 'preact/hooks';
import { isDevAuthAllowed } from './firebaseAuth';
import {
  closeDialogs,
  deleteAccount,
  getBookmarkCount,
  getEngagementSnapshot,
  getPublicCounts,
  getUserFlags,
  openProfileDialog,
  openReportDialog,
  openSignInDialog,
  signIn,
  signOut,
  submitReport,
  toggleBookmark,
  toggleCheckin,
  toggleLike,
  updateProfile,
  useEngagement,
} from './store';
import type { EntityKind, ReportCategory, ReportTargetKind } from './types';

function useDialogLightDismiss(ref: { current: HTMLDialogElement | null }, onClose: () => void) {
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if ('closedBy' in HTMLDialogElement.prototype) return;

    const outside = (e: PointerEvent) => {
      const r = dialog.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    let pressedOutside = false;
    const onDown = (e: PointerEvent) => {
      pressedOutside = outside(e);
    };
    const onUp = (e: PointerEvent) => {
      if (pressedOutside && outside(e)) {
        dialog.close();
        onClose();
      }
      pressedOutside = false;
    };
    dialog.addEventListener('pointerdown', onDown);
    dialog.addEventListener('pointerup', onUp);
    return () => {
      dialog.removeEventListener('pointerdown', onDown);
      dialog.removeEventListener('pointerup', onUp);
    };
  }, [ref, onClose]);
}

function AppleMark() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M16.365 1.43c0 1.14-.493 2.27-1.177 3.08-.744.9-1.99 1.57-2.987 1.57-.12 0-.23-.02-.3-.03-.01-.06-.04-.22-.04-.39 0-1.15.572-2.27 1.206-2.98.804-.94 2.142-1.64 3.248-1.68.03.13.05.28.05.43zm4.565 15.71c-.03.07-.463 1.58-1.518 3.12-.945 1.34-1.94 2.71-3.43 2.71-1.517 0-1.9-.88-3.63-.88-1.698 0-2.302.91-3.67.91-1.377 0-2.332-1.26-3.428-2.8-1.287-1.82-2.323-4.63-2.323-7.28 0-4.28 2.797-6.55 5.552-6.55 1.448 0 2.675.95 3.6.95.865 0 2.222-1.01 3.902-1.01.613 0 2.886.06 4.374 2.19-.13.09-2.383 1.37-2.383 4.19 0 3.26 2.854 4.42 2.955 4.45z" />
    </svg>
  );
}

function GoogleMark() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true">
      <path
        fill="#4285F4"
        d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92c-.26 1.37-1.04 2.53-2.21 3.31v2.77h3.57c2.08-1.92 3.28-4.74 3.28-8.09z"
      />
      <path
        fill="#34A853"
        d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84C3.99 20.53 7.7 23 12 23z"
      />
      <path
        fill="#FBBC05"
        d="M5.84 14.09c-.22-.66-.35-1.36-.35-2.09s.13-1.43.35-2.09V7.07H2.18C1.43 8.55 1 10.22 1 12s.43 3.45 1.18 4.93l2.85-2.22.81-.62z"
      />
      <path
        fill="#EA4335"
        d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.07l3.66 2.84c.87-2.6 3.3-4.53 6.16-4.53z"
      />
    </svg>
  );
}

function HeartIcon({ filled }: { filled: boolean }) {
  return (
    <svg
      class="icon-heart"
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill={filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" />
    </svg>
  );
}

function RouteCheckIcon({ checked }: { checked: boolean }) {
  return (
    <svg
      class="icon-checkin"
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width={checked ? '2.5' : '2'}
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <circle cx="12" cy="12" r="9" />
      <path d="m8.5 12 2.5 2.5 4.5-4.5" />
    </svg>
  );
}

function PinIcon() {
  return (
    <svg
      class="icon-checkin"
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z" />
      <circle cx="12" cy="10" r="3" />
    </svg>
  );
}

function CheckIcon() {
  return (
    <svg
      class="icon-checkin"
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2.5"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M20 6 9 17l-5-5" />
    </svg>
  );
}

function BookmarkIcon({ filled }: { filled: boolean }) {
  return (
    <svg
      class="icon-bookmark"
      width="17"
      height="17"
      viewBox="0 0 24 24"
      fill={filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z" />
    </svg>
  );
}

function FlagIcon() {
  return (
    <svg
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z" />
      <line x1="4" x2="4" y1="22" y2="15" />
    </svg>
  );
}

function reportCategoriesFor(kind: ReportTargetKind): { value: ReportCategory; label: string }[] {
  if (kind === 'route') {
    return [
      { value: 'road_closure', label: 'Road closed or construction' },
      { value: 'map_gpx', label: 'Map line or GPX issue' },
      { value: 'outdated_info', label: 'Outdated info or surface' },
      { value: 'other', label: 'Other' },
    ];
  }
  if (kind === 'place') {
    return [
      { value: 'place_closed', label: 'Closed or wrong hours' },
      { value: 'wrong_location', label: 'Wrong pin or address' },
      { value: 'outdated_info', label: 'Outdated info' },
      { value: 'other', label: 'Other' },
    ];
  }
  return [
    { value: 'site_bug', label: 'Bug on site or map' },
    { value: 'outdated_info', label: 'Outdated road info' },
    { value: 'suggestion', label: 'Suggest a route or stop' },
    { value: 'other', label: 'Other' },
  ];
}

function ProviderButtons({ autoFocusFirst = false }: { autoFocusFirst?: boolean }) {
  const snap = useEngagement();
  const providers = snap.authConfig?.providers ?? ['apple', 'google'];
  const showApple = providers.includes('apple');
  const showGoogle = providers.includes('google');
  const showDev = isDevAuthAllowed(snap.authConfig);

  return (
    <div class="ra-provider-stack">
      {showApple && (
        <button
          type="button"
          class="ra-provider-btn is-apple"
          disabled={snap.authBusy}
          onClick={() => void signIn('apple')}
          autoFocus={autoFocusFirst}
        >
          <AppleMark />
          <span>Continue with Apple</span>
        </button>
      )}
      {showGoogle && (
        <button
          type="button"
          class="ra-provider-btn is-google"
          disabled={snap.authBusy}
          onClick={() => void signIn('google')}
          autoFocus={autoFocusFirst && !showApple}
        >
          <GoogleMark />
          <span>Continue with Google</span>
        </button>
      )}
      {showDev && (
        <button
          type="button"
          class="ra-provider-btn is-google"
          disabled={snap.authBusy}
          onClick={() => void signIn('dev')}
          autoFocus={autoFocusFirst && !showApple && !showGoogle}
        >
          <span>Continue as Local Dev Rider</span>
        </button>
      )}
    </div>
  );
}

function SignInDialog() {
  const snap = useEngagement();
  const dialogRef = useRef<HTMLDialogElement>(null);

  useDialogLightDismiss(dialogRef, closeDialogs);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);

  return (
    <dialog
      ref={dialogRef}
      id="ra-signin-dialog"
      class="ra-dialog"
      aria-labelledby="ra-signin-title"
      {...({ closedby: 'any' } as Record<string, string>)}
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = '';
        if (getEngagementSnapshot().activeDialog === 'signin') closeDialogs();
      }}
    >
      <div class="ra-dialog-head">
        <h1 id="ra-signin-title" class="ra-dialog-title">
          Sign in to Ride Atlas
        </h1>
        <button
          type="button"
          class="ra-dialog-close"
          aria-label="Close"
          onClick={closeDialogs}
        >
          &times;
        </button>
      </div>
      <p class="ra-dialog-lead">
        {snap.pendingCount > 0
          ? snap.pendingActionType === 'bookmark'
            ? 'Sign in with one tap to bookmark this item and view it on My Bookmarks.'
            : 'Sign in with one tap to save your reaction and update the rider count.'
          : 'Bookmark rides and stops to your account, like routes, sync your ridden checklist across devices, and send road reports without a GitHub account.'}
      </p>
      <p class="ra-dialog-note">No passwords. Your email is never shown publicly.</p>
      <ProviderButtons autoFocusFirst />
      {snap.authError && (
        <p class="ra-dialog-error" role="alert">
          {snap.authError}
        </p>
      )}
    </dialog>
  );
}

function ProfileDialog() {
  const snap = useEngagement();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const cancelDeleteRef = useRef<HTMLButtonElement>(null);

  const [displayName, setDisplayName] = useState(
    snap.me?.profile.display_name ?? snap.user?.displayName ?? 'Rider',
  );
  const [bike, setBike] = useState(snap.me?.profile.bike ?? '');
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);

  useDialogLightDismiss(dialogRef, closeDialogs);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);

  useEffect(() => {
    setDisplayName(snap.me?.profile.display_name ?? snap.user?.displayName ?? 'Rider');
    setBike(snap.me?.profile.bike ?? '');
  }, [snap.me?.profile.display_name, snap.me?.profile.bike, snap.user?.displayName]);

  useEffect(() => {
    if (confirmDelete) {
      cancelDeleteRef.current?.focus();
    }
  }, [confirmDelete]);

  const riddenCount = snap.me
    ? Object.values(snap.me.routes).filter((r) => r.rode).length
    : snap.localCheckins.routes.length;
  const beenCount = snap.me
    ? Object.values(snap.me.places).filter((p) => p.been_here).length
    : snap.localCheckins.places.length;
  const likesCount = snap.me
    ? Object.values(snap.me.routes).filter((r) => r.liked).length +
      Object.values(snap.me.places).filter((p) => p.liked).length +
      Object.values(snap.me.posts).filter((p) => p.liked).length
    : 0;
  const bookmarksCount = getBookmarkCount(snap);

  const handleSave = async (e: Event) => {
    e.preventDefault();
    setSaving(true);
    setStatus(null);
    try {
      await updateProfile(displayName, bike);
      setStatus('Profile saved.');
    } catch {
      setStatus('Could not save profile right now.');
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    try {
      await deleteAccount();
    } catch {
      // authError rendered inline
    }
  };

  return (
    <dialog
      ref={dialogRef}
      id="ra-profile-dialog"
      class="ra-dialog"
      aria-labelledby="ra-profile-title"
      {...({ closedby: 'any' } as Record<string, string>)}
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = '';
        if (getEngagementSnapshot().activeDialog === 'profile') closeDialogs();
      }}
    >
      <div class="ra-dialog-head">
        <h1 id="ra-profile-title" class="ra-dialog-title">
          Rider Profile
        </h1>
        <button type="button" class="ra-dialog-close" aria-label="Close" onClick={closeDialogs}>
          &times;
        </button>
      </div>

      <dl class="ra-profile-stats">
        <div>
          <dt>Bookmarks</dt>
          <dd>{bookmarksCount}</dd>
        </div>
        <div>
          <dt>Rides</dt>
          <dd>{riddenCount}</dd>
        </div>
        <div>
          <dt>Stops</dt>
          <dd>{beenCount}</dd>
        </div>
        <div>
          <dt>Likes</dt>
          <dd>{likesCount}</dd>
        </div>
      </dl>
      <a href="/bookmarks/" class="ra-profile-bookmarks-link">
        View my bookmarks &rarr;
      </a>

      <form class="ra-dialog-form" onSubmit={handleSave}>
        <label class="ra-field">
          <span>Display name</span>
          <input
            type="text"
            maxLength={40}
            required
            value={displayName}
            onInput={(e) => setDisplayName((e.currentTarget as HTMLInputElement).value)}
            placeholder="Rider"
          />
        </label>
        <label class="ra-field">
          <span>Bike (optional)</span>
          <input
            type="text"
            maxLength={60}
            value={bike}
            onInput={(e) => setBike((e.currentTarget as HTMLInputElement).value)}
            placeholder="e.g. Triumph Tiger 900"
          />
        </label>
        <div class="ra-form-actions">
          <button type="submit" class="ra-btn ra-btn-primary" disabled={saving || snap.authBusy}>
            {saving ? 'Saving…' : 'Save profile'}
          </button>
          <button type="button" class="ra-btn ra-btn-secondary" disabled={snap.authBusy} onClick={() => void signOut()}>
            Sign out
          </button>
        </div>
        {status && (
          <p class="ra-dialog-status" role="status">
            {status}
          </p>
        )}
      </form>

      <div class="ra-danger-zone">
        {!confirmDelete ? (
          <button
            type="button"
            class="ra-link-danger"
            disabled={snap.authBusy}
            onClick={() => setConfirmDelete(true)}
          >
            Delete account &amp; saved data
          </button>
        ) : (
          <div class="ra-confirm-row">
            <button
              type="button"
              class="ra-btn ra-btn-danger"
              disabled={snap.authBusy}
              onClick={() => void handleDelete()}
            >
              Confirm delete
            </button>
            <button
              ref={cancelDeleteRef}
              type="button"
              class="ra-btn ra-btn-secondary"
              disabled={snap.authBusy}
              onClick={() => setConfirmDelete(false)}
            >
              Cancel
            </button>
          </div>
        )}
        {confirmDelete && (
          <p class="ra-dialog-note" style="margin-top: 8px; margin-bottom: 0;">
            This permanently deletes your profile, likes, and check-ins from Ride Atlas.
          </p>
        )}
      </div>

      {snap.authError && (
        <p class="ra-dialog-error" role="alert">
          {snap.authError}
        </p>
      )}
    </dialog>
  );
}

const GITHUB_NEW_ISSUE_URL =
  'https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues/new';

function ReportIssueDialog() {
  const snap = useEngagement();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const ctx = snap.reportContext;
  const kind: ReportTargetKind = ctx?.kind ?? 'general';
  const categories = reportCategoriesFor(kind);

  const [category, setCategory] = useState<ReportCategory>(categories[0].value);
  const [message, setMessage] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submittedIssue, setSubmittedIssue] = useState<number | null>(null);

  useDialogLightDismiss(dialogRef, closeDialogs);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);

  const handleSubmit = async (e: Event) => {
    e.preventDefault();
    const trimmed = message.trim();
    if (trimmed.length < 10) {
      setError('Please write at least 10 characters so we know what to fix.');
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const res = await submitReport({
        kind,
        id: kind === 'general' ? undefined : ctx?.id,
        category,
        message: trimmed,
        page_path: ctx?.pagePath ?? window.location.pathname,
      });
      setSubmittedIssue(res.issue_number);
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : 'Could not send your report right now. Please try again later.',
      );
    } finally {
      setSubmitting(false);
    }
  };

  const targetSummary = ctx?.title
    ? `${kind === 'route' ? 'Route' : kind === 'place' ? 'Stop' : kind === 'post' ? 'Post' : 'Page'}: ${ctx.title}`
    : 'Ride Atlas site';

  return (
    <dialog
      ref={dialogRef}
      id="ra-report-dialog"
      class="ra-dialog"
      aria-labelledby="ra-report-title"
      {...({ closedby: 'any' } as Record<string, string>)}
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = '';
        if (getEngagementSnapshot().activeDialog === 'report') closeDialogs();
      }}
    >
      <div class="ra-dialog-head">
        <h1 id="ra-report-title" class="ra-dialog-title">
          Report an Issue
        </h1>
        <button type="button" class="ra-dialog-close" aria-label="Close" onClick={closeDialogs}>
          &times;
        </button>
      </div>

      {submittedIssue !== null ? (
        <div class="ra-report-success" role="status">
          <p class="ra-dialog-lead">
            <strong>Thanks!</strong> Report submitted (#{submittedIssue}). We&rsquo;ll review it soon.
          </p>
          <button type="button" class="ra-btn ra-btn-primary" onClick={closeDialogs}>
            Close
          </button>
        </div>
      ) : (
        <form class="ra-dialog-form" onSubmit={handleSubmit}>
          <p class="ra-report-target">{targetSummary}</p>
          <label class="ra-field">
            <span>What&rsquo;s wrong?</span>
            <select
              value={category}
              onChange={(e) =>
                setCategory((e.currentTarget as HTMLSelectElement).value as ReportCategory)
              }
            >
              {categories.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>
          <label class="ra-field">
            <span>Details ({message.length}/1500)</span>
            <textarea
              rows={4}
              maxLength={1500}
              required
              value={message}
              onInput={(e) => setMessage((e.currentTarget as HTMLTextAreaElement).value)}
              placeholder="Tell us what happened — e.g. bridge closed near mile 4, wrong store hours, or map button glitch."
            />
          </label>
          <p class="ra-dialog-note">
            Reports are posted to our public issue tracker without your email. Please don&rsquo;t
            include personal phone numbers or home addresses.
          </p>

          {!snap.user ? (
            <div class="ra-inline-signin">
              <p class="ra-inline-signin-label">
                Sign in (1 tap) to send your report — helps keep spam out:
              </p>
              <ProviderButtons />
              {snap.authError && (
                <p class="ra-dialog-error" role="alert">
                  {snap.authError}
                </p>
              )}
            </div>
          ) : (
            <div class="ra-form-actions">
              <button type="submit" class="ra-btn ra-btn-primary" disabled={submitting}>
                {submitting ? 'Sending…' : 'Send report'}
              </button>
              <button type="button" class="ra-btn ra-btn-secondary" onClick={closeDialogs}>
                Cancel
              </button>
            </div>
          )}

          {error && (
            <p class="ra-dialog-error" role="alert">
              {error}
            </p>
          )}
        </form>
      )}

      <div class="ra-report-footer">
        <a href={GITHUB_NEW_ISSUE_URL} target="_blank" rel="noopener noreferrer">
          Prefer GitHub? Open an issue on GitHub &#8599;
        </a>
      </div>
    </dialog>
  );
}

function ToastNotice() {
  const snap = useEngagement();
  if (!snap.toastMessage) return null;
  return (
    <div class="ra-toast" role="status" aria-live="polite">
      {snap.toastMessage}
    </div>
  );
}

export function AccountHeaderControl() {
  const snap = useEngagement();
  const displayName = snap.me?.profile.display_name ?? snap.user?.displayName ?? 'Rider';
  const bookmarksCount = getBookmarkCount(snap);
  const isBookmarksPage =
    typeof window !== 'undefined' && window.location.pathname.startsWith('/bookmarks');

  return (
    <>
      {snap.user ? (
        <>
          <a
            href="/bookmarks/"
            class={isBookmarksPage ? 'btn-account-bookmarks is-active' : 'btn-account-bookmarks'}
            aria-label={bookmarksCount > 0 ? `My Bookmarks (${bookmarksCount})` : 'My Bookmarks'}
            aria-current={isBookmarksPage ? 'page' : undefined}
            title="My Bookmarks"
          >
            <BookmarkIcon filled={isBookmarksPage || bookmarksCount > 0} />
            {bookmarksCount > 0 && <span class="account-bookmark-count">{bookmarksCount}</span>}
          </a>
          <button
            type="button"
            class="btn-account-pill is-signed-in"
            onClick={openProfileDialog}
            aria-label={`Rider profile: ${displayName}`}
          >
            <span class="account-dot" aria-hidden="true" />
            <span class="account-label">{displayName}</span>
          </button>
        </>
      ) : snap.authEnabled ? (
        <button
          type="button"
          class="btn-account-pill"
          onClick={() => openSignInDialog()}
        >
          Sign in
        </button>
      ) : null}
      {snap.activeDialog === 'signin' && <SignInDialog />}
      {snap.activeDialog === 'profile' && <ProfileDialog />}
      {snap.activeDialog === 'report' && <ReportIssueDialog />}
      <ToastNotice />
    </>
  );
}

export function EngagementActionBar(props: {
  kind: EntityKind;
  id: string;
  title?: string;
  variant?: 'default' | 'compact';
}) {
  const { kind, id, title, variant = 'default' } = props;
  const snap = useEngagement();
  const counts = getPublicCounts(snap, kind, id);
  const flags = getUserFlags(snap, kind, id);
  const isCompact = variant === 'compact';

  const checkinLabel =
    kind === 'route'
      ? flags.checkedIn
        ? 'Ridden'
        : 'I rode this'
      : flags.checkedIn
        ? 'Been here'
        : 'Been here';

  const checkinCountLabel =
    counts.checkins > 0
      ? kind === 'route'
        ? `${counts.checkins} rode`
        : `${counts.checkins}`
      : null;

  return (
    <div
      class={isCompact ? 'engagement-bar is-compact' : 'engagement-bar'}
      role="group"
      aria-label={kind === 'route' ? 'Route reactions' : kind === 'place' ? 'Stop reactions' : 'Post reactions'}
    >
      <button
        type="button"
        class={flags.liked ? 'engagement-btn is-liked' : 'engagement-btn'}
        aria-pressed={flags.liked ? 'true' : 'false'}
        onClick={() => void toggleLike(kind, id)}
      >
        <HeartIcon filled={flags.liked} />
        <span>{flags.liked ? 'Liked' : 'Like'}</span>
        {counts.likes > 0 && <span class="engagement-count">{counts.likes}</span>}
      </button>

      {kind !== 'post' && (
        <button
          type="button"
          class={flags.checkedIn ? 'engagement-btn is-checked' : 'engagement-btn'}
          aria-pressed={flags.checkedIn ? 'true' : 'false'}
          onClick={() => void toggleCheckin(kind, id)}
        >
          {kind === 'route' ? (
            <RouteCheckIcon checked={flags.checkedIn} />
          ) : flags.checkedIn ? (
            <CheckIcon />
          ) : (
            <PinIcon />
          )}
          <span>{checkinLabel}</span>
          {checkinCountLabel && <span class="engagement-count">{checkinCountLabel}</span>}
        </button>
      )}

      <button
        type="button"
        class={flags.bookmarked ? 'engagement-btn is-bookmarked' : 'engagement-btn'}
        aria-pressed={flags.bookmarked ? 'true' : 'false'}
        onClick={() => void toggleBookmark(kind, id)}
      >
        <BookmarkIcon filled={flags.bookmarked} />
        <span>{flags.bookmarked ? 'Bookmarked' : 'Bookmark'}</span>
      </button>

      {!isCompact && snap.reportsEnabled && (
        <button
          type="button"
          class="engagement-btn is-report"
          onClick={() =>
            openReportDialog({
              kind,
              id,
              title,
              pagePath: window.location.pathname + window.location.search,
            })
          }
        >
          <FlagIcon />
          <span>Report issue</span>
        </button>
      )}
    </div>
  );
}

export function QuickLikeButton(props: { kind: EntityKind; id: string; title?: string }) {
  const { kind, id, title } = props;
  const snap = useEngagement();
  const counts = getPublicCounts(snap, kind, id);
  const flags = getUserFlags(snap, kind, id);
  const label = title
    ? flags.liked
      ? `Unlike ${title}`
      : `Like ${title}`
    : flags.liked
      ? `Unlike ${kind}`
      : `Like ${kind}`;

  return (
    <button
      type="button"
      class={flags.liked ? 'btn-card-like is-liked' : 'btn-card-like'}
      aria-pressed={flags.liked ? 'true' : 'false'}
      aria-label={label}
      title={flags.liked ? 'Liked' : 'Like'}
      onClick={(ev) => {
        ev.stopPropagation();
        ev.preventDefault();
        void toggleLike(kind, id);
      }}
      onKeyDown={(ev) => {
        ev.stopPropagation();
      }}
    >
      <HeartIcon filled={flags.liked} />
      {counts.likes > 0 && <span class="card-like-count">{counts.likes}</span>}
    </button>
  );
}

export function QuickBookmarkButton(props: { kind: EntityKind; id: string; title?: string }) {
  const { kind, id, title } = props;
  const snap = useEngagement();
  const flags = getUserFlags(snap, kind, id);
  const label = title ? `Bookmark ${title}` : `Bookmark ${kind}`;

  return (
    <button
      type="button"
      class={flags.bookmarked ? 'btn-card-bookmark is-bookmarked' : 'btn-card-bookmark'}
      aria-pressed={flags.bookmarked ? 'true' : 'false'}
      aria-label={label}
      title={flags.bookmarked ? 'Bookmarked' : 'Bookmark'}
      onClick={(ev) => {
        ev.stopPropagation();
        ev.preventDefault();
        void toggleBookmark(kind, id);
      }}
      onKeyDown={(ev) => {
        ev.stopPropagation();
      }}
    >
      <BookmarkIcon filled={flags.bookmarked} />
    </button>
  );
}

export function QuickCheckinButton(props: {
  kind: 'route' | 'place';
  id: string;
  title?: string;
}) {
  const { kind, id, title } = props;
  const snap = useEngagement();
  const counts = getPublicCounts(snap, kind, id);
  const flags = getUserFlags(snap, kind, id);
  const tooltip =
    kind === 'route'
      ? flags.checkedIn
        ? 'Ridden'
        : 'I rode this'
      : flags.checkedIn
        ? 'Been here'
        : 'Mark as been here';
  const label = title
    ? kind === 'route'
      ? flags.checkedIn
        ? `Unmark ${title} as ridden`
        : `Mark ${title} as ridden`
      : flags.checkedIn
        ? `Unmark ${title} as been here`
        : `Mark ${title} as been here`
    : tooltip;

  return (
    <button
      type="button"
      class={flags.checkedIn ? 'btn-card-checkin is-checked' : 'btn-card-checkin'}
      aria-pressed={flags.checkedIn ? 'true' : 'false'}
      aria-label={label}
      title={tooltip}
      onClick={(ev) => {
        ev.stopPropagation();
        ev.preventDefault();
        void toggleCheckin(kind, id);
      }}
      onKeyDown={(ev) => {
        ev.stopPropagation();
      }}
    >
      {kind === 'route' ? (
        <RouteCheckIcon checked={flags.checkedIn} />
      ) : flags.checkedIn ? (
        <CheckIcon />
      ) : (
        <PinIcon />
      )}
      {counts.checkins > 0 && <span class="card-like-count">{counts.checkins}</span>}
    </button>
  );
}

export function EngagementCardBadge(props: { kind: EntityKind; id: string; hideLikes?: boolean }) {
  const { kind, id, hideLikes = false } = props;
  const snap = useEngagement();
  const counts = getPublicCounts(snap, kind, id);
  const flags = getUserFlags(snap, kind, id);

  const parts: string[] = [];
  if (!hideLikes && counts.likes > 0) parts.push(`♥ ${counts.likes}`);
  if (kind === 'route' && counts.checkins > 0) parts.push(`${counts.checkins} rode`);
  if (kind === 'place' && counts.checkins > 0) parts.push(`${counts.checkins} been here`);

  if (parts.length === 0 && !flags.checkedIn) {
    return null;
  }

  return (
    <div class="engagement-card-badge">
      {parts.length > 0 && <span class="engagement-card-counts">{parts.join(' · ')}</span>}
      {flags.checkedIn && (
        <span class="engagement-card-done">
          {kind === 'route' ? '✓ Ridden' : '✓ Been here'}
        </span>
      )}
    </div>
  );
}
