import { useLayoutEffect, useRef } from 'preact/hooks';
import type { ConsentStatus } from '../adapters';

interface PrivacyModalProps {
  open: boolean;
  consent: ConsentStatus;
  onClose: () => void;
  onSetConsent: (status: ConsentStatus) => void;
}

export function PrivacyModal({ open, consent, onClose, onSetConsent }: PrivacyModalProps) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const prevFocusRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useLayoutEffect(() => {
    if (!open) return;
    prevFocusRef.current = document.activeElement as HTMLElement | null;
    closeRef.current?.focus();

    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        onCloseRef.current();
        return;
      }
      if (ev.key === 'Tab' && dialogRef.current) {
        const focusables = Array.from(
          dialogRef.current.querySelectorAll<HTMLElement>(
            'button, a[href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
          ),
        ).filter((el) => !el.hasAttribute('disabled'));
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;
        if (ev.shiftKey) {
          if (!active || active === first || !dialogRef.current.contains(active)) {
            ev.preventDefault();
            last.focus();
          }
        } else if (active === last || !active || !dialogRef.current.contains(active)) {
          ev.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      prevFocusRef.current?.focus?.();
    };
  }, [open]);

  const statusLabel =
    consent === 'allowed'
      ? 'Analytics Allowed'
      : consent === 'declined'
        ? 'Analytics Declined'
        : 'Not configured (unset)';

  return (
    <>
      {open && (
        <div class="privacy-dialog-backdrop" onClick={onClose}>
          <div
            ref={dialogRef}
            class="privacy-dialog"
            role="dialog"
            aria-modal="true"
            aria-label="Privacy Settings"
            onClick={(ev) => ev.stopPropagation()}
          >
            <header class="privacy-dialog-header">
              <h3>Privacy &amp; Analytics Settings</h3>
              <button
                ref={closeRef}
                type="button"
                class="btn-close-privacy"
                aria-label="Close"
                onClick={onClose}
              >
                ✕
              </button>
            </header>
            <div class="privacy-dialog-body">
              <p>
                Ride Atlas respects your privacy. Analytics is strictly opt-in and measures
                high-level catalog usage (route views and filters) only. No personal identities,
                search queries, or GPS locations are ever tracked.
              </p>
              <div class="privacy-status-section">
                <strong>Current preference: </strong>
                <span class="privacy-status-value">{statusLabel}</span>
              </div>
              <div class="privacy-toggle-actions">
                <button
                  type="button"
                  class="btn-toggle-consent-allow"
                  onClick={() => onSetConsent('allowed')}
                >
                  Allow Analytics
                </button>
                <button
                  type="button"
                  class="btn-toggle-consent-decline"
                  onClick={() => onSetConsent('declined')}
                >
                  Decline Analytics
                </button>
              </div>
              <p class="privacy-notice-declined">Declining stops further events from being tracked.</p>
              <div class="privacy-link-container">
                <a href="/privacy/" class="privacy-policy-link" target="_blank" rel="noopener">
                  Read full Privacy Policy →
                </a>
              </div>
            </div>
          </div>
        </div>
      )}

      {consent === 'unset' && (
        <div class="consent-banner" role="region" aria-label="Privacy and Analytics Consent">
          <div class="consent-banner-content">
            <p class="consent-text">
              Ride Atlas uses optional analytics to improve route recommendations. No personal data,
              search queries, or live locations are tracked.{' '}
              <a href="/privacy/" class="consent-privacy-link" target="_blank" rel="noopener">
                Privacy Policy
              </a>
            </p>
            <div class="consent-actions">
              <button
                type="button"
                class="consent-btn consent-btn-allow"
                onClick={() => onSetConsent('allowed')}
              >
                Allow
              </button>
              <button
                type="button"
                class="consent-btn consent-btn-decline"
                onClick={() => onSetConsent('declined')}
              >
                Decline
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
