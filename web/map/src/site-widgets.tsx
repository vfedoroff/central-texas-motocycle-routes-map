import { render } from 'preact';
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import {
  trackFilterApply,
  trackGpxDownload,
  trackOpenMapClick,
  trackSearchEmpty,
} from './adapters';
import { SearchBox } from './components/SearchBox';
import {
  AccountHeaderControl,
  EngagementActionBar,
  EngagementCardBadge,
  QuickCheckinButton,
  QuickLikeButton,
} from './engagement/components';
import { getEngagementSnapshot, initEngagement, openReportDialog } from './engagement/store';
import type { EntityKind } from './engagement/types';
import {
  countRouteOptions,
  filterPlaces,
  filterRoutes,
  normalizePlaceTown,
  summaryDistanceMi,
} from './filters';
import {
  isValidZipFormat,
  loadTexasZipTable,
  lookupZipInTable,
  requestBrowserLocation,
} from './nearMe';
import { formatRideTime, placeCategoryLabel, stripMarkdownInline } from './text';
import type { CatalogSummary, Coordinate } from './types';
import {
  type DistanceBucket,
  RADIUS_OPTIONS_MI,
  type RadiusMi,
  type RideCharacter,
  type SurfaceFilter,
  buildMapHref,
  parseMapUrlState,
  serializeMapUrlParams,
} from './urlState';

function initMobileMenu() {
  const toggle = document.getElementById('btn-mobile-menu');
  const drawer = document.getElementById('mobile-nav-drawer');
  if (!toggle || !drawer) return;
  const close = () => {
    drawer.hidden = true;
    toggle.setAttribute('aria-expanded', 'false');
  };
  toggle.addEventListener('click', () => {
    const isOpen = !drawer.hidden;
    drawer.hidden = isOpen;
    toggle.setAttribute('aria-expanded', isOpen ? 'false' : 'true');
  });
  drawer.addEventListener('click', (e) => {
    if (e.target === drawer) close();
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !drawer.hidden) close();
  });
}

function HeroNearMeBar() {
  const [zip, setZip] = useState('');
  const [radius, setRadius] = useState<RadiusMi>(50);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const handleZip = async (raw?: string) => {
    const target = (raw ?? zip).trim();
    if (!isValidZipFormat(target)) {
      setStatus('Enter a 5-digit Texas ZIP code (for example, 78701).');
      return;
    }
    setBusy(true);
    setStatus(null);
    try {
      const table = await loadTexasZipTable();
      const res = lookupZipInTable(target, table);
      if (!res.ok) {
        setStatus(res.message);
        setBusy(false);
        return;
      }
      window.location.href = buildMapHref({ zip: res.zip, radiusMi: radius });
    } catch {
      setStatus('Could not load the offline ZIP table right now. Open the interactive map instead.');
      setBusy(false);
    }
  };

  const handleLocate = async () => {
    setBusy(true);
    setStatus(null);
    const res = await requestBrowserLocation();
    if ('error' in res) {
      setStatus(res.error);
      setBusy(false);
      return;
    }
    window.location.href = buildMapHref({ near: res.coords, radiusMi: radius });
  };

  useEffect(() => {
    if (/^\d{5}$/.test(zip.trim())) {
      setStatus(null);
    }
  }, [zip]);

  return (
    <div class="hero-near-me">
      <div class="hero-near-me-row">
        <button
          type="button"
          class="btn btn-secondary btn-near-me-hero"
          disabled={busy}
          onClick={handleLocate}
        >
          Near me
        </button>
        <form
          class="hero-zip-form"
          onSubmit={(e) => {
            e.preventDefault();
            handleZip();
          }}
        >
          <label for="hero-zip-input" class="sr-only">
            Texas ZIP code
          </label>
          <input
            id="hero-zip-input"
            type="text"
            inputMode="numeric"
            maxLength={5}
            pattern="\d{5}"
            class="hero-zip-input"
            placeholder="TX ZIP (e.g. 78701)"
            value={zip}
            onInput={(e) => setZip((e.currentTarget as HTMLInputElement).value)}
          />
          <label for="hero-radius-select" class="sr-only">
            Radius
          </label>
          <select
            id="hero-radius-select"
            class="hero-radius-select"
            value={radius}
            onChange={(e) =>
              setRadius(Number((e.currentTarget as HTMLSelectElement).value) as RadiusMi)
            }
          >
            {RADIUS_OPTIONS_MI.map((r) => (
              <option key={r} value={r}>
                Within {r} mi
              </option>
            ))}
          </select>
          <button type="submit" class="btn btn-primary" disabled={busy}>
            Find rides
          </button>
        </form>
      </div>
      {status && (
        <p class="hero-near-me-status" role="status">
          {status}{' '}
          <a href="/map/" class="link-inline">
            Open the Central Texas map
          </a>
        </p>
      )}
    </div>
  );
}

