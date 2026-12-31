import { useEffect, useRef, useState } from 'preact/hooks';
import {
  type CountedOption,
  type DISTANCE_BUCKET_OPTIONS,
  type RIDE_CHARACTER_OPTIONS,
  type SURFACE_OPTIONS,
} from '../filters';
import { type CatalogSort, validateMileage } from '../search';
import type { PanelSection } from '../state';
import { placeCategoryDescription, placeCategoryLabel } from '../text';
import type { ObjectKind } from '../types';
import {
  type DistanceBucket,
  RADIUS_OPTIONS_MI,
  type RadiusMi,
  type RideCharacter,
  type SurfaceFilter,
} from '../urlState';

export const ROUTE_CATEGORIES: Array<[string, string, string]> = [
  ['Twisties & Canyons', '#9F1239', 'Twisties'],
  ['Lakes & Rivers', '#0E7490', 'Lakes'],
  ['German Towns & Culture', '#7E22CE', 'Towns'],
  ['Plains & Ranchlands', '#0F766E', 'Plains'],
  ['Dirt Roads', '#9A3412', 'Dirt'],
];

export const PLACE_CATEGORIES: Array<[string, string, string]> = [
  ['viewpoint', 'Viewpoint', '#0284c7'],
  ['nature', 'Nature', '#16a34a'],
  ['food', 'Food & Drink', '#ea580c'],
  ['stop', 'Stop', '#d97706'],
  ['history', 'History', '#7c3aed'],
  ['landmark', 'Landmark', '#db2777'],
  ['film', 'Film Locations', '#dc2626'],
];

interface ControlsProps {
  idPrefix: 'desktop' | 'mobile';
  compact?: boolean;
  panel: PanelSection;
  kind: ObjectKind;
  query: string;
  categories: string[];
  minDistance: number | null;
  maxDistance: number | null;
  distBucket: DistanceBucket | null;
  characters: RideCharacter[];
  surface: SurfaceFilter | null;
  town: string | null;
  townOptions: CountedOption<string>[];
  distOptions: CountedOption<(typeof DISTANCE_BUCKET_OPTIONS)[number]['value']>[];
  charOptions: CountedOption<(typeof RIDE_CHARACTER_OPTIONS)[number]['value']>[];
  surfaceOptions: CountedOption<(typeof SURFACE_OPTIONS)[number]['value']>[];
  placeCatOptions: CountedOption<string>[];
  savedOnly: boolean;
  nearbyRoutes: boolean;
  hasPendingBounds: boolean;
  hasAppliedBounds: boolean;
  syncToViewport: boolean;
  isNearMe: boolean;
  hasUserLocation: boolean;
  activeZip: string | null;
  radiusMi: RadiusMi | null;
  nearMeError: string | null;
  sort: CatalogSort;
  onPanelChange: (panel: PanelSection) => void;
  onKindChange: (kind: ObjectKind) => void;
  onQueryChange: (query: string) => void;
  onCategoryToggle: (cat: string) => void;
  onMileageChange: (min: number | null, max: number | null) => void;
  onDistBucketChange: (bucket: DistanceBucket | null) => void;
  onCharacterToggle: (char: RideCharacter) => void;
  onSurfaceChange: (surface: SurfaceFilter | null) => void;
  onTownChange: (town: string | null) => void;
  onSavedToggle: (savedOnly: boolean) => void;
  onNearbyRoutesToggle: (visible: boolean) => void;
  onApplyBounds: () => void;
  onClearBounds: () => void;
  onToggleViewportSync: () => void;
  onClearFilters: () => void;
  onLocateMe: () => void;
  onZipSubmit: (zip: string, radius: RadiusMi) => void;
  onRadiusChange: (radius: RadiusMi) => void;
  onClearOrigin: () => void;
  onToggleNearMe: () => void;
  onSortChange: (sort: CatalogSort) => void;
  onExpand?: () => void;
}

