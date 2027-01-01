import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import {
  COUNTY_CONDITION_SOURCES,
  MAX_LISTED_ALERTS,
  STATE_CONDITION_SOURCES,
  alertBadgeInfo,
  alertDistanceToUserMi,
  alertFocusId,
  alertMatchesFilter,
  displayDatesSuffix,
  displaySourceLabel,
  displaySourceUrl,
  isCuratedAlert,
  matchedRouteIdsForAlert,
  sortAlerts,
} from '../conditions';
import { conditionSourcesFromStates, loadStatesManifest, type StatesManifest } from '../states';
import type { ConditionsFilter } from '../state';
import type { CatalogIndex, Coordinate, RoadCondition } from '../types';

export type ConditionsStatusState =
  | { kind: 'idle' }
  | { kind: 'loading' }
  | { kind: 'ready'; updated: string; total: number }
  | { kind: 'error'; message: string };

interface RouteMeta {
  title: string;
  color: string;
}

interface ConditionsPanelProps {
  idPrefix: 'desktop' | 'mobile';
  alerts: RoadCondition[];
  catalog: CatalogIndex | null;
  status: ConditionsStatusState;
  filter: ConditionsFilter;
  visibleOnMap: boolean;
  activeAlertId: string | null;
  userLocation: Coordinate | null;
  routeMetaById: ReadonlyMap<string, RouteMeta>;
  onFilterChange: (filter: ConditionsFilter) => void;
  onToggleMapLayer: (visible: boolean) => void;
  onRetry: () => void;
  onFocusAlert: (lat: number, lon: number, id: string) => void;
  onSelectRoute: (routeId: string) => void;
  onRequestLocation: () => void;
}

