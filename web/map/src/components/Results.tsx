import {
  QuickBookmarkButton,
  QuickCheckinButton,
  QuickLikeButton,
} from '../engagement/components';
import { openSignInDialog, toggleBookmark, useEngagement } from '../engagement/store';
import { distanceToUserMi, placeGoogleMapsUrl } from '../search';
import {
  placeCanonicalTags,
  placeTagLabel,
  primaryRouteTag,
  routeTagColor,
  routeTagLabel,
} from '../tags';
import { formatRideTime, stripMarkdownInline } from '../text';
import {
  type CatalogSummary,
  type Coordinate,
  type ObjectKey,
  type ObjectKind,
  objectKeyEq,
  objectKeyStr,
} from '../types';

function routeTagTextColor(tagId: string): string {
  return tagId === 'dirt' ? '#7c2d12' : '#1e3a8a';
}

function curvinessLabel(level: string): string {
  switch (level) {
    case 'cruising':
      return 'Cruising';
    case 'flowing':
      return 'Flowing';
    case 'twisty':
      return 'Twisty';
    case 'technical':
      return 'Technical';
    default:
      return level;
  }
}

interface ResultsProps {
  idPrefix: 'desktop' | 'mobile';
  kind: ObjectKind;
  loading: boolean;
  error: string | null;
  items: CatalogSummary[];
  totalCount: number;
  page: number;
  totalPages: number;
  selectedKey: ObjectKey | null;
  savedKeys: ReadonlySet<string>;
  unavailableKeys: ObjectKey[];
  userLocation: Coordinate | null;
  savedOnly: boolean;
  layerVisible?: boolean;
  viewportSynced?: boolean;
  catalogPlacesCount: number;
  routeAlertCounts: ReadonlyMap<string, [number, boolean]>;
  onRetry: () => void;
  onSelect: (key: ObjectKey) => void;
  onHover?: (key: ObjectKey | null) => void;
  onEnableLayer?: () => void;
  onDisableViewportSync?: () => void;
  onClearFilters: () => void;
  onClearBounds: () => void;
  onBrowseRoutes: () => void;
  onDisableSavedOnly: () => void;
  onPageChange: (page: number) => void;
}

