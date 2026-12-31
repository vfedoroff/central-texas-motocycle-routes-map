import { useEffect, useRef, useState } from 'preact/hooks';
import { trackGpxDownload, trackMapsClick, trackShare } from '../adapters';
import { EngagementActionBar } from '../engagement/components';
import {
  alertBadgeInfo,
  alertFocusId,
  displayDatesSuffix,
  displaySourceLabel,
  displaySourceUrl,
  isCuratedAlert,
  matchingAlertsForRoute,
} from '../conditions';
import { placeGoogleMapsUrl } from '../search';
import {
  JARGON_DEFINITIONS,
  formatRideTime,
  placeCategoryDescription,
  placeCategoryLabel,
  stripMarkdownInline,
} from '../text';
import type { ObjectDetail, ObjectKey, RoadCondition } from '../types';

function capitalizeFirst(s: string): string {
  if (!s) return s;
  return s[0].toUpperCase() + s.slice(1);
}

function curvinessLabel(level: string): string {
  return capitalizeFirst(level);
}

function routeBadgeColor(cat: string, fallback: string): string {
  switch (cat) {
    case 'Twisties & Canyons':
      return '#b91c1c';
    case 'Lakes & Rivers':
      return '#1d4ed8';
    case 'German Towns & Culture':
      return '#7e22ce';
    case 'Plains & Ranchlands':
      return '#15803d';
    case 'Dirt Roads':
      return '#9a3412';
    default:
      return fallback;
  }
}

interface DetailsProps {
  detail: ObjectDetail | null;
  loading: boolean;
  error: string | null;
  saved: boolean;
  hasReturnRoute: boolean;
  conditionsAlerts: RoadCondition[];
  deadZonesVisible?: boolean;
  onToggleDeadZones?: (next?: boolean) => void;
  onBack: () => void;
  onBackToRoute: () => void;
  onSelectPlace: (key: ObjectKey) => void;
  onFocusAlert: (lat: number, lon: number, id: string) => void;
  onRetry: () => void;
  onToggleSave: (key: ObjectKey) => void;
}