interface DirRouteItem extends CatalogSummary {
  card_image_url?: string;
  jpg_image_url?: string;
  via_short?: string;
  gpx_url?: string;
  route_type_label?: string;
}

function RoutesDirectoryWidget({ initialRoutes }: { initialRoutes: DirRouteItem[] }) {
  const initial = useMemo(() => parseMapUrlState(window.location.search), []);
  const [query, setQuery] = useState(initial.query);
  const [zipInput, setZipInput] = useState(initial.zip ?? '');
  const [activeZip, setActiveZip] = useState<string | null>(initial.zip);
  const [origin, setOrigin] = useState<Coordinate | null>(initial.near);
  const [radiusMi, setRadiusMi] = useState<RadiusMi>(initial.radiusMi ?? 50);
  const [distBucket, setDistBucket] = useState<DistanceBucket | null>(initial.distBucket);
  const [characters, setCharacters] = useState<RideCharacter[]>(initial.characters);
  const [surface, setSurface] = useState<SurfaceFilter | null>(initial.surface);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [sheetOpen, setSheetOpen] = useState(false);

  useEffect(() => {
    if (initial.zip && !origin) {
      loadTexasZipTable()
        .then((table) => {
          const res = lookupZipInTable(initial.zip!, table);
          if (res.ok) setOrigin(res.coords);
          else setStatusMsg(res.message);
        })
        .catch(() => {});
    }
  }, []);

  useEffect(() => {
    const params = serializeMapUrlParams({
      query,
      zip: activeZip,
      near: !activeZip ? origin : null,
      radiusMi: origin ? radiusMi : null,
      distBucket,
      characters,
      surface,
    });
    const qs = params.toString();
    const nextUrl = `${window.location.pathname}${qs ? `?${qs}` : ''}`;
    window.history.replaceState(null, '', nextUrl);
    const mapCta = document.getElementById('routes-open-map-cta') as HTMLAnchorElement | null;
    if (mapCta) {
      mapCta.href = buildMapHref({
        tab: 'routes',
        query,
        zip: activeZip,
        near: !activeZip ? origin : null,
        radiusMi: origin ? radiusMi : null,
        distBucket,
        characters,
        surface,
      });
    }
  }, [query, activeZip, origin, radiusMi, distBucket, characters, surface]);

  const criteria = useMemo(
    () => ({
      query,
      distBucket,
      characters,
      surface,
      origin,
      radiusMi: origin ? radiusMi : null,
    }),
    [query, distBucket, characters, surface, origin, radiusMi],
  );

  const filtered = useMemo(
    () => filterRoutes(initialRoutes, criteria) as DirRouteItem[],
    [initialRoutes, criteria],
  );
  const counts = useMemo(
    () => countRouteOptions(initialRoutes, criteria),
    [initialRoutes, criteria],
  );
  const lastEmptyQueryRef = useRef<string | null>(null);

  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed || filtered.length > 0) {
      lastEmptyQueryRef.current = null;
      return;
    }
    if (lastEmptyQueryRef.current === trimmed) return;
    const timer = window.setTimeout(() => {
      lastEmptyQueryRef.current = trimmed;
      trackSearchEmpty();
    }, 300);
    return () => window.clearTimeout(timer);
  }, [query, filtered.length]);

  const handleZip = async (raw?: string) => {
    const z = (raw ?? zipInput).trim();
    if (!isValidZipFormat(z)) {
      setStatusMsg('Enter a 5-digit Texas ZIP code (for example, 78701).');
      return;
    }
    try {
      const table = await loadTexasZipTable();
      const res = lookupZipInTable(z, table);
      if (!res.ok) {
        setStatusMsg(res.message);
        return;
      }
      setStatusMsg(null);
      setActiveZip(res.zip);
      setOrigin(res.coords);
    } catch {
      setStatusMsg('Could not load the offline ZIP table right now.');
    }
  };

  const handleLocate = async () => {
    const res = await requestBrowserLocation();
    if ('error' in res) {
      setStatusMsg(res.error);
      return;
    }
    setStatusMsg(null);
    setActiveZip(null);
    setOrigin(res.coords);
  };

  const clearAll = () => {
    setQuery('');
    setZipInput('');
    setActiveZip(null);
    setOrigin(null);
    setRadiusMi(50);
    setDistBucket(null);
    setCharacters([]);
    setSurface(null);
    setStatusMsg(null);
  };

  const hasFilters = Boolean(
    query.trim() || origin || distBucket || characters.length > 0 || surface,
  );

  return (
    <div>
      <div class="dir-toolbar">
        <div class="dir-search-row">
          <input
            type="search"
            class="directory-search-input"
            placeholder="Search rides by name, road (1431, RM 337), or enter a TX ZIP…"
            value={query}
            onInput={(e) => {
              const v = (e.currentTarget as HTMLInputElement).value;
              if (/^\d{5}$/.test(v.trim())) {
                setZipInput(v.trim());
                setQuery('');
                handleZip(v.trim());
              } else {
                setQuery(v);
              }
            }}
          />
          <button
            type="button"
            class="btn btn-secondary dir-mobile-filters-btn"
            onClick={() => setSheetOpen((v) => !v)}
          >
            Filters{hasFilters ? ' •' : ''}
          </button>
          <span class="directory-count" aria-live="polite">
            Showing {filtered.length} of {initialRoutes.length}
          </span>
        </div>

        <div class={sheetOpen ? 'dir-filters-panel is-open' : 'dir-filters-panel'}>
          <div class="dir-near-row">
            <button type="button" class="btn btn-secondary" onClick={handleLocate}>
              Near me
            </button>
            <form
              class="hero-zip-form"
              onSubmit={(e) => {
                e.preventDefault();
                handleZip();
              }}
            >
              <input
                type="text"
                inputMode="numeric"
                maxLength={5}
                class="hero-zip-input"
                placeholder="TX ZIP (e.g. 78701)"
                value={zipInput}
                onInput={(e) => setZipInput((e.currentTarget as HTMLInputElement).value)}
              />
              <select
                class="hero-radius-select"
                value={radiusMi}
                onChange={(e) =>
                  setRadiusMi(Number((e.currentTarget as HTMLSelectElement).value) as RadiusMi)
                }
              >
                {RADIUS_OPTIONS_MI.map((r) => (
                  <option key={r} value={r}>
                    {r} mi
                  </option>
                ))}
              </select>
              <button type="submit" class="btn btn-secondary">
                Go
              </button>
            </form>
          </div>
          {statusMsg && (
            <p class="hero-near-me-status" role="status">
              {statusMsg} <a href="/map/">Explore the Central Texas map</a>
            </p>
          )}

          <div class="dir-filter-groups">
            <div class="filter-tabs" role="group" aria-label="Distance">
              {counts.distOptions.map((opt) => {
                const active = distBucket === opt.value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={opt.disabled && !active}
                    class={active ? 'filter-tab is-active' : 'filter-tab'}
                    onClick={() => {
                      if (!active) trackFilterApply(`distance:${opt.value}`);
                      setDistBucket(active ? null : opt.value);
                    }}
                  >
                    {opt.label} ({opt.count})
                  </button>
                );
              })}
            </div>
            <div class="filter-tabs" role="group" aria-label="Ride character">
              {counts.charOptions.map((opt) => {
                const active = characters.includes(opt.value);
                return (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={opt.disabled && !active}
                    class={active ? 'filter-tab is-active' : 'filter-tab'}
                    onClick={() => {
                      if (!active) trackFilterApply(`character:${opt.value}`);
                      setCharacters(
                        active
                          ? characters.filter((c) => c !== opt.value)
                          : [...characters, opt.value],
                      );
                    }}
                  >
                    {opt.label} ({opt.count})
                  </button>
                );
              })}
            </div>
            <div class="filter-tabs" role="group" aria-label="Surface">
              {counts.surfaceOptions.map((opt) => {
                const active = surface === opt.value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={opt.disabled && !active}
                    class={active ? 'filter-tab is-active' : 'filter-tab'}
                    onClick={() => {
                      if (!active) trackFilterApply(`surface:${opt.value}`);
                      setSurface(active ? null : opt.value);
                    }}
                  >
                    {opt.label} ({opt.count})
                  </button>
                );
              })}
            </div>
          </div>

          {hasFilters && (
            <div class="dir-active-chips">
              {origin && (
                <button
                  type="button"
                  class="chip-active-category"
                  onClick={() => {
                    setOrigin(null);
                    setActiveZip(null);
                  }}
                >
                  {activeZip ? `ZIP ${activeZip}` : 'Near me'} ({radiusMi} mi) ✕
                </button>
              )}
              {distBucket && (
                <button
                  type="button"
                  class="chip-active-category"
                  onClick={() => setDistBucket(null)}
                >
                  {counts.distOptions.find((o) => o.value === distBucket)?.label} ✕
                </button>
              )}
              {characters.map((ch) => (
                <button
                  key={ch}
                  type="button"
                  class="chip-active-category"
                  onClick={() => setCharacters(characters.filter((c) => c !== ch))}
                >
                  {counts.charOptions.find((o) => o.value === ch)?.label} ✕
                </button>
              ))}
              {surface && (
                <button
                  type="button"
                  class="chip-active-category"
                  onClick={() => setSurface(null)}
                >
                  {surface === 'dirt' ? 'Dirt' : 'Paved'} ✕
                </button>
              )}
              <button type="button" class="chip-clear-all" onClick={clearAll}>
                Clear all
              </button>
            </div>
          )}
        </div>
      </div>

      {filtered.length === 0 ? (
        <div class="empty-state">
          <p>
            {origin && activeZip
              ? `No rides found within ${radiusMi} miles of ZIP ${activeZip}.`
              : 'No rides match your current filters.'}
          </p>
          <div class="hero-actions" style="justify-content: center; margin-top: 12px;">
            {origin && radiusMi < 100 && (
              <button
                type="button"
                class="btn btn-primary"
                onClick={() => setRadiusMi(100)}
              >
                Widen to 100 mi
              </button>
            )}
            <button type="button" class="btn btn-secondary" onClick={clearAll}>
              Clear filters
            </button>
            <a href="/map/" class="btn btn-text">
              Open interactive map &rarr;
            </a>
          </div>
        </div>
      ) : (
        <div class="featured-grid routes-directory-grid">
          {filtered.map((route) => {
            const distFromOrigin = origin ? summaryDistanceMi(route, origin) : null;
            const rideTime = formatRideTime(route.estimated_ride_time_min);
            return (
              <article key={route.key.id} class="route-card">
                <a href={route.page_url ?? `/routes/${route.key.id}/`} class="route-card-link">
                  {route.card_image_url && (
                    <div class="route-card-media">
                      <img
                        src={route.card_image_url}
                        alt={`${stripMarkdownInline(route.title)} route map preview`}
                        class="route-card-img"
                        loading="lazy"
                        decoding="async"
                        width="640"
                        height="336"
                      />
                      <span class="route-card-badge">
                        <span
                          class="route-color-dot"
                          style={`background-color: ${route.color ?? '#2563eb'};`}
                        />
                        {route.distance_mi?.toFixed(1)} mi
                        {rideTime ? ` · ${rideTime}` : ''}
                      </span>
                    </div>
                  )}
                  <div class="route-card-body">
                    <div class="route-card-meta">
                      <span>{route.category}</span>
                      {distFromOrigin !== null && (
                        <span class="badge badge-distance-away">
                          {distFromOrigin.toFixed(1)} mi away
                        </span>
                      )}
                    </div>
                    <h2 class="route-card-title">{stripMarkdownInline(route.title)}</h2>
                    <p class="route-card-summary">{route.summary}</p>
                    {route.start_label && (
                      <p class="route-card-via">Starts at {route.start_label}</p>
                    )}
                  </div>
                </a>
                <div class="route-card-actions">
                  <a
                    href={`/map/?kind=route&id=${route.key.id}`}
                    class="btn btn-text"
                    onClick={() => trackOpenMapClick('route', route.key.id)}
                  >
                    Open on map
                  </a>
                  {route.gpx_url && (
                    <a
                      href={route.gpx_url}
                      download=""
                      class="btn btn-text"
                      onClick={() => trackGpxDownload(route.key.id)}
                    >
                      Download GPX
                    </a>
                  )}
                  <span class="card-quick-actions">
                    <QuickLikeButton
                      kind="route"
                      id={route.key.id}
                      title={stripMarkdownInline(route.title)}
                    />
                    <QuickCheckinButton
                      kind="route"
                      id={route.key.id}
                      title={stripMarkdownInline(route.title)}
                    />
                  </span>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}

interface DirPlaceItem extends CatalogSummary {
  thumb_url?: string;
}

function PlacesDirectoryWidget({ initialPlaces }: { initialPlaces: DirPlaceItem[] }) {
  const initial = useMemo(() => parseMapUrlState(window.location.search), []);
  const [query, setQuery] = useState(initial.query);
  const [zipInput, setZipInput] = useState(initial.zip ?? '');
  const [activeZip, setActiveZip] = useState<string | null>(initial.zip);
  const [origin, setOrigin] = useState<Coordinate | null>(initial.near);
  const [radiusMi, setRadiusMi] = useState<RadiusMi>(initial.radiusMi ?? 50);
  const [cats, setCats] = useState<string[]>(initial.placeCategories);
  const [town, setTown] = useState<string | null>(initial.town);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [page, setPage] = useState(1);
  const PAGE_SIZE = 24;

  useEffect(() => {
    if (initial.zip && !origin) {
      loadTexasZipTable()
        .then((table) => {
          const res = lookupZipInTable(initial.zip!, table);
          if (res.ok) setOrigin(res.coords);
          else setStatusMsg(res.message);
        })
        .catch(() => {});
    }
  }, []);

  useEffect(() => {
    setPage(1);
    const params = serializeMapUrlParams({
      tab: 'places',
      query,
      zip: activeZip,
      near: !activeZip ? origin : null,
      radiusMi: origin ? radiusMi : null,
      placeCategories: cats,
      town,
    });
    const qs = params.toString();
    window.history.replaceState(null, '', `${window.location.pathname}${qs ? `?${qs}` : ''}`);
    const mapCta = document.getElementById('places-open-map-cta') as HTMLAnchorElement | null;
    if (mapCta) {
      mapCta.href = buildMapHref({
        tab: 'places',
        query,
        zip: activeZip,
        near: !activeZip ? origin : null,
        radiusMi: origin ? radiusMi : null,
        placeCategories: cats,
        town,
      });
    }
  }, [query, activeZip, origin, radiusMi, cats, town]);

  const catOptions = useMemo(() => {
    const all = Array.from(
      new Set(
        initialPlaces
          .map((p) => (p.place_category ?? '').toLowerCase())
          .filter(Boolean),
      ),
    ).sort();
    return all.map((c) => {
      const count = filterPlaces(initialPlaces, {
        query,
        placeCategories: [c],
        town,
        origin,
        radiusMi: origin ? radiusMi : null,
      }).length;
      return { value: c, label: placeCategoryLabel(c), count, disabled: count === 0 };
    });
  }, [initialPlaces, query, town, origin, radiusMi]);

  const townOptions = useMemo(() => {
    const set = new Set<string>();
    for (const p of initialPlaces) {
      const t = p.town ?? normalizePlaceTown(p.address);
      if (t) set.add(t);
    }
    return Array.from(set)
      .sort((a, b) => a.localeCompare(b))
      .map((t) => {
        const count = filterPlaces(initialPlaces, {
          query,
          placeCategories: cats,
          town: t,
          origin,
          radiusMi: origin ? radiusMi : null,
        }).length;
        return { value: t, label: t, count, disabled: count === 0 };
      });
  }, [initialPlaces, query, cats, origin, radiusMi]);

  const filtered = useMemo(
    () =>
      filterPlaces(initialPlaces, {
        query,
        placeCategories: cats,
        town,
        origin,
        radiusMi: origin ? radiusMi : null,
      }) as DirPlaceItem[],
    [initialPlaces, query, cats, town, origin, radiusMi],
  );

  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const slice = filtered.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);
  const lastEmptyQueryRef = useRef<string | null>(null);

  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed || filtered.length > 0) {
      lastEmptyQueryRef.current = null;
      return;
    }
    if (lastEmptyQueryRef.current === trimmed) return;
    const timer = window.setTimeout(() => {
      lastEmptyQueryRef.current = trimmed;
      trackSearchEmpty();
    }, 300);
    return () => window.clearTimeout(timer);
  }, [query, filtered.length]);

  const handleZip = async (raw?: string) => {
    const z = (raw ?? zipInput).trim();
    if (!isValidZipFormat(z)) {
      setStatusMsg('Enter a 5-digit Texas ZIP code (for example, 78701).');
      return;
    }
    try {
      const table = await loadTexasZipTable();
      const res = lookupZipInTable(z, table);
      if (!res.ok) {
        setStatusMsg(res.message);
        return;
      }
      setStatusMsg(null);
      setActiveZip(res.zip);
      setOrigin(res.coords);
    } catch {
      setStatusMsg('Could not load the offline ZIP table right now.');
    }
  };

  const handleLocate = async () => {
    const res = await requestBrowserLocation();
    if ('error' in res) {
      setStatusMsg(res.error);
      return;
    }
    setStatusMsg(null);
    setActiveZip(null);
    setOrigin(res.coords);
  };

  const clearAll = () => {
    setQuery('');
    setZipInput('');
    setActiveZip(null);
    setOrigin(null);
    setRadiusMi(50);
    setCats([]);
    setTown(null);
    setStatusMsg(null);
  };

  const hasFilters = Boolean(query.trim() || origin || cats.length > 0 || town);

  return (
    <div>
      <div class="dir-toolbar">
        <div class="dir-search-row">
          <input
            type="search"
            class="directory-search-input"
            placeholder={`Search all ${initialPlaces.length} stops by name, town, or TX ZIP…`}
            value={query}
            onInput={(e) => {
              const v = (e.currentTarget as HTMLInputElement).value;
              if (/^\d{5}$/.test(v.trim())) {
                setZipInput(v.trim());
                setQuery('');
                handleZip(v.trim());
              } else {
                setQuery(v);
              }
            }}
          />
          <span class="directory-count" aria-live="polite">
            {filtered.length} stops · Page {page} of {totalPages}
          </span>
        </div>

        <div class="dir-near-row">
          <button type="button" class="btn btn-secondary" onClick={handleLocate}>
            Near me
          </button>
          <form
            class="hero-zip-form"
            onSubmit={(e) => {
              e.preventDefault();
              handleZip();
            }}
          >
            <input
              type="text"
              inputMode="numeric"
              maxLength={5}
              class="hero-zip-input"
              placeholder="TX ZIP (e.g. 78701)"
              value={zipInput}
              onInput={(e) => setZipInput((e.currentTarget as HTMLInputElement).value)}
            />
            <select
              class="hero-radius-select"
              value={radiusMi}
              onChange={(e) =>
                setRadiusMi(Number((e.currentTarget as HTMLSelectElement).value) as RadiusMi)
              }
            >
              {RADIUS_OPTIONS_MI.map((r) => (
                <option key={r} value={r}>
                  {r} mi
                </option>
              ))}
            </select>
            <button type="submit" class="btn btn-secondary">
              Go
            </button>
          </form>
          <select
            class="directory-select"
            aria-label="Filter by town"
            value={town ?? ''}
            onChange={(e) => {
              const val = (e.currentTarget as HTMLSelectElement).value || null;
              if (val) trackFilterApply(`town:${val}`);
              setTown(val);
            }}
          >
            <option value="">All towns</option>
            {townOptions.map((opt) => (
              <option key={opt.value} value={opt.value} disabled={opt.disabled && town !== opt.value}>
                {opt.label} ({opt.count})
              </option>
            ))}
          </select>
        </div>
        {statusMsg && (
          <p class="hero-near-me-status" role="status">
            {statusMsg} <a href="/map/?tab=places">Explore stops on the map</a>
          </p>
        )}

        <div class="filter-tabs" role="group" aria-label="Filter stops by category">
          {catOptions.map((opt) => {
            const active = cats.includes(opt.value);
            return (
              <button
                key={opt.value}
                type="button"
                disabled={opt.disabled && !active}
                class={active ? 'filter-tab is-active' : 'filter-tab'}
                onClick={() => {
                  if (!active) trackFilterApply(`place_category:${opt.value}`);
                  setCats(active ? cats.filter((c) => c !== opt.value) : [...cats, opt.value]);
                }}
              >
                {opt.label} ({opt.count})
              </button>
            );
          })}
        </div>

        {hasFilters && (
          <div class="dir-active-chips">
            {origin && (
              <button
                type="button"
                class="chip-active-category"
                onClick={() => {
                  setOrigin(null);
                  setActiveZip(null);
                }}
              >
                {activeZip ? `ZIP ${activeZip}` : 'Near me'} ({radiusMi} mi) ✕
              </button>
            )}
            {town && (
              <button type="button" class="chip-active-category" onClick={() => setTown(null)}>
                {town} ✕
              </button>
            )}
            {cats.map((c) => (
              <button
                key={c}
                type="button"
                class="chip-active-category"
                onClick={() => setCats(cats.filter((x) => x !== c))}
              >
                {placeCategoryLabel(c)} ✕
              </button>
            ))}
            <button type="button" class="chip-clear-all" onClick={clearAll}>
              Clear all
            </button>
          </div>
        )}
      </div>

      {slice.length === 0 ? (
        <div class="empty-state">
          <p>
            {origin && activeZip
              ? `No stops found within ${radiusMi} miles of ZIP ${activeZip}.`
              : 'No stops match your current filters.'}
          </p>
          <div class="hero-actions" style="justify-content: center; margin-top: 12px;">
            {origin && radiusMi < 100 && (
              <button type="button" class="btn btn-primary" onClick={() => setRadiusMi(100)}>
                Widen to 100 mi
              </button>
            )}
            <button type="button" class="btn btn-secondary" onClick={clearAll}>
              Clear filters
            </button>
            <a href="/map/?tab=places" class="btn btn-text">
              Open stops on map &rarr;
            </a>
          </div>
        </div>
      ) : (
        <div class="places-grid">
          {slice.map((place) => {
            const distFromOrigin = origin ? summaryDistanceMi(place, origin) : null;
            return (
              <article key={place.key.id} class="place-card">
                <a href={place.page_url ?? `/places/${place.key.id}/`} class="place-card-link">
                  {place.thumb_url && (
                    <div class="place-card-media">
                      <img
                        src={place.thumb_url}
                        alt={`${stripMarkdownInline(place.title)} map preview`}
                        class="place-card-img"
                        loading="lazy"
                        decoding="async"
                        width="640"
                        height="336"
                      />
                    </div>
                  )}
                  <div class="place-card-body">
                    <span class="place-card-category">
                      {placeCategoryLabel(place.place_category)}
                      {distFromOrigin !== null ? ` · ${distFromOrigin.toFixed(1)} mi away` : ''}
                    </span>
                    <h2 class="place-card-title">{stripMarkdownInline(place.title)}</h2>
                    {place.town && <p class="place-card-town">{place.town}</p>}
                    <p class="place-card-why">{place.summary}</p>
                  </div>
                </a>
                <div class="route-card-actions">
                  <a
                    href={`/map/?kind=place&id=${place.key.id}`}
                    class="btn btn-text"
                    onClick={() => trackOpenMapClick('place', place.key.id)}
                  >
                    Open on map
                  </a>
                  <span class="card-quick-actions">
                    <QuickLikeButton
                      kind="place"
                      id={place.key.id}
                      title={stripMarkdownInline(place.title)}
                    />
                    <QuickCheckinButton
                      kind="place"
                      id={place.key.id}
                      title={stripMarkdownInline(place.title)}
                    />
                  </span>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {totalPages > 1 && (
        <nav class="pagination-nav" aria-label="Filtered stops pagination">
          <button
            type="button"
            class="pagination-link"
            disabled={page === 1}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
          >
            &larr; Previous
          </button>
          <span class="pagination-link is-active">
            {page} / {totalPages}
          </span>
          <button
            type="button"
            class="pagination-link"
            disabled={page === totalPages}
            onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
          >
            Next &rarr;
          </button>
        </nav>
      )}
    </div>
  );
}

function mountHeaderSearch() {
  document.querySelectorAll<HTMLElement>('[data-site-search="header"]').forEach((el, idx) => {
    if (el.dataset.mounted === '1') return;
    el.dataset.mounted = '1';
    render(
      <SearchBox
        id={`header-site-search-${idx}`}
        variant="header"
        placeholder="Search rides, 1431, towns…"
      />,
      el,
    );
  });
}

function mountHeroWidgets() {
  const heroSearch = document.querySelector<HTMLElement>('[data-site-search="hero"]');
  if (heroSearch && heroSearch.dataset.mounted !== '1') {
    heroSearch.dataset.mounted = '1';
    render(
      <SearchBox
        id="hero-site-search"
        variant="hero"
        placeholder="Search routes, road numbers (FM 1431, 337), towns, alerts, or enter a TX ZIP…"
      />,
      heroSearch,
    );
  }
  const heroNearMe = document.querySelector<HTMLElement>('[data-near-me="hero"]');
  if (heroNearMe && heroNearMe.dataset.mounted !== '1') {
    heroNearMe.dataset.mounted = '1';
    render(<HeroNearMeBar />, heroNearMe);
  }
}

function mountDirectories() {
  const routesRoot = document.querySelector<HTMLElement>('[data-routes-directory]');
  const routesData = document.getElementById('routes-directory-data');
  if (routesRoot && routesData && routesRoot.dataset.mounted !== '1') {
    try {
      const items = JSON.parse(routesData.textContent || '[]') as DirRouteItem[];
      routesRoot.dataset.mounted = '1';
      render(<RoutesDirectoryWidget initialRoutes={items} />, routesRoot);
    } catch {
      // Keep static SSR grid intact
    }
  }

  const placesRoot = document.querySelector<HTMLElement>('[data-places-directory]');
  const placesData = document.getElementById('places-directory-data');
  if (placesRoot && placesData && placesRoot.dataset.mounted !== '1') {
    try {
      const items = JSON.parse(placesData.textContent || '[]') as DirPlaceItem[];
      placesRoot.dataset.mounted = '1';
      render(<PlacesDirectoryWidget initialPlaces={items} />, placesRoot);
    } catch {
      // Keep static SSR grid intact
    }
  }
}

function mountAccountAndEngagement() {
  const accountSlot = document.querySelector<HTMLElement>('[data-account-control]');
  if (accountSlot && accountSlot.dataset.mounted !== '1') {
    accountSlot.dataset.mounted = '1';
    render(<AccountHeaderControl />, accountSlot);
  }

  document.querySelectorAll<HTMLElement>('[data-engagement-bar]').forEach((el) => {
    if (el.dataset.mounted === '1') return;
    const kind = el.dataset.kind as EntityKind | undefined;
    const id = el.dataset.id;
    if (!kind || !id || !['route', 'place', 'post'].includes(kind)) return;
    const variant = el.dataset.engagementBar === 'compact' ? 'compact' : 'default';
    el.dataset.mounted = '1';
    render(
      <EngagementActionBar kind={kind} id={id} title={el.dataset.title} variant={variant} />,
      el,
    );
  });

  document.querySelectorAll<HTMLElement>('[data-engagement-badge]').forEach((el) => {
    if (el.dataset.mounted === '1') return;
    const kind = el.dataset.kind as EntityKind | undefined;
    const id = el.dataset.id;
    if (!kind || !id || !['route', 'place', 'post'].includes(kind)) return;
    const hideLikes = el.dataset.hideLikes === '1';
    el.dataset.mounted = '1';
    render(<EngagementCardBadge kind={kind} id={id} hideLikes={hideLikes} />, el);
  });

  document.querySelectorAll<HTMLElement>('[data-quick-like]').forEach((el) => {
    if (el.dataset.mounted === '1') return;
    const kind = el.dataset.kind as EntityKind | undefined;
    const id = el.dataset.id;
    if (!kind || !id || !['route', 'place', 'post'].includes(kind)) return;
    el.dataset.mounted = '1';
    render(<QuickLikeButton kind={kind} id={id} title={el.dataset.title} />, el);
  });

  document.querySelectorAll<HTMLElement>('[data-quick-actions]').forEach((el) => {
    if (el.dataset.mounted === '1') return;
    const kind = el.dataset.kind as EntityKind | undefined;
    const id = el.dataset.id;
    if (!kind || !id || !['route', 'place', 'post'].includes(kind)) return;
    el.dataset.mounted = '1';
    render(
      <>
        <QuickLikeButton kind={kind} id={id} title={el.dataset.title} />
        {(kind === 'route' || kind === 'place') && (
          <QuickCheckinButton kind={kind} id={id} title={el.dataset.title} />
        )}
      </>,
      el,
    );
  });

  document.querySelectorAll<HTMLAnchorElement>('[data-report-trigger]').forEach((link) => {
    if (link.dataset.reportBound === '1') return;
    link.dataset.reportBound = '1';
    link.addEventListener('click', (e) => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      if (!getEngagementSnapshot().reportsEnabled) return;
      e.preventDefault();
      const targetEl = document.querySelector<HTMLElement>('[data-engagement-bar][data-kind][data-id]');
      const kind = (targetEl?.dataset.kind as EntityKind | undefined) ?? 'general';
      const id = targetEl?.dataset.id;
      const title = targetEl?.dataset.title;
      openReportDialog({
        kind,
        id,
        title,
        pagePath: window.location.pathname + window.location.search,
      });
    });
  });

  // Trigger bootstrap check even on pages without explicit engagement bars
  void initEngagement();
}

initMobileMenu();
mountHeaderSearch();
mountHeroWidgets();
mountDirectories();
mountAccountAndEngagement();