export function Controls(props: ControlsProps) {
  const { idPrefix, panel, kind } = props;
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [searchText, setSearchText] = useState(props.query);
  const [zipText, setZipText] = useState(props.activeZip ?? '');
  const [minText, setMinText] = useState(props.minDistance?.toString() ?? '');
  const [maxText, setMaxText] = useState(props.maxDistance?.toString() ?? '');
  const [mileageError, setMileageError] = useState<string | null>(null);
  const debounceRef = useRef<number | null>(null);
  const filtersBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setSearchText(props.query);
  }, [props.query]);

  useEffect(() => {
    setZipText(props.activeZip ?? '');
  }, [props.activeZip]);

  useEffect(() => {
    setMinText(props.minDistance?.toString() ?? '');
    setMaxText(props.maxDistance?.toString() ?? '');
  }, [props.minDistance, props.maxDistance]);

  const activeFiltersCount =
    props.categories.length +
    (props.minDistance !== null || props.maxDistance !== null ? 1 : 0) +
    (props.distBucket ? 1 : 0) +
    props.characters.length +
    (props.surface ? 1 : 0) +
    (props.town ? 1 : 0) +
    (props.activeZip || props.isNearMe ? 1 : 0) +
    (props.savedOnly ? 1 : 0) +
    (props.hasAppliedBounds ? 1 : 0);

  const handleSearchInput = (value: string) => {
    setSearchText(value);
    if (debounceRef.current !== null) window.clearTimeout(debounceRef.current);
    const trimmed = value.trim();
    if (/^\d{5}$/.test(trimmed)) {
      props.onZipSubmit(trimmed, props.radiusMi ?? 50);
      return;
    }
    debounceRef.current = window.setTimeout(() => props.onQueryChange(value), 120);
  };

  const applyMileageText = (nextMin: string, nextMax: string) => {
    setMinText(nextMin);
    setMaxText(nextMax);
    const minVal = nextMin.trim() === '' ? null : Number(nextMin);
    const maxVal = nextMax.trim() === '' ? null : Number(nextMax);
    const err = validateMileage(minVal, maxVal);
    if (err) {
      setMileageError(err.message);
      return;
    }
    setMileageError(null);
    props.onMileageChange(minVal, maxVal);
  };

  const handleTabsKeyDown = (ev: KeyboardEvent) => {
    const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End'];
    if (!keys.includes(ev.key)) return;
    const nav = ev.currentTarget as HTMLElement;
    const tabs = Array.from(nav.querySelectorAll<HTMLButtonElement>('[role="tab"]'));
    const idx = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (idx === -1 || tabs.length === 0) return;
    ev.preventDefault();
    let next = idx;
    if (ev.key === 'ArrowRight') next = (idx + 1) % tabs.length;
    else if (ev.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
    else if (ev.key === 'Home') next = 0;
    else if (ev.key === 'End') next = tabs.length - 1;
    tabs[next]?.focus();
    tabs[next]?.click();
  };

  const sortValue = props.isNearMe
    ? 'near_me'
    : kind === 'place'
      ? 'name'
      : props.sort === 'distance_ascending'
        ? 'distance_asc'
        : props.sort === 'distance_descending'
          ? 'distance_desc'
          : 'name';

  const handleSortChange = (value: string) => {
    if (value === 'near_me') {
      props.onToggleNearMe();
    } else if (value === 'distance_asc') {
      props.onSortChange('distance_ascending');
    } else if (value === 'distance_desc') {
      props.onSortChange('distance_descending');
    } else {
      props.onSortChange('title');
    }
  };

  const catalogActive = panel === 'catalog';
  const disclosureId = `${idPrefix}-filters-disclosure`;
  const resultsPanelId = `${idPrefix}-catalog-results-panel`;

  return (
    <div class="controls-container">
      <div class="search-and-tabs">
        <div class="search-bar search-bar-row">
          <label for={`${idPrefix}-search-input`} class="sr-only">
            Search catalog
          </label>
          <input
            id={`${idPrefix}-search-input`}
            type="search"
            class="input-search"
            placeholder={
              kind === 'place'
                ? 'Search stops, town, or ZIP…'
                : 'Search rides, RM 1431, or ZIP…'
            }
            value={searchText}
            onInput={(ev) => handleSearchInput((ev.currentTarget as HTMLInputElement).value)}
          />
          <button
            ref={filtersBtnRef}
            id={`${idPrefix}-filters-btn`}
            type="button"
            class={filtersOpen ? 'btn-toggle-filters is-open' : 'btn-toggle-filters'}
            aria-expanded={filtersOpen ? 'true' : 'false'}
            aria-controls={disclosureId}
            onClick={() => {
              const next = !filtersOpen;
              setFiltersOpen(next);
              if (next) props.onExpand?.();
            }}
          >
            {activeFiltersCount > 0 ? `Filters (${activeFiltersCount})` : 'Filters'}
          </button>
        </div>

        <div class="tabs-and-toggle">
          <nav
            class="tabs-nav"
            aria-label="Catalog sections"
            role="tablist"
            onKeyDown={handleTabsKeyDown}
          >
            <button
              type="button"
              role="tab"
              id={`${idPrefix}-tab-routes`}
              aria-selected={catalogActive && kind === 'route' ? 'true' : 'false'}
              aria-controls={resultsPanelId}
              class={catalogActive && kind === 'route' ? 'tab-btn tab-active' : 'tab-btn'}
              onClick={() => {
                props.onPanelChange('catalog');
                props.onKindChange('route');
              }}
            >
              Rides
            </button>
            <button
              type="button"
              role="tab"
              id={`${idPrefix}-tab-places`}
              aria-selected={catalogActive && kind === 'place' ? 'true' : 'false'}
              aria-controls={resultsPanelId}
              class={catalogActive && kind === 'place' ? 'tab-btn tab-active' : 'tab-btn'}
              onClick={() => {
                props.onPanelChange('catalog');
                props.onKindChange('place');
              }}
            >
              Stops
            </button>
            <button
              type="button"
              role="tab"
              id={`${idPrefix}-tab-fuel`}
              aria-selected={panel === 'fuel' ? 'true' : 'false'}
              class={panel === 'fuel' ? 'tab-btn tab-active' : 'tab-btn'}
              onClick={() => props.onPanelChange('fuel')}
            >
              Fuel
            </button>
            <button
              type="button"
              role="tab"
              id={`${idPrefix}-tab-repair`}
              aria-selected={panel === 'repair' ? 'true' : 'false'}
              class={panel === 'repair' ? 'tab-btn tab-active' : 'tab-btn'}
              onClick={() => props.onPanelChange('repair')}
            >
              Repair
            </button>
            <button
              type="button"
              role="tab"
              id={`${idPrefix}-tab-conditions`}
              aria-selected={panel === 'conditions' ? 'true' : 'false'}
              class={panel === 'conditions' ? 'tab-btn tab-active' : 'tab-btn'}
              onClick={() => props.onPanelChange('conditions')}
            >
              Alerts
            </button>
          </nav>

          {catalogActive && kind === 'route' && (
            <div class="inline-category-pills" role="group" aria-label="Quick route categories">
              <button
                type="button"
                class={props.categories.length === 0 ? 'cat-pill cat-active' : 'cat-pill'}
                aria-pressed={props.categories.length === 0 ? 'true' : 'false'}
                onClick={() => {
                  for (const c of props.categories) props.onCategoryToggle(c);
                }}
              >
                All
              </button>
              {ROUTE_CATEGORIES.map(([cat, color, shortLabel]) => {
                const active = props.categories.some((c) => c.toLowerCase() === cat.toLowerCase());
                return (
                  <button
                    key={cat}
                    type="button"
                    class={active ? 'cat-pill cat-active' : 'cat-pill'}
                    style={{ '--cat-color': color } as Record<string, string>}
                    aria-pressed={active ? 'true' : 'false'}
                    onClick={() => props.onCategoryToggle(cat)}
                  >
                    <span class="cat-dot" style={{ backgroundColor: color }} />
                    {shortLabel}
                  </button>
                );
              })}
            </div>
          )}

          {props.hasPendingBounds && catalogActive && !props.syncToViewport && (
            <div class="compact-search-area-row">
              <button
                type="button"
                class="btn-action btn-search-area"
                onClick={props.onApplyBounds}
              >
                Search this area
              </button>
            </div>
          )}
        </div>
      </div>

      {catalogActive && activeFiltersCount > 0 && (
        <div class="active-filter-indicators" aria-label="Active filters">
          {props.activeZip && (
            <button
              type="button"
              class="chip-active-category"
              aria-label={`Remove ZIP ${props.activeZip} filter`}
              onClick={props.onClearOrigin}
            >
              ZIP {props.activeZip} ({props.radiusMi ?? 50} mi)
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {!props.activeZip && props.isNearMe && (
            <button
              type="button"
              class="chip-active-category"
              aria-label="Remove Near me filter"
              onClick={props.onClearOrigin}
            >
              Near me ({props.radiusMi ?? 50} mi)
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.distBucket && (
            <button
              type="button"
              class="chip-active-category"
              aria-label="Remove distance bucket filter"
              onClick={() => props.onDistBucketChange(null)}
            >
              {props.distOptions.find((o) => o.value === props.distBucket)?.label ??
                props.distBucket}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.characters.map((ch) => (
            <button
              key={ch}
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${ch} filter`}
              onClick={() => props.onCharacterToggle(ch)}
            >
              {props.charOptions.find((o) => o.value === ch)?.label ?? ch}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          ))}
          {props.surface && (
            <button
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${props.surface} surface filter`}
              onClick={() => props.onSurfaceChange(null)}
            >
              {props.surface === 'dirt' ? 'Dirt' : 'Paved'}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.categories.map((cat) => (
            <button
              key={cat}
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${cat} filter`}
              onClick={() => props.onCategoryToggle(cat)}
            >
              {kind === 'place' ? placeCategoryLabel(cat) : cat}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          ))}
          {props.town && (
            <button
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${props.town} town filter`}
              onClick={() => props.onTownChange(null)}
            >
              {props.town}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {(props.minDistance !== null || props.maxDistance !== null) && (
            <button
              type="button"
              class="chip-active-category"
              aria-label="Remove distance range filter"
              onClick={() => applyMileageText('', '')}
            >
              {props.minDistance ?? 0}–{props.maxDistance ?? '∞'} mi
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.savedOnly && (
            <button
              type="button"
              class="chip-active-category"
              aria-label="Remove Bookmarked only filter"
              onClick={() => props.onSavedToggle(false)}
            >
              Bookmarked
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.hasAppliedBounds && (
            <button
              type="button"
              class="chip-active-category"
              aria-label="Remove area filter"
              onClick={props.onClearBounds}
            >
              Map area
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          <button
            type="button"
            class="chip-clear-all"
            onClick={() => {
              setMileageError(null);
              props.onClearFilters();
            }}
          >
            Clear all
          </button>
        </div>
      )}

      {catalogActive && (
        <div
          id={disclosureId}
          class={!filtersOpen ? 'filters-disclosure is-collapsed' : 'filters-disclosure'}
          hidden={!filtersOpen}
        >
          <div class="filter-section">
            <span class="filter-heading">Near me or Texas ZIP</span>
            <form
              class="zip-filter-row"
              onSubmit={(e) => {
                e.preventDefault();
                props.onZipSubmit(zipText, props.radiusMi ?? 50);
              }}
            >
              <label for={`${idPrefix}-zip-input`} class="sr-only">
                Texas ZIP code
              </label>
              <input
                id={`${idPrefix}-zip-input`}
                type="text"
                inputMode="numeric"
                maxLength={5}
                class="input-zip"
                placeholder="TX ZIP"
                value={zipText}
                onInput={(e) => setZipText((e.currentTarget as HTMLInputElement).value)}
              />
              <label for={`${idPrefix}-radius-select`} class="sr-only">
                Radius in miles
              </label>
              <select
                id={`${idPrefix}-radius-select`}
                class="select-radius"
                value={props.radiusMi ?? 50}
                onChange={(e) =>
                  props.onRadiusChange(Number((e.currentTarget as HTMLSelectElement).value) as RadiusMi)
                }
              >
                {RADIUS_OPTIONS_MI.map((r) => (
                  <option key={r} value={r}>
                    {r} mi
                  </option>
                ))}
              </select>
              <button type="submit" class="btn-action btn-zip-go">
                Go
              </button>
            </form>
            {props.nearMeError && (
              <p class="inline-error" role="status">
                {props.nearMeError}
              </p>
            )}
          </div>

          <div class="filter-section sort-section">
            <label for={`${idPrefix}-sort-select`} class="filter-heading">
              Sort by
            </label>
            <select
              id={`${idPrefix}-sort-select`}
              class="select-sort"
              value={sortValue}
              onChange={(ev) => handleSortChange((ev.currentTarget as HTMLSelectElement).value)}
            >
              <option value="name">Name</option>
              {kind === 'route' && <option value="distance_asc">Distance: shortest first</option>}
              {kind === 'route' && <option value="distance_desc">Distance: longest first</option>}
              {props.hasUserLocation && <option value="near_me">Closest first</option>}
            </select>
          </div>

          {kind === 'route' ? (
            <div class="route-filters">
              <div class="filter-section">
                <span class="filter-heading">Distance</span>
                <div class="category-pills">
                  {props.distOptions.map((opt) => {
                    const active = props.distBucket === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        disabled={opt.disabled && !active}
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onDistBucketChange(active ? null : opt.value)}
                      >
                        {opt.label} ({opt.count})
                      </button>
                    );
                  })}
                </div>
              </div>

              <div class="filter-section">
                <span class="filter-heading">Ride character</span>
                <div class="category-pills">
                  {props.charOptions.map((opt) => {
                    const active = props.characters.includes(opt.value);
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        disabled={opt.disabled && !active}
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onCharacterToggle(opt.value)}
                      >
                        {opt.label} ({opt.count})
                      </button>
                    );
                  })}
                </div>
              </div>

              <div class="filter-section">
                <span class="filter-heading">Surface</span>
                <div class="category-pills">
                  {props.surfaceOptions.map((opt) => {
                    const active = props.surface === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        disabled={opt.disabled && !active}
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onSurfaceChange(active ? null : opt.value)}
                      >
                        {opt.label} ({opt.count})
                      </button>
                    );
                  })}
                </div>
              </div>

              <div class="filter-section mileage-section">
                <span class="filter-heading">Custom mileage</span>
                <div class="mileage-inputs">
                  <label class="mileage-label">
                    <span class="sr-only">Min miles</span>
                    <input
                      type="number"
                      class="input-mileage"
                      placeholder="Min"
                      value={minText}
                      onInput={(ev) =>
                        applyMileageText((ev.currentTarget as HTMLInputElement).value, maxText)
                      }
                    />
                  </label>
                  <span class="mileage-sep">–</span>
                  <label class="mileage-label">
                    <span class="sr-only">Max miles</span>
                    <input
                      type="number"
                      class="input-mileage"
                      placeholder="Max"
                      value={maxText}
                      onInput={(ev) =>
                        applyMileageText(minText, (ev.currentTarget as HTMLInputElement).value)
                      }
                    />
                  </label>
                </div>
                {mileageError && (
                  <div class="inline-error" role="alert">
                    {mileageError}
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div class="place-filters">
              <div class="filter-section">
                <span class="filter-heading">Categories</span>
                <div class="category-pills">
                  {props.placeCatOptions.map((opt) => {
                    const active = props.categories.some(
                      (c) => c.toLowerCase() === opt.value.toLowerCase(),
                    );
                    const desc = placeCategoryDescription(opt.value);
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        disabled={opt.disabled && !active}
                        title={desc ?? undefined}
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onCategoryToggle(opt.value)}
                      >
                        {opt.label} ({opt.count})
                      </button>
                    );
                  })}
                </div>
              </div>

              {props.townOptions.length > 0 && (
                <div class="filter-section">
                  <label for={`${idPrefix}-town-select`} class="filter-heading">
                    Town
                  </label>
                  <select
                    id={`${idPrefix}-town-select`}
                    class="select-town"
                    value={props.town ?? ''}
                    onChange={(ev) =>
                      props.onTownChange((ev.currentTarget as HTMLSelectElement).value || null)
                    }
                  >
                    <option value="">All towns</option>
                    {props.townOptions.map((opt) => (
                      <option
                        key={opt.value}
                        value={opt.value}
                        disabled={opt.disabled && props.town !== opt.value}
                      >
                        {opt.label} ({opt.count})
                      </option>
                    ))}
                  </select>
                </div>
              )}
            </div>
          )}

          <div class="overlay-and-actions">
            {kind === 'place' && (
              <label
                class="checkbox-label"
                title="Routes passing within one mile of the selected place, or places in the results"
              >
                <input
                  type="checkbox"
                  checked={props.nearbyRoutes}
                  onChange={(ev) =>
                    props.onNearbyRoutesToggle((ev.currentTarget as HTMLInputElement).checked)
                  }
                />
                Show nearby routes
              </label>
            )}
            <label class="checkbox-label">
              <input
                type="checkbox"
                checked={props.syncToViewport}
                onChange={props.onToggleViewportSync}
              />
              Sync list to map area
            </label>
            <label class="checkbox-label">
              <input
                type="checkbox"
                class="checkbox-saved"
                checked={props.savedOnly}
                onChange={(ev) => props.onSavedToggle((ev.currentTarget as HTMLInputElement).checked)}
              />
              Bookmarked only
            </label>
            <div class="filter-actions">
              <button
                type="button"
                class={props.isNearMe ? 'btn-action btn-near-me is-active' : 'btn-action btn-near-me'}
                onClick={() =>
                  props.hasUserLocation ? props.onToggleNearMe() : props.onLocateMe()
                }
              >
                {props.isNearMe ? (
                  <span>
                    <span class="near-me-dot" aria-hidden="true" />
                    Near me (Active)
                  </span>
                ) : (
                  <span>
                    <span aria-hidden="true">📍 </span>
                    {kind === 'place' ? 'Find stops near me' : 'Find rides near me'}
                  </span>
                )}
              </button>
              <button
                type="button"
                class="btn-action btn-clear-filters"
                onClick={() => {
                  setMileageError(null);
                  props.onClearFilters();
                }}
              >
                Clear all
              </button>
            </div>
            <div class="filters-disclosure-footer">
              <button
                type="button"
                class="btn-done-filters"
                onClick={() => {
                  setFiltersOpen(false);
                  filtersBtnRef.current?.focus();
                }}
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