export function Details(props: DetailsProps) {
  const { detail, loading, error, saved, hasReturnRoute, conditionsAlerts } = props;
  const manualRef = useRef<HTMLInputElement>(null);
  const [shareStatus, setShareStatus] = useState('');
  const [manualCopyUrl, setManualCopyUrl] = useState<string | null>(null);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      const nodes = document.querySelectorAll<HTMLElement>(
        '.btn-back-to-results, .btn-back-to-route',
      );
      let fallback: HTMLElement | null = null;
      for (const el of nodes) {
        if (el.offsetParent !== null || el.clientWidth > 0) {
          el.focus();
          return;
        }
        if (!fallback) fallback = el;
      }
      fallback?.focus();
    }, 40);
    return () => window.clearTimeout(timer);
  }, [detail?.key.kind, detail?.key.id, hasReturnRoute]);

  useEffect(() => {
    setShareStatus('');
    setManualCopyUrl(null);
  }, [detail?.key.kind, detail?.key.id]);

  const handleShare = async () => {
    if (!detail) return;
    trackShare(detail.key.kind, detail.key.id);
    const shareUrl =
      detail.key.kind === 'route'
        ? `${window.location.origin}/routes/${detail.key.id}/`
        : `${window.location.origin}/map/?kind=${encodeURIComponent(detail.key.kind)}&id=${encodeURIComponent(detail.key.id)}`;

    if (typeof navigator.share === 'function') {
      try {
        await navigator.share({ title: detail.title, url: shareUrl });
        return;
      } catch (err) {
        if (err instanceof DOMException && err.name === 'AbortError') return;
      }
    }

    try {
      await navigator.clipboard.writeText(shareUrl);
      setManualCopyUrl(null);
      setShareStatus('Link copied');
    } catch {
      setManualCopyUrl(shareUrl);
      setShareStatus('');
      window.setTimeout(() => manualRef.current?.select(), 0);
    }
  };

  const isNotFound = error === 'Object not found';
  const showSaveBtn = Boolean(detail || saved);
  const matchingAlerts =
    detail?.key.kind === 'route'
      ? matchingAlertsForRoute(
          conditionsAlerts,
          detail.key.id,
          detail.via,
          detail.title,
          detail.bounds,
        )
      : [];

  return (
    <article class="detail-view">
      <header class="detail-nav-header">
        {hasReturnRoute ? (
          <button type="button" class="btn-back-to-route" onClick={props.onBackToRoute}>
            ← Back to route
          </button>
        ) : (
          <button type="button" class="btn-back-to-results" onClick={props.onBack}>
            ← Back to results
          </button>
        )}
        {showSaveBtn ? (
          <button
            type="button"
            class={saved ? 'btn-detail-save is-saved' : 'btn-detail-save'}
            aria-label={
              detail
                ? saved
                  ? `Remove ${detail.title} from saved`
                  : `Save ${detail.title}`
                : 'Remove object from saved'
            }
            onClick={() => detail && props.onToggleSave(detail.key)}
          >
            {saved ? '★ Saved' : '☆ Save'}
          </button>
        ) : (
          <span class="detail-header-spacer" />
        )}
      </header>

      {loading && (
        <div class="detail-loading" role="status">
          <span class="loading-spinner" />
          <span>Loading details...</span>
        </div>
      )}

      {!loading && error && (
        <div class="detail-error" role="alert">
          <p class="detail-error-message">{error}</p>
          {isNotFound ? (
            <button type="button" class="btn-retry-detail" onClick={props.onBack}>
              Back to results
            </button>
          ) : (
            <button type="button" class="btn-retry-detail" onClick={props.onRetry}>
              Retry
            </button>
          )}
        </div>
      )}

      {!loading && !error && detail && (
        <div class="detail-content">
          <div class="detail-header-info">
            <h2 class="detail-title">{stripMarkdownInline(detail.title)}</h2>
            {detail.category && (
              <span
                class="detail-category-badge"
                style={`background-color: ${routeBadgeColor(detail.category, detail.color ?? '#3b82f6')};`}
              >
                {detail.category}
              </span>
            )}
            {detail.place_category && (
              <span
                class="detail-place-category-badge"
                title={placeCategoryDescription(detail.place_category) ?? undefined}
              >
                {placeCategoryLabel(detail.place_category)}
              </span>
            )}
            <p class="detail-summary">{detail.summary}</p>
            {(detail.key.kind === 'route' || detail.key.kind === 'place') && (
              <EngagementActionBar
                kind={detail.key.kind}
                id={detail.key.id}
                title={stripMarkdownInline(detail.title)}
              />
            )}
            {detail.address?.trim() && (
              <p class="detail-address">
                <strong>Address: </strong>
                {detail.address}
              </p>
            )}
            {detail.hours?.trim() && (
              <p class="detail-address">
                <strong>Hours: </strong>
                {detail.hours}
              </p>
            )}
            {detail.phone?.trim() && (
              <p class="detail-address">
                <strong>Phone: </strong>
                <a href={`tel:${detail.phone.trim()}`}>{detail.phone.trim()}</a>
              </p>
            )}
            {detail.website?.trim() && (
              <p class="detail-address">
                <strong>Website: </strong>
                <a href={detail.website.trim()} target="_blank" rel="noopener noreferrer">
                  {detail.website.trim()}
                </a>
              </p>
            )}

            <div class="detail-share-actions">
              {detail.key.kind === 'route' && (
                <>
                  <div class="detail-primary-actions">
                    {detail.gpx_url && (
                      <a
                        href={detail.gpx_url}
                        download=""
                        class="detail-link detail-gpx-download detail-primary-gpx"
                        onClick={() => trackGpxDownload(detail.key.id)}
                      >
                        ⬇ Download GPX
                      </a>
                    )}
                    {detail.navigation_links[0] && (
                      <a
                        href={detail.navigation_links[0].url}
                        target="_blank"
                        rel="noopener"
                        class="detail-link detail-primary-maps"
                        onClick={() => trackMapsClick('route', detail.key.id)}
                      >
                        {detail.navigation_links[0].mode === 'start'
                          ? 'Directions to start ↗'
                          : 'Open in Google Maps ↗'}
                      </a>
                    )}
                    <button
                      type="button"
                      class="detail-link btn-copy-route-link"
                      onClick={handleShare}
                    >
                      Share ride
                    </button>
                  </div>
                  {detail.gpx_url && (
                    <p class="gpx-format-cue">
                      GPX track for Garmin, Kurviger, Rever, Calimoto, Scenic, OsmAnd, Gaia GPS &amp; Harley-Davidson
                      {detail.gpx_route_url && (
                        <>
                          {' · '}
                          <a
                            href={detail.gpx_route_url}
                            download=""
                            class="gpx-route-download"
                            onClick={() => trackGpxDownload(detail.key.id)}
                          >
                            GPX Route (shaping points)
                          </a>
                        </>
                      )}{' '}
                      · <a href="/how-to-use-gpx/">How to use GPX</a>
                    </p>
                  )}
                </>
              )}

              <div class="share-status" role="status" aria-live="polite">
                {shareStatus}
              </div>

              {manualCopyUrl && (
                <div class="manual-copy-container">
                  <label for="manual-copy-input" class="manual-copy-label">
                    Copy this link manually:
                  </label>
                  <input
                    ref={manualRef}
                    id="manual-copy-input"
                    type="text"
                    readOnly
                    class="input-manual-copy"
                    value={manualCopyUrl}
                    onFocus={(ev) => (ev.currentTarget as HTMLInputElement).select()}
                  />
                </div>
              )}
            </div>
          </div>

          {detail.key.kind === 'place' && detail.body_html.trim() && (
            <div class="detail-body" dangerouslySetInnerHTML={{ __html: detail.body_html }} />
          )}

          {(detail.distance_mi != null ||
            detail.estimated_ride_time_min != null ||
            detail.route_type ||
            detail.start_label) && (
            <div class="detail-stats-grid">
              {detail.distance_mi != null && (
                <div class="detail-stat detail-distance">
                  <strong>Distance: </strong>
                  <span>{detail.distance_mi.toFixed(1)} mi</span>
                </div>
              )}
              {formatRideTime(detail.estimated_ride_time_min) && (
                <div class="detail-stat detail-ride-time">
                  <strong>Ride time: </strong>
                  <span>{formatRideTime(detail.estimated_ride_time_min)}</span>
                </div>
              )}
              {detail.route_type && (
                <div class="detail-stat detail-route-type">
                  <strong>Route type: </strong>
                  <span>{detail.route_type === 'loop' ? 'Loop' : 'Corridor'}</span>
                </div>
              )}
              {detail.start_label && (
                <div class="detail-stat detail-start">
                  <strong>Starts at: </strong>
                  <span>{detail.start_label}</span>
                </div>
              )}
            </div>
          )}

          {detail.curviness && (() => {
            const c = detail.curviness;
            const total = Math.max(c.total_turns, 1);
            const swpPct = Math.round((c.sweepers / total) * 100);
            const medPct = Math.round((c.medium_turns / total) * 100);
            const tgtPct = Math.max(0, 100 - swpPct - medPct);
            return (
              <section class="detail-curviness-card" aria-label="Ride profile">
                <div class="detail-curviness-header">
                  <span class="detail-curviness-title">Ride Profile</span>
                  <span class={`badge-curviness is-${c.level}`}>{curvinessLabel(c.level)}</span>
                </div>
                <div class="detail-curviness-grid">
                  <div class="detail-curviness-metric">
                    <strong>Turns</strong>
                    <span>
                      {c.total_turns} ({c.turns_per_mile.toFixed(1)}/mi)
                    </span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Peak 5 mi</strong>
                    <span>{c.peak_5mi_turns_per_mile.toFixed(1)} turns/mi</span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Twisty road</strong>
                    <span>{c.twisty_pct.toFixed(0)}%</span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Longest straight</strong>
                    <span>{c.longest_straight_mi.toFixed(1)} mi</span>
                  </div>
                </div>
                {c.total_turns > 0 && (
                  <>
                    <div
                      class="curviness-bar"
                      role="img"
                      aria-label={`${c.sweepers} sweepers, ${c.medium_turns} medium turns, ${c.tight_turns} tight turns`}
                    >
                      {c.sweepers > 0 && (
                        <span class="curviness-seg is-sweeper" style={`width: ${swpPct}%;`} />
                      )}
                      {c.medium_turns > 0 && (
                        <span class="curviness-seg is-medium" style={`width: ${medPct}%;`} />
                      )}
                      {c.tight_turns > 0 && (
                        <span class="curviness-seg is-tight" style={`width: ${tgtPct}%;`} />
                      )}
                    </div>
                    <div class="curviness-legend">
                      <span class="curviness-legend-item">
                        <span class="curviness-dot is-sweeper" aria-hidden="true" />
                        {c.sweepers} sweepers
                      </span>
                      <span class="curviness-legend-item">
                        <span class="curviness-dot is-medium" aria-hidden="true" />
                        {c.medium_turns} medium
                      </span>
                      <span class="curviness-legend-item">
                        <span class="curviness-dot is-tight" aria-hidden="true" />
                        {c.tight_turns} tight
                      </span>
                      {c.hairpins > 0 && (
                        <span class="curviness-legend-item is-hairpin">
                          · {c.hairpins} hairpins
                        </span>
                      )}
                    </div>
                  </>
                )}
              </section>
            );
          })()}

          {detail.elevation && (() => {
            const elev = detail.elevation;
            const width = 320;
            const height = 74;
            const padX = 4;
            const padY = 6;
            const usableW = width - 2 * padX;
            const usableH = height - 2 * padY;
            const maxDist = Math.max(
              elev.profile.length > 0 ? elev.profile[elev.profile.length - 1].distance_mi : 1,
              0.1,
            );
            const minE = elev.min_ft;
            const spanE = Math.max(elev.max_ft - elev.min_ft, 50);
            let lineD = '';
            let areaD = '';
            if (elev.profile.length >= 2) {
              elev.profile.forEach((pt, idx) => {
                const x = padX + (pt.distance_mi / maxDist) * usableW;
                const y = padY + usableH - ((pt.elevation_ft - minE) / spanE) * usableH;
                if (idx === 0) {
                  lineD += `M${x.toFixed(1)},${y.toFixed(1)}`;
                  areaD += `M${x.toFixed(1)},${(height - padY).toFixed(1)} L${x.toFixed(1)},${y.toFixed(1)}`;
                } else {
                  lineD += ` L${x.toFixed(1)},${y.toFixed(1)}`;
                  areaD += ` L${x.toFixed(1)},${y.toFixed(1)}`;
                }
              });
              areaD += ` L${(padX + usableW).toFixed(1)},${(height - padY).toFixed(1)} Z`;
            }
            const strokeColor = detail.color ?? '#2563eb';
            return (
              <section class="detail-elevation-card" aria-label="Elevation profile">
                <div class="detail-curviness-header">
                  <span class="detail-curviness-title">Elevation</span>
                  <span class="elevation-range-pill">
                    {elev.min_ft}–{elev.max_ft} ft
                  </span>
                </div>
                <div class="detail-curviness-grid">
                  <div class="detail-curviness-metric">
                    <strong>Total gain</strong>
                    <span>
                      +{elev.gain_ft} ft ({elev.gain_per_mile_ft.toFixed(0)} ft/mi)
                    </span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Max grade</strong>
                    <span>{elev.max_grade_pct.toFixed(1)}%</span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Net relief</strong>
                    <span>{elev.relief_ft} ft</span>
                  </div>
                  <div class="detail-curviness-metric">
                    <strong>Peak</strong>
                    <span>{elev.max_ft} ft</span>
                  </div>
                </div>
                {lineD && (
                  <div class="elevation-chart-wrap">
                    <svg
                      class="elevation-chart-svg"
                      viewBox="0 0 320 74"
                      preserveAspectRatio="none"
                      role="img"
                      aria-label={`Elevation profile: +${elev.gain_ft} ft gain, range ${elev.min_ft} to ${elev.max_ft} ft`}
                    >
                      <path d={areaD} fill={strokeColor} fill-opacity="0.16" />
                      <path
                        d={lineD}
                        fill="none"
                        stroke={strokeColor}
                        stroke-width="2"
                        stroke-linejoin="round"
                        stroke-linecap="round"
                      />
                    </svg>
                    <div class="elevation-chart-axis">
                      <span>0 mi</span>
                      <span>
                        {elev.min_ft} ft – {elev.max_ft} ft
                      </span>
                      <span>{maxDist.toFixed(0)} mi</span>
                    </div>
                  </div>
                )}
              </section>
            );
          })()}

          {(detail.fuel ||
            (detail.surface && detail.surface.unpaved_mi >= 0.1) ||
            (detail.water_crossings && detail.water_crossings.count > 0) ||
            (detail.coverage &&
              (detail.coverage.no_service_mi >= 0.5 || detail.coverage.weak_signal_mi >= 1.0))) && (
            <section class="detail-safety-card" aria-label="Fuel and road safety">
              {detail.fuel && (() => {
                const fuel = detail.fuel;
                const totalMi = Math.max(detail.distance_mi ?? 1, 0.1);
                const gapCls =
                  fuel.max_gap_mi >= 90
                    ? 'badge-safety is-danger'
                    : fuel.max_gap_mi >= 60
                      ? 'badge-safety is-warn'
                      : 'badge-safety is-ok';
                const stripCls =
                  fuel.max_gap_mi >= 90
                    ? 'fuel-strip-gap is-danger'
                    : fuel.max_gap_mi >= 60
                      ? 'fuel-strip-gap is-warn'
                      : 'fuel-strip-gap';
                const stopsLabel =
                  fuel.stop_count === 1
                    ? '1 fuel stop along route'
                    : `${fuel.stop_count} fuel stops along route`;
                const isWrap = fuel.max_gap_end_mi < fuel.max_gap_start_mi;
                const gapLeft = Math.min(Math.max((fuel.max_gap_start_mi / totalMi) * 100, 0), 100);
                const gapWidth = isWrap
                  ? Math.max(100 - gapLeft, 2)
                  : Math.min(
                      Math.max(((fuel.max_gap_end_mi - fuel.max_gap_start_mi) / totalMi) * 100, 2),
                      100 - gapLeft,
                    );
                const wrapRight = isWrap
                  ? Math.min(Math.max((fuel.max_gap_end_mi / totalMi) * 100, 0), 100)
                  : 0;
                return (
                  <div class="safety-subsection">
                    <div class="detail-curviness-header">
                      <span class="detail-curviness-title">⛽ Fuel</span>
                      <span class={gapCls}>Max gap: {fuel.max_gap_mi.toFixed(1)} mi</span>
                    </div>
                    <div
                      class="fuel-strip"
                      role="img"
                      aria-label={`Fuel distribution along ${totalMi.toFixed(0)} mile route: ${fuel.stop_count} stops, longest stretch without fuel ${fuel.max_gap_mi.toFixed(1)} miles`}
                    >
                      <span
                        class={stripCls}
                        style={`left: ${gapLeft.toFixed(1)}%; width: ${gapWidth.toFixed(1)}%;`}
                      />
                      {isWrap && wrapRight > 0.5 && (
                        <span
                          class={stripCls}
                          style={`left: 0%; width: ${wrapRight.toFixed(1)}%;`}
                        />
                      )}
                      {fuel.stops.map((s) => {
                        const pct = Math.min(Math.max((s.mile / totalMi) * 100, 0), 100);
                        return (
                          <span
                            key={`${s.name}-${s.mile}`}
                            class="fuel-strip-pin"
                            style={`left: ${pct.toFixed(1)}%;`}
                            title={`${s.name} (mi ${s.mile.toFixed(1)})`}
                          />
                        );
                      })}
                    </div>
                    <div class="elevation-chart-axis">
                      <span>0 mi</span>
                      <span>{stopsLabel}</span>
                      <span>{totalMi.toFixed(0)} mi</span>
                    </div>
                    {fuel.stops.length > 0 && (
                      <details class="fuel-stops-disclosure">
                        <summary class="fuel-stops-summary">View {stopsLabel}</summary>
                        <ul class="fuel-stops-list">
                          {fuel.stops.map((s) => (
                            <li key={`${s.name}-${s.mile}`} class="fuel-stop-item">
                              <div class="fuel-stop-top">
                                <strong>{s.name}</strong>
                                <span class="fuel-stop-mile">
                                  mi {s.mile.toFixed(1)}
                                  {s.off_route_mi >= 0.05
                                    ? ` · ${s.off_route_mi.toFixed(2)} mi off route`
                                    : ''}
                                </span>
                              </div>
                              {s.address && <div class="fuel-stop-desc">{s.address}</div>}
                              {s.description && <div class="fuel-stop-desc">{s.description}</div>}
                              {s.note && <div class="fuel-stop-note">{s.note}</div>}
                              <div class="fuel-stop-links">
                                <a href={s.maps_url} target="_blank" rel="noopener noreferrer">
                                  Hours &amp; reviews in Google Maps ↗
                                </a>
                                {s.osm_id && (
                                  <>
                                    <span> · </span>
                                    <a
                                      href={`https://www.openstreetmap.org/${s.osm_id}`}
                                      target="_blank"
                                      rel="noopener noreferrer"
                                    >
                                      OSM ↗
                                    </a>
                                  </>
                                )}
                                {s.place_url && <a href={s.place_url}> · Place details</a>}
                              </div>
                            </li>
                          ))}
                        </ul>
                        <p class="safety-footnote">
                          OpenStreetMap (ODbL) · checked {fuel.updated_on}. Verify hours before
                          riding.
                        </p>
                      </details>
                    )}
                  </div>
                );
              })()}

              {detail.surface && detail.surface.unpaved_mi >= 0.1 && (
                <div class="safety-subsection safety-divider">
                  <div class="detail-curviness-header">
                    <span class="detail-curviness-title">⚠ Surface</span>
                    <span class="badge-safety is-warn">
                      {detail.surface.unpaved_mi.toFixed(1)} mi unpaved (
                      {detail.surface.unpaved_pct.toFixed(0)}%)
                    </span>
                  </div>
                  {detail.surface.unpaved_segments.length > 0 && (
                    <ul class="safety-mini-list">
                      {detail.surface.unpaved_segments.map((seg, idx) => (
                        <li key={idx}>
                          mi {seg.start_mi.toFixed(1)}–{seg.end_mi.toFixed(1)} (
                          {seg.length_mi.toFixed(1)} mi): {seg.road_name ?? 'Unpaved section'} —{' '}
                          {seg.surface}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              )}

              {detail.water_crossings && detail.water_crossings.count > 0 && (() => {
                const w = detail.water_crossings;
                const miles = w.crossings
                  .slice(0, 8)
                  .map((c) => `mi ${c.mile.toFixed(1)}`)
                  .join(', ');
                const extra = w.crossings.length > 8 ? ` +${w.crossings.length - 8} more` : '';
                return (
                  <div class="safety-subsection safety-divider">
                    <div class="detail-curviness-header">
                      <span class="detail-curviness-title">💧 Low-Water Crossings</span>
                      <span class="badge-safety is-water">
                        {w.count} crossing{w.count === 1 ? '' : 's'}
                      </span>
                    </div>
                    <p class="safety-water-note">
                      Mapped at {miles}
                      {extra}. Use caution or check Conditions after heavy rain.
                    </p>
                  </div>
                );
              })()}

              {detail.coverage &&
                (detail.coverage.no_service_mi >= 0.5 || detail.coverage.weak_signal_mi >= 1.0) && (
                  <div class="safety-subsection safety-divider">
                    <div class="detail-curviness-header">
                      <span class="detail-curviness-title">📵 Cell Coverage (FCC)</span>
                      <span
                        class={
                          detail.coverage.no_service_mi >= 5
                            ? 'badge-safety is-nocell'
                            : 'badge-safety is-ok'
                        }
                      >
                        {detail.coverage.no_service_mi >= 0.5
                          ? `${detail.coverage.no_service_mi.toFixed(1)} mi no signal (${detail.coverage.no_service_pct.toFixed(0)}%)`
                          : `${detail.coverage.weak_signal_mi.toFixed(1)} mi weak signal`}
                      </span>
                    </div>
                    <p class="safety-water-note">
                      {detail.coverage.longest_dead_zone_mi >= 0.5
                        ? `Longest stretch without 4G/5G: ${detail.coverage.longest_dead_zone_mi.toFixed(1)} mi. Weak/single-carrier: ${detail.coverage.weak_signal_mi.toFixed(1)} mi.`
                        : `Modeled outdoor-only or single-carrier signal: ${detail.coverage.weak_signal_mi.toFixed(1)} mi. Canyon terrain may reduce signal further.`}
                    </p>
                    <div class="fuel-stop-links">
                      {props.onToggleDeadZones && (
                        <>
                          <button
                            type="button"
                            class="btn-inline-map-layer"
                            onClick={() => props.onToggleDeadZones?.(!props.deadZonesVisible)}
                          >
                            {props.deadZonesVisible
                              ? 'Hide No Cell zones on map'
                              : 'Show No Cell zones on map'}
                          </button>
                          <span> · </span>
                        </>
                      )}
                      <a
                        href={detail.coverage.source_url}
                        target="_blank"
                        rel="noopener noreferrer"
                      >
                        Official FCC Broadband Map ↗
                      </a>
                      <span> · </span>
                      <a href="/sources/">All data sources</a>
                    </div>
                  </div>
                )}
            </section>
          )}

          {matchingAlerts.length > 0 && (
            <div class="detail-conditions-box" role="region" aria-label="Conditions along route">
              <div class="detail-conditions-header">
                <strong>
                  ⚠ {matchingAlerts.length}{' '}
                  {matchingAlerts.length === 1 ? 'road condition' : 'road conditions'} near this
                  route
                </strong>
              </div>
              <ul class="detail-conditions-list">
                {matchingAlerts.map((a) => {
                  const badge = alertBadgeInfo(a);
                  const fid = alertFocusId(a);
                  const limits =
                    !a.from && !a.to ? '' : !a.to ? a.from : `${a.from} → ${a.to}`;
                  const sourceLabel = displaySourceLabel(a);
                  const safeUrl = displaySourceUrl(a);
                  const datesText = displayDatesSuffix(a);
                  return (
                    <li key={fid} class="detail-condition-item">
                      <span class={badge.cls}>{badge.label}</span>
                      <span class="detail-condition-road">{a.road}</span>
                      <span
                        class={
                          isCuratedAlert(a)
                            ? 'source-type-badge is-curated'
                            : 'source-type-badge is-live'
                        }
                      >
                        {isCuratedAlert(a) ? 'Curated local' : 'Live TxDOT'}
                      </span>
                      {limits && <span class="detail-condition-limits"> ({limits})</span>}
                      {a.desc && <span class="detail-condition-desc"> — {a.desc}</span>}
                      {a.detour && <span class="detail-condition-detour"> · Detour in place</span>}
                      <span class="detail-condition-meta">
                        Source:{' '}
                        {safeUrl ? (
                          <a href={safeUrl} target="_blank" rel="noopener noreferrer">
                            {sourceLabel}
                          </a>
                        ) : (
                          <span>{sourceLabel}</span>
                        )}
                        {datesText && <span>{datesText}</span>}
                      </span>
                      {a.lat != null && a.lon != null && (
                        <button
                          type="button"
                          class="btn-focus-condition"
                          onClick={() => props.onFocusAlert(a.lat!, a.lon!, fid)}
                        >
                          Map →
                        </button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}

          {(detail.via || (detail.waypoints && detail.waypoints.length > 0)) && (
            <div class="detail-itinerary">
              <h3 class="detail-section-title">Route Itinerary</h3>
              {detail.via && (
                <div class="detail-stat detail-via">
                  <strong>Via: </strong>
                  <span>{detail.via}</span>
                </div>
              )}
              {detail.waypoints && detail.waypoints.length > 0 && (
                <div class="detail-stat detail-waypoints">
                  <strong>Waypoints: </strong>
                  <span>{detail.waypoints.join(' → ')}</span>
                </div>
              )}
            </div>
          )}

          {(detail.navigation_links.length > 0 ||
            (detail.key.kind === 'place' && detail.coordinates)) && (
            <div
              class={
                detail.key.kind === 'place'
                  ? 'detail-nav-links place-actions'
                  : 'detail-nav-links'
              }
            >
              <span class="nav-links-label">
                <strong>Navigation:</strong>
              </span>
              {detail.key.kind === 'place' && (
                <>
                  {detail.coordinates && (
                    <a
                      href={placeGoogleMapsUrl(detail.title, detail.address, detail.coordinates)}
                      target="_blank"
                      rel="noopener noreferrer"
                      class="detail-link detail-place-maps-link"
                      aria-label="Open in Google Maps"
                      onClick={() => trackMapsClick('place', detail.key.id)}
                    >
                      <svg
                        width="16"
                        height="16"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.8"
                        aria-hidden="true"
                      >
                        <path d="M14 3h7v7M21 3l-9 9M10 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5" />
                      </svg>
                      Google Maps
                    </a>
                  )}
                  {detail.photos_url && (
                    <a
                      href={detail.photos_url}
                      target="_blank"
                      rel="noopener noreferrer"
                      class="detail-link detail-place-photos-link"
                      aria-label="View photos on Google Images"
                    >
                      Photos ↗
                    </a>
                  )}
                </>
              )}
              {detail.navigation_links.map((lnk) => {
                const isStart = lnk.mode === 'start';
                const isPlace = detail.key.kind === 'place';
                const linkLabel = isStart ? 'Directions to start' : lnk.label;
                return (
                  <div
                    key={`${lnk.mode}-${lnk.url}`}
                    class={isStart ? 'nav-start-block' : 'nav-link-block'}
                  >
                    <div class="nav-link-action-row">
                      <a
                        href={lnk.url}
                        target="_blank"
                        rel="noopener"
                        class="detail-link detail-maps-link"
                        aria-label={linkLabel}
                        onClick={() => trackMapsClick(detail.key.kind, detail.key.id)}
                      >
                        {isPlace && (
                          <svg
                            width="16"
                            height="16"
                            viewBox="0 0 24 24"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.8"
                            aria-hidden="true"
                          >
                            <path d="m12 3 9 18-9-4-9 4 9-18Z" />
                          </svg>
                        )}
                        {isPlace ? 'Get directions' : linkLabel}
                      </a>
                      {isStart &&
                        (detail.start_label ? (
                          <span class="nav-start-place">Starts at: {detail.start_label}</span>
                        ) : (
                          <span class="nav-start-note">
                            Opens directions to the route's starting coordinate.
                          </span>
                        ))}
                    </div>
                    {isStart && (
                      <p class="nav-start-explainer">
                        This gets you to the start; it does not follow the full ride.
                      </p>
                    )}
                  </div>
                );
              })}
              {detail.key.kind === 'route' && (
                <p class="nav-route-note">
                  Google Maps calculates the route, so it may differ from the ride shown here.
                </p>
              )}
            </div>
          )}

          <div class="detail-action-links">
            {detail.key.kind === 'route' && (
              <a
                href={`/routes/${detail.key.id}/`}
                class="detail-link detail-page-link detail-link-secondary"
              >
                Full route page ↗
              </a>
            )}
            {detail.key.kind === 'place' && (
              <a
                href={`/places/${detail.key.id}/`}
                class="detail-link detail-page-link detail-link-secondary"
              >
                Full place page ↗
              </a>
            )}
            {detail.key.kind === 'road' && (
              <a
                href={`/roads/${detail.key.id}/`}
                target="_blank"
                rel="noopener"
                class="detail-link detail-page-link detail-link-secondary"
              >
                View Full Page ↗
              </a>
            )}
          </div>

          {detail.geometry_url && (
            <details class="detail-advanced-exports">
              <summary>Raw map data (GeoJSON)</summary>
              <p class="gpx-format-cue">
                Developer format for GIS tools and web maps. Most GPS devices and phone apps use
                GPX above.
              </p>
              <a
                href={detail.geometry_url}
                download=""
                class="detail-link detail-geojson-download detail-link-secondary"
              >
                Download GeoJSON
              </a>
            </details>
          )}

          {detail.key.kind === 'route' && (
            <details class="jargon-glossary">
              <summary>What these terms mean</summary>
              <dl>
                {Object.entries(JARGON_DEFINITIONS).map(([term, def]) => (
                  <div key={term} class="glossary-row">
                    <dt>{term}</dt>
                    <dd>{def}</dd>
                  </div>
                ))}
              </dl>
            </details>
          )}

          {detail.key.kind === 'place' &&
            detail.nearby_routes &&
            detail.nearby_routes.length > 0 && (
              <section class="detail-nearby">
                <h3 class="section-title">Routes passing this stop</h3>
                <ul class="nearby-list">
                  {detail.nearby_routes.map((rt) => (
                    <li key={`${rt.key.kind}:${rt.key.id}`} class="nearby-item">
                      <a href={`/map/?kind=route&id=${rt.key.id}`} class="nearby-select-btn">
                        <strong class="nearby-title">{stripMarkdownInline(rt.title)}</strong>
                        <span class="nearby-dist">
                          {' '}
                          ({rt.relation_label} · {rt.distance_label})
                        </span>
                      </a>
                    </li>
                  ))}
                </ul>
              </section>
            )}

          {detail.key.kind !== 'place' && detail.body_html.trim() && (
            <div class="detail-body" dangerouslySetInnerHTML={{ __html: detail.body_html }} />
          )}

          {detail.author_note && (
            <section class="detail-notes">
              <h3 class="section-title">Ride notes</h3>
              {(detail.author_note.visit_status === 'visited' ||
                detail.author_note.recommendation ||
                detail.author_note.visited_on) && (
                <div class="note-meta">
                  {detail.author_note.visit_status === 'visited' && (
                    <p>
                      <strong>Visit status: </strong>
                      Visited
                    </p>
                  )}
                  {detail.author_note.recommendation && (
                    <p>
                      <strong>Recommendation: </strong>
                      {capitalizeFirst(detail.author_note.recommendation)}
                    </p>
                  )}
                  {detail.author_note.visited_on && (
                    <p>
                      <strong>Visited on: </strong>
                      {detail.author_note.visited_on}
                    </p>
                  )}
                </div>
              )}
              <p class="author-note-text">{detail.author_note.text.replace(/\*\*/g, '')}</p>
            </section>
          )}

          {detail.photos && detail.photos.length > 0 && (
            <section class="detail-photos">
              <h3 class="section-title">Photos</h3>
              <div class="detail-photo-gallery">
                {detail.photos.map((p, idx) => {
                  const imgUrl =
                    p.variants[p.variants.length - 1]?.url ?? p.variants[0]?.url ?? '';
                  return (
                    <figure key={idx} class="detail-photo-card">
                      <img src={imgUrl} alt={p.alt} loading="lazy" class="detail-photo-img" />
                      {(p.credit || p.rights) && (
                        <figcaption class="photo-caption">
                          {p.credit} ({p.rights})
                        </figcaption>
                      )}
                    </figure>
                  );
                })}
              </div>
            </section>
          )}

          {detail.stops && detail.stops.length > 0 && (
            <section class="detail-stops">
              <h3 class="section-title">Route stops</h3>
              <ul class="stops-list">
                {detail.stops.map((stop) => (
                  <li key={`${stop.key.kind}:${stop.key.id}`} class="stop-item">
                    <button
                      type="button"
                      class="stop-select-btn"
                      onClick={() => props.onSelectPlace(stop.key)}
                    >
                      <strong class="stop-title">{stop.title}</strong>
                      {stop.note && <span class="stop-note">{stop.note}</span>}
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}

          {detail.nearby_places && detail.nearby_places.length > 0 && (
            <section class="detail-nearby">
              <h3 class="section-title">Near this route</h3>
              <ul class="nearby-list">
                {detail.nearby_places.map((place) => (
                  <li key={`${place.key.kind}:${place.key.id}`} class="nearby-item">
                    <button
                      type="button"
                      class="nearby-select-btn"
                      onClick={() => props.onSelectPlace(place.key)}
                    >
                      <strong class="nearby-title">{place.title}</strong>
                      <span class="nearby-dist">
                        {' '}
                        ({(place.distance_m / 1609.344).toFixed(1)} mi)
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}

          {detail.related && detail.related.length > 0 && (
            <section class="detail-related">
              <h3 class="section-title">Related</h3>
              <ul class="related-list">
                {detail.related.map((rel) => (
                  <li key={`${rel.key.kind}:${rel.key.id}`} class="related-item">
                    <button
                      type="button"
                      class="related-select-btn"
                      onClick={() => props.onSelectPlace(rel.key)}
                    >
                      {rel.title}
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </article>
  );
}