export function Results(props: ResultsProps) {
  const engagementSnap = useEngagement();
  const {
    idPrefix,
    kind,
    loading,
    error,
    items,
    totalCount,
    page,
    totalPages,
    unavailableKeys,
    userLocation,
    savedOnly,
    catalogPlacesCount,
    routeAlertCounts,
  } = props;
  const panelId = `${idPrefix}-catalog-results-panel`;
  const labelledBy = kind === 'place' ? `${idPrefix}-tab-places` : `${idPrefix}-tab-routes`;

  if (loading) {
    return (
      <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
        <div class="state-message state-loading" role="status">
          <div class="spinner" />
          <p>Loading catalog...</p>
        </div>
      </div>
    );
  }

  if (error) {
    return (
      <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
        <div class="state-message state-error" role="alert">
          <p class="error-text">Failed to load catalog: {error}</p>
          <button type="button" class="btn-retry" onClick={props.onRetry}>
            Retry
          </button>
        </div>
      </div>
    );
  }

  if (props.layerVisible === false) {
    const label = kind === 'place' ? 'Stops' : 'Rides';
    return (
      <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
        <div class="state-message state-empty">
          <p class="empty-title">{label} layer is turned off</p>
          <p class="empty-hint">Turn the {label} layer back on to see them on the map and in this list.</p>
          <div class="empty-actions">
            <button type="button" class="btn-action btn-enable-layer" onClick={props.onEnableLayer}>
              Turn on {label}
            </button>
          </div>
        </div>
      </div>
    );
  }

  if (totalCount === 0 && unavailableKeys.length === 0) {
    if (kind === 'place' && catalogPlacesCount === 0) {
      return (
        <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
          <div class="state-message state-empty">
            <p class="empty-title">No places have been added yet</p>
            <p class="empty-hint">
              Points of interest, scenic stops, and destinations will appear here as they are added
              to the catalog.
            </p>
            <div class="empty-actions">
              <button
                type="button"
                class="btn-action btn-browse-routes"
                onClick={props.onBrowseRoutes}
              >
                Browse routes
              </button>
            </div>
          </div>
        </div>
      );
    }

    if (savedOnly && !engagementSnap.user) {
      const noun = kind === 'route' ? 'routes' : 'places';
      return (
        <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
          <div class="state-message state-empty">
            <p class="empty-title">Sign in to view your bookmarked {noun}</p>
            <p class="empty-hint">Bookmarks sync to your Ride Atlas account across devices.</p>
            <div class="empty-actions">
              {engagementSnap.authEnabled && (
                <button
                  type="button"
                  class="btn-action btn-primary"
                  onClick={() => openSignInDialog()}
                >
                  Sign in
                </button>
              )}
              <button
                type="button"
                class="btn-action btn-browse-all"
                onClick={props.onDisableSavedOnly}
              >
                Show all
              </button>
            </div>
          </div>
        </div>
      );
    }

    if (savedOnly && props.savedKeys.size === 0) {
      const title =
        kind === 'route'
          ? "You haven't bookmarked any routes yet"
          : "You haven't bookmarked any places yet";
      const hint =
        kind === 'route'
          ? 'Tap the bookmark icon on a route to save it to your account.'
          : 'Tap the bookmark icon on a place to save it to your account.';
      return (
        <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
          <div class="state-message state-empty">
            <p class="empty-title">{title}</p>
            <p class="empty-hint">{hint}</p>
            <div class="empty-actions">
              <button
                type="button"
                class="btn-action btn-browse-all"
                onClick={props.onDisableSavedOnly}
              >
                Show all
              </button>
              <a href="/bookmarks/" class="btn-action btn-open-bookmarks">
                Open My Bookmarks
              </a>
            </div>
          </div>
        </div>
      );
    }

    return (
      <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
        <div class="state-message state-empty">
          <p class="empty-title">No matching results found</p>
          <p class="empty-hint">Try clearing active filters or searching a wider area.</p>
          <div class="empty-actions">
            <button type="button" class="btn-action btn-clear-filters" onClick={props.onClearFilters}>
              Clear filters
            </button>
            <button type="button" class="btn-action btn-search-all" onClick={props.onClearBounds}>
              Search all areas
            </button>
          </div>
        </div>
      </div>
    );
  }

  const displayCount = totalCount + unavailableKeys.length;
  const countLabel =
    totalPages > 1
      ? `${displayCount} results (Page ${page + 1} of ${totalPages})`
      : `${displayCount} results`;

  return (
    <div class="results-container" id={panelId} role="region" aria-labelledby={labelledBy}>
      <div class="results-content">
        <div class="results-header">
          <span class="results-count">{countLabel}</span>
          {props.viewportSynced && (
            <button
              type="button"
              class="btn-viewport-scope"
              onClick={props.onDisableViewportSync}
            >
              In map area · Show all
            </button>
          )}
        </div>

        <ul class="results-list" role="list">
          {items.map((summary) => {
            const keyId = objectKeyStr(summary.key);
            const selected = objectKeyEq(props.selectedKey, summary.key);
            const color = summary.color ?? '#64748b';
            const cardId = `${idPrefix}-card-${summary.key.id}`;
            const mapsUrl =
              summary.key.kind === 'place' && summary.point
                ? placeGoogleMapsUrl(summary.title, summary.address, summary.point)
                : null;
            const alertInfo =
              summary.key.kind === 'route' ? routeAlertCounts.get(summary.key.id) : undefined;
            const distMi = userLocation ? distanceToUserMi(summary, userLocation) : null;

            const handleKeyDown = (ev: KeyboardEvent) => {
              if (ev.key === 'Enter' || ev.key === ' ') {
                const target = ev.target as Element | null;
                if (
                  target?.closest?.('.btn-card-bookmark') ||
                  target?.closest?.('.btn-card-like') ||
                  target?.closest?.('.btn-card-checkin') ||
                  target?.closest?.('.btn-card-maps')
                ) {
                  return;
                }
                ev.preventDefault();
                props.onSelect(summary.key);
              }
            };

            return (
              <li key={keyId} class="result-item">
                <article
                  id={cardId}
                  class={selected ? 'result-card card-selected' : 'result-card'}
                  style={
                    summary.key.kind === 'route' ? `--route-color: ${color};` : undefined
                  }
                  role="button"
                  tabIndex={0}
                  data-kind={summary.key.kind}
                  data-id={summary.key.id}
                  onClick={() => props.onSelect(summary.key)}
                  onMouseEnter={() => props.onHover?.(summary.key)}
                  onMouseLeave={() => props.onHover?.(null)}
                  onKeyDown={handleKeyDown}
                >
                  {summary.key.kind === 'route' && (
                    <span
                      class="card-color-stripe"
                      aria-hidden="true"
                      style={`background-color: ${color};`}
                    />
                  )}
                  <div class="card-header">
                    <h2 class="card-title">{stripMarkdownInline(summary.title)}</h2>
                    <div class="card-header-actions">
                      {(summary.key.kind === 'route' || summary.key.kind === 'place') && (
                        <>
                          <QuickLikeButton
                            kind={summary.key.kind}
                            id={summary.key.id}
                            title={stripMarkdownInline(summary.title)}
                          />
                          <QuickCheckinButton
                            kind={summary.key.kind}
                            id={summary.key.id}
                            title={stripMarkdownInline(summary.title)}
                          />
                          <QuickBookmarkButton
                            kind={summary.key.kind}
                            id={summary.key.id}
                            title={stripMarkdownInline(summary.title)}
                          />
                        </>
                      )}
                    </div>
                  </div>
                  <div class="card-badges">
                    {summary.key.kind === 'route' ? (
                      <>
                        {summary.distance_mi != null && (
                          <span class="badge-distance">
                            {summary.distance_mi.toFixed(1)} mi
                            {formatRideTime(summary.estimated_ride_time_min)
                              ? ` · ${formatRideTime(summary.estimated_ride_time_min)}`
                              : ''}
                          </span>
                        )}
                        {(() => {
                          const rTag = primaryRouteTag(summary.tags, summary.surface_kind);
                          const rColor = routeTagColor(rTag);
                          return (
                            <span
                              class="badge-category"
                              ref={(el) => {
                                if (el) {
                                  el.setAttribute(
                                    'style',
                                    `background-color: ${rColor}20; color: ${routeTagTextColor(rTag)};`,
                                  );
                                }
                              }}
                            >
                              <span class="badge-dot" style={`background-color: ${rColor};`} />
                              {routeTagLabel(rTag)}
                            </span>
                          );
                        })()}
                        {distMi !== null ? (
                          <span class="badge-proximity" title="Distance from your location">
                            📍 {distMi.toFixed(1)} mi away
                          </span>
                        ) : alertInfo && alertInfo[0] > 0 ? (
                          <span
                            class={
                              alertInfo[1] ? 'badge-route-alert is-closure' : 'badge-route-alert'
                            }
                          >
                            {alertInfo[1] && alertInfo[0] === 1
                              ? '⚠ Closure'
                              : alertInfo[1]
                                ? `⚠ ${alertInfo[0]} alerts (closure)`
                                : alertInfo[0] === 1
                                  ? '⚠ 1 alert'
                                  : `⚠ ${alertInfo[0]} alerts`}
                          </span>
                        ) : summary.safety?.max_fuel_gap_mi != null &&
                          summary.safety.max_fuel_gap_mi >= 60 ? (
                          <span
                            class={
                              summary.safety.max_fuel_gap_mi >= 90
                                ? 'badge-safety is-danger'
                                : 'badge-safety is-warn'
                            }
                            title="Longest stretch without fuel along route"
                          >
                            ⛽ {summary.safety.max_fuel_gap_mi.toFixed(0)} mi no fuel
                          </span>
                        ) : summary.safety?.unpaved_mi != null &&
                          summary.safety.unpaved_mi >= 0.2 ? (
                          <span
                            class="badge-safety is-warn"
                            title="Unpaved or gravel road sections tagged in OpenStreetMap"
                          >
                            ⚠ {summary.safety.unpaved_mi.toFixed(1)} mi unpaved
                          </span>
                        ) : summary.safety?.low_water_crossing_count != null &&
                          summary.safety.low_water_crossing_count > 0 ? (
                          <span
                            class="badge-safety is-water"
                            title="Low-water crossings / fords along route (caution after rain)"
                          >
                            💧 {summary.safety.low_water_crossing_count} low-water
                          </span>
                        ) : summary.safety?.no_service_mi != null &&
                          summary.safety.no_service_mi >= 2 ? (
                          <span
                            class="badge-safety is-nocell"
                            title="Miles without 4G/5G cell service (FCC Broadband Data Collection)"
                          >
                            📵 {summary.safety.no_service_mi.toFixed(0)} mi no cell
                          </span>
                        ) : summary.curviness ? (
                          <span class={`badge-curviness is-${summary.curviness.level}`}>
                            {curvinessLabel(summary.curviness.level)}
                          </span>
                        ) : null}
                      </>
                    ) : (
                      <>
                        {placeCanonicalTags(summary.tags).map((tid) => (
                          <span key={tid} class="badge-place">
                            {placeTagLabel(tid)}
                          </span>
                        ))}
                        {distMi !== null ? (
                          <span class="badge-proximity" title="Distance from your location">
                            📍 {distMi.toFixed(1)} mi away
                          </span>
                        ) : summary.town?.trim() || summary.address?.trim() ? (
                          <span class="badge-route-type">{summary.town ?? summary.address}</span>
                        ) : null}
                      </>
                    )}
                  </div>
                  <p class="card-summary">{summary.summary}</p>
                  {mapsUrl && (
                    <a
                      class="btn-card-maps"
                      aria-label="Open in Google Maps"
                      href={mapsUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={(ev) => ev.stopPropagation()}
                      onKeyDown={(ev) => ev.stopPropagation()}
                    >
                      Open in Google Maps
                    </a>
                  )}
                </article>
              </li>
            );
          })}

          {unavailableKeys.map((k) => (
            <li key={objectKeyStr(k)} class="result-item result-item-unavailable">
              <div class="result-card card-unavailable">
                <div class="card-header">
                  <h2 class="card-title">Unavailable {k.kind}</h2>
                  <button
                    type="button"
                    class="btn-card-bookmark btn-remove-saved is-bookmarked"
                    aria-label={`Remove unavailable bookmarked ${k.kind}`}
                    onClick={() => {
                      if (k.kind === 'route' || k.kind === 'place') {
                        void toggleBookmark(k.kind, k.id);
                      }
                    }}
                  >
                    Remove
                  </button>
                </div>
                <p class="card-summary">This item is no longer available in the catalog.</p>
              </div>
            </li>
          ))}
        </ul>

        {totalPages > 1 && (
          <nav class="pagination-nav" aria-label="Pagination">
            <button
              type="button"
              class="btn-page btn-prev"
              disabled={page === 0}
              onClick={() => props.onPageChange(page - 1)}
            >
              Previous
            </button>
            <span class="page-indicator">
              Page {page + 1} of {totalPages}
            </span>
            <button
              type="button"
              class="btn-page btn-next"
              disabled={page + 1 >= totalPages}
              onClick={() => props.onPageChange(page + 1)}
            >
              Next
            </button>
          </nav>
        )}
      </div>
    </div>
  );
}