export function ConditionsPanel(props: ConditionsPanelProps) {
  const {
    idPrefix,
    alerts,
    catalog,
    status,
    filter,
    visibleOnMap,
    activeAlertId,
    userLocation,
  } = props;
  const [preferSeverity, setPreferSeverity] = useState(false);
  const [shareStatus, setShareStatus] = useState('');
  const [manualCopyUrl, setManualCopyUrl] = useState<string | null>(null);
  const [statesManifest, setStatesManifest] = useState<StatesManifest | null>(null);
  const manualRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let active = true;
    loadStatesManifest().then((m) => {
      if (active && m) setStatesManifest(m);
    });
    return () => {
      active = false;
    };
  }, []);

  const sourceGroups = useMemo(() => {
    const parsed = conditionSourcesFromStates(statesManifest);
    if (parsed.stateRegional.length > 0 || parsed.county.length > 0) {
      const groups: Array<[string, typeof STATE_CONDITION_SOURCES]> = [];
      if (parsed.stateRegional.length > 0) groups.push(['State & Regional', parsed.stateRegional]);
      if (parsed.county.length > 0) groups.push([parsed.countyHeading, parsed.county]);
      return groups;
    }
    return [
      ['State & Regional', STATE_CONDITION_SOURCES],
      ['Hill Country Counties', COUNTY_CONDITION_SOURCES],
    ] as Array<[string, typeof STATE_CONDITION_SOURCES]>;
  }, [statesManifest]);

  const sortByNearest = Boolean(userLocation) && !preferSeverity;

  const onRoutesCount = useMemo(() => {
    return alerts.filter((a) =>
      catalog ? matchedRouteIdsForAlert(a, catalog).length > 0 : a.route_ids.length > 0,
    ).length;
  }, [alerts, catalog]);

  const filtered = useMemo(() => {
    const list = alerts.filter((a) => {
      if (filter === 'routes') {
        return catalog ? matchedRouteIdsForAlert(a, catalog).length > 0 : a.route_ids.length > 0;
      }
      return alertMatchesFilter(a, filter);
    });
    return sortAlerts(list, userLocation, preferSeverity);
  }, [alerts, catalog, filter, preferSeverity, userLocation]);

  const handleShareAlerts = async () => {
    const url = `${window.location.origin}/alerts/`;
    if (typeof navigator.share === 'function') {
      try {
        await navigator.share({ title: 'Central Texas Road Alerts & Closures', url });
        return;
      } catch (err) {
        if (err instanceof DOMException && err.name === 'AbortError') return;
      }
    }
    try {
      await navigator.clipboard.writeText(url);
      setManualCopyUrl(null);
      setShareStatus('Link copied');
    } catch {
      setManualCopyUrl(url);
      setShareStatus('');
      window.setTimeout(() => manualRef.current?.select(), 0);
    }
  };

  const filters: Array<[ConditionsFilter, string]> = [
    ['all', 'All'],
    ['routes', onRoutesCount > 0 ? `On routes (${onRoutesCount})` : 'On routes'],
    ['closed', 'Closures'],
    ['seal', 'Chip seal'],
  ];

  const toggleId = `${idPrefix}-conditions-toggle`;
  const manualId = `${idPrefix}-alerts-manual-copy`;

  const emptyMessage =
    filter === 'all'
      ? 'No active road work or closures in Central Texas right now.'
      : filter === 'routes'
        ? 'No active road alerts intersect catalog routes right now.'
        : filter === 'closed'
          ? 'No road closures in Central Texas right now.'
          : 'No chip seal work reported in Central Texas right now.';

  return (
    <div class="conditions-panel" role="tabpanel" aria-label="Road conditions">
      <div class="conditions-live-row">
        {status.kind === 'loading' && (
          <>
            <span class="conditions-live-dot is-loading" aria-hidden="true" />
            <span>Loading live conditions…</span>
          </>
        )}
        {status.kind === 'ready' && (
          <>
            <span class="conditions-live-dot" aria-hidden="true" />
            <span>
              Live · updated {status.updated} · {status.total} active in Central Texas
            </span>
          </>
        )}
        {status.kind === 'error' && (
          <>
            <span class="conditions-live-dot is-error" aria-hidden="true" />
            <span>Live conditions unavailable</span>
          </>
        )}
        {status.kind === 'idle' && <span>Road alerts</span>}
        <button type="button" class="btn-share-alerts" onClick={handleShareAlerts}>
          Share alerts
        </button>
      </div>

      <div class="conditions-share-status" role="status" aria-live="polite">
        {shareStatus}
      </div>
      {manualCopyUrl && (
        <div class="manual-copy-container">
          <label for={manualId} class="manual-copy-label">
            Copy this link manually:
          </label>
          <input
            ref={manualRef}
            id={manualId}
            type="text"
            readOnly
            class="input-manual-copy"
            value={manualCopyUrl}
            onFocus={(ev) => (ev.currentTarget as HTMLInputElement).select()}
          />
        </div>
      )}

      <div class="conditions-filters" role="group" aria-label="Condition filters">
        {filters.map(([value, label]) => (
          <button
            key={value}
            type="button"
            class={filter === value ? 'cond-chip cond-chip-active' : 'cond-chip'}
            aria-pressed={filter === value ? 'true' : 'false'}
            onClick={() => props.onFilterChange(value)}
          >
            {label}
          </button>
        ))}
      </div>

      <div class="conditions-sort-row" role="group" aria-label="Alert sort order">
        <span class="conditions-sort-label">Sorted by:</span>
        <button
          type="button"
          class={sortByNearest ? 'cond-sort-btn is-active' : 'cond-sort-btn'}
          aria-pressed={sortByNearest ? 'true' : 'false'}
          title={
            userLocation
              ? 'Sort alerts closest to your location first'
              : 'Use your location to sort alerts by proximity'
          }
          onClick={() => {
            setPreferSeverity(false);
            if (!userLocation) props.onRequestLocation();
          }}
        >
          <span aria-hidden="true">📍 </span>Nearest
        </button>
        <button
          type="button"
          class={!sortByNearest ? 'cond-sort-btn is-active' : 'cond-sort-btn'}
          aria-pressed={!sortByNearest ? 'true' : 'false'}
          onClick={() => setPreferSeverity(true)}
        >
          Severity &amp; road
        </button>
      </div>

      {status.kind === 'error' ? (
        <div class="conditions-error" role="alert">
          <p>Could not load TxDOT conditions: {status.message}</p>
          <button type="button" class="btn-action" onClick={props.onRetry}>
            Retry
          </button>
        </div>
      ) : filtered.length === 0 ? (
        <p class="conditions-empty">{emptyMessage}</p>
      ) : (
        <div class="conditions-list">
          {filtered.slice(0, MAX_LISTED_ALERTS).map((alert) => {
            const badge = alertBadgeInfo(alert);
            const focusId = alertFocusId(alert);
            const active = activeAlertId === focusId;
            const hasCoords = alert.lat != null && alert.lon != null;
            const limits =
              !alert.from && !alert.to
                ? ''
                : !alert.to
                  ? alert.from
                  : `${alert.from} → ${alert.to}`;
            const distMi = userLocation ? alertDistanceToUserMi(alert, userLocation) : null;
            const matchedIds = catalog ? matchedRouteIdsForAlert(alert, catalog) : alert.route_ids;
            const sourceLabel = displaySourceLabel(alert);
            const safeUrl = displaySourceUrl(alert);
            const datesText = displayDatesSuffix(alert);
            const cardCls = hasCoords
              ? active
                ? 'condition-card is-clickable is-active'
                : 'condition-card is-clickable'
              : active
                ? 'condition-card is-active'
                : 'condition-card';
            return (
              <article
                key={focusId}
                class={cardCls}
                aria-current={active ? 'true' : undefined}
              >
                <header class="condition-card-head">
                  <span class={badge.cls}>{badge.label}</span>
                  <strong class="condition-road">{alert.road}</strong>
                  <span
                    class={
                      isCuratedAlert(alert)
                        ? 'source-type-badge is-curated'
                        : 'source-type-badge is-live'
                    }
                  >
                    {isCuratedAlert(alert) ? 'Curated local' : 'Live TxDOT'}
                  </span>
                  {hasCoords && (
                    <button
                      type="button"
                      class="condition-view-cue"
                      aria-label={`View ${alert.road} on map`}
                      onClick={() => props.onFocusAlert(alert.lat!, alert.lon!, focusId)}
                    >
                      View on map →
                    </button>
                  )}
                </header>
                {distMi !== null && (
                  <div class="condition-distance-row">
                    <span
                      class="badge-proximity condition-distance-badge"
                      title="Distance from your location"
                    >
                      📍 {distMi.toFixed(1)} mi away
                    </span>
                  </div>
                )}
                {limits && <p class="condition-limits">{limits}</p>}
                {alert.desc && <p class="condition-desc">{alert.desc}</p>}
                {alert.detour && <p class="condition-detour">Detour in place</p>}
                {matchedIds.length > 0 && (
                  <div class="condition-routes">
                    <span class="condition-routes-label">Affects routes:</span>
                    {matchedIds.map((rid) => {
                      const meta = props.routeMetaById.get(rid);
                      return (
                        <button
                          key={rid}
                          type="button"
                          class="condition-route-chip"
                          onClick={(ev) => {
                            ev.stopPropagation();
                            props.onSelectRoute(rid);
                          }}
                        >
                          <span
                            class="condition-route-dot"
                            style={`background-color: ${meta?.color ?? '#2563eb'};`}
                            aria-hidden="true"
                          />
                          <span>{meta?.title ?? rid}</span>
                        </button>
                      );
                    })}
                  </div>
                )}
                <p class="condition-meta">
                  Source:{' '}
                  {safeUrl ? (
                    <a
                      href={safeUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={(ev) => ev.stopPropagation()}
                      onKeyDown={(ev) => ev.stopPropagation()}
                    >
                      {sourceLabel}
                    </a>
                  ) : (
                    <span>{sourceLabel}</span>
                  )}
                  {datesText && <span>{datesText}</span>}
                </p>
              </article>
            );
          })}
          {filtered.length > MAX_LISTED_ALERTS && (
            <p class="conditions-more">
              …and {filtered.length - MAX_LISTED_ALERTS} more on the map.
            </p>
          )}
        </div>
      )}

      <label class="checkbox-label conditions-toggle-row" for={toggleId}>
        <input
          id={toggleId}
          type="checkbox"
          class="checkbox-conditions"
          checked={visibleOnMap}
          onChange={(ev) => props.onToggleMapLayer((ev.currentTarget as HTMLInputElement).checked)}
        />
        <span>Show on map</span>
      </label>

      <div class="conditions-sources">
        <h3 class="conditions-sources-heading">Sources</h3>
        {sourceGroups.map(([groupTitle, entries]) => (
          <div key={groupTitle}>
            <h4 class="conditions-sources-subheading">{groupTitle}</h4>
            <ul class="conditions-sources-list">
              {entries.map((src) => (
                <li key={src.name}>
                  <div class="conditions-source-info">
                    <span class="conditions-source-name">{src.name}</span>
                    <span class="conditions-source-note">{src.note}</span>
                  </div>
                  <div class="conditions-source-links">
                    {src.links.map((link) => (
                      <a
                        key={link.url}
                        href={link.url}
                        target="_blank"
                        rel="noopener noreferrer"
                      >
                        {link.label}
                      </a>
                    ))}
                  </div>
                </li>
              ))}
            </ul>
          </div>
        ))}
        <p class="conditions-attribution">
          State roads (US, TX/SH, FM, RM, RR) update live from TxDOT DriveTexas every 15 minutes.
          County road closures are curated from verified county Road &amp; Bridge and Emergency
          Management channels; several rural counties publish closures only during storms or by
          phone.
        </p>
      </div>
    </div>
  );
}
