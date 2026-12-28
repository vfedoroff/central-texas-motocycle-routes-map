import { useEffect, useRef, useState } from 'preact/hooks';
import { type CatalogSort, validateMileage } from '../search';
import type { PanelSection } from '../state';
import type { ObjectKind } from '../types';

export const ROUTE_CATEGORIES: Array<[string, string, string]> = [
  ['Twisties & Canyons', '#e74c3c', 'Twisties'],
  ['Lakes & Rivers', '#2980b9', 'Lakes'],
  ['German Towns & Culture', '#8e44ad', 'Towns'],
  ['Plains & Ranchlands', '#27ae60', 'Plains'],
];

export const PLACE_CATEGORIES: Array<[string, string, string]> = [
  ['viewpoint', 'Viewpoint', '#0284c7'],
  ['nature', 'Nature', '#16a34a'],
  ['food', 'Food', '#ea580c'],
  ['stop', 'Stop', '#d97706'],
  ['history', 'History', '#7c3aed'],
  ['landmark', 'Landmark', '#db2777'],
  ['film', 'Film', '#dc2626'],
];

function placeCategoryLabel(cat: string): string {
  return PLACE_CATEGORIES.find(([k]) => k.toLowerCase() === cat.toLowerCase())?.[1] ?? cat;
}

interface ControlsProps {
  idPrefix: 'desktop' | 'mobile';
  compact?: boolean;
  panel: PanelSection;
  kind: ObjectKind;
  query: string;
  categories: string[];
  minDistance: number | null;
  maxDistance: number | null;
  startTown: string | null;
  startTownOptions: string[];
  savedOnly: boolean;
  nearbyRoutes: boolean;
  hasPendingBounds: boolean;
  hasAppliedBounds: boolean;
  isNearMe: boolean;
  hasUserLocation: boolean;
  sort: CatalogSort;
  onPanelChange: (panel: PanelSection) => void;
  onKindChange: (kind: ObjectKind) => void;
  onQueryChange: (query: string) => void;
  onCategoryToggle: (cat: string) => void;
  onMileageChange: (min: number | null, max: number | null) => void;
  onStartTownChange: (town: string | null) => void;
  onSavedToggle: (savedOnly: boolean) => void;
  onNearbyRoutesToggle: (visible: boolean) => void;
  onApplyBounds: () => void;
  onClearBounds: () => void;
  onClearFilters: () => void;
  onLocateMe: () => void;
  onToggleNearMe: () => void;
  onSortChange: (sort: CatalogSort) => void;
  onExpand?: () => void;
}

export function Controls(props: ControlsProps) {
  const { idPrefix, panel, kind } = props;
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [searchText, setSearchText] = useState(props.query);
  const [minText, setMinText] = useState(props.minDistance?.toString() ?? '');
  const [maxText, setMaxText] = useState(props.maxDistance?.toString() ?? '');
  const [mileageError, setMileageError] = useState<string | null>(null);
  const debounceRef = useRef<number | null>(null);
  const filtersBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setSearchText(props.query);
  }, [props.query]);

  useEffect(() => {
    setMinText(props.minDistance?.toString() ?? '');
    setMaxText(props.maxDistance?.toString() ?? '');
  }, [props.minDistance, props.maxDistance]);

  const activeFiltersCount =
    props.categories.length +
    (props.minDistance !== null || props.maxDistance !== null ? 1 : 0) +
    (props.startTown ? 1 : 0) +
    (props.savedOnly ? 1 : 0) +
    (props.hasAppliedBounds ? 1 : 0);

  const handleSearchInput = (value: string) => {
    setSearchText(value);
    if (debounceRef.current !== null) window.clearTimeout(debounceRef.current);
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
            placeholder={kind === 'place' ? 'Search stops & places…' : 'Search routes or roads…'}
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
              Routes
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
              Places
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

          {props.hasPendingBounds && catalogActive && (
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
        <div class="active-filter-indicators">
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
          {(props.minDistance !== null || props.maxDistance !== null) && (
            <span class="indicator-badge">
              {props.minDistance ?? 0}–{props.maxDistance ?? '∞'} mi
            </span>
          )}
          {props.startTown && (
            <button
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${props.startTown} starting town filter`}
              onClick={() => props.onStartTownChange(null)}
            >
              From {props.startTown}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          )}
          {props.savedOnly && <span class="indicator-badge">Saved</span>}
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
        </div>
      )}

      {catalogActive && (
        <div
          id={disclosureId}
          class={!filtersOpen ? 'filters-disclosure is-collapsed' : 'filters-disclosure'}
          hidden={!filtersOpen}
        >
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
              {props.isNearMe && <option value="near_me">Near me</option>}
            </select>
          </div>

          {kind === 'route' ? (
            <div class="route-filters">
              <div class="filter-section">
                <span class="filter-heading">Categories</span>
                <div class="category-pills">
                  {ROUTE_CATEGORIES.map(([cat, color]) => {
                    const active = props.categories.some(
                      (c) => c.toLowerCase() === cat.toLowerCase(),
                    );
                    return (
                      <button
                        key={cat}
                        type="button"
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onCategoryToggle(cat)}
                      >
                        <span class="cat-dot" style={{ backgroundColor: color }} />
                        {cat}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div class="filter-section mileage-section">
                <span class="filter-heading">Ride length</span>
                <div class="category-pills" style="margin-bottom: 8px;">
                  <button
                    type="button"
                    class={
                      props.minDistance === null && props.maxDistance === 99.9
                        ? 'cat-pill cat-active'
                        : 'cat-pill'
                    }
                    aria-pressed={
                      props.minDistance === null && props.maxDistance === 99.9 ? 'true' : 'false'
                    }
                    onClick={() => {
                      if (props.minDistance === null && props.maxDistance === 99.9) {
                        applyMileageText('', '');
                      } else {
                        setMileageError(null);
                        props.onMileageChange(null, 99.9);
                      }
                    }}
                  >
                    Half-day (&lt; 100 mi)
                  </button>
                  <button
                    type="button"
                    class={
                      props.minDistance === 100 && props.maxDistance === null
                        ? 'cat-pill cat-active'
                        : 'cat-pill'
                    }
                    aria-pressed={
                      props.minDistance === 100 && props.maxDistance === null ? 'true' : 'false'
                    }
                    onClick={() => {
                      if (props.minDistance === 100 && props.maxDistance === null) {
                        applyMileageText('', '');
                      } else {
                        setMileageError(null);
                        props.onMileageChange(100, null);
                      }
                    }}
                  >
                    Full-day (100+ mi)
                  </button>
                </div>
                <span class="filter-heading">Distance (miles)</span>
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

              {props.startTownOptions.length > 0 && (
                <div class="filter-section">
                  <label for={`${idPrefix}-start-town-select`} class="filter-heading">
                    Starting town
                  </label>
                  <select
                    id={`${idPrefix}-start-town-select`}
                    class="select-start-town"
                    value={props.startTown ?? ''}
                    onChange={(ev) =>
                      props.onStartTownChange((ev.currentTarget as HTMLSelectElement).value || null)
                    }
                  >
                    <option value="">All starting towns</option>
                    {props.startTownOptions.map((town) => (
                      <option key={town} value={town}>
                        {town}
                      </option>
                    ))}
                  </select>
                </div>
              )}
            </div>
          ) : (
            <div class="place-filters">
              <div class="filter-section">
                <span class="filter-heading">Categories</span>
                <div class="category-pills">
                  {PLACE_CATEGORIES.map(([cat, label, color]) => {
                    const active = props.categories.some(
                      (c) => c.toLowerCase() === cat.toLowerCase(),
                    );
                    return (
                      <button
                        key={cat}
                        type="button"
                        class={active ? 'cat-pill cat-active' : 'cat-pill'}
                        aria-pressed={active ? 'true' : 'false'}
                        onClick={() => props.onCategoryToggle(cat)}
                      >
                        <span class="cat-dot" style={{ backgroundColor: color }} />
                        {label}
                      </button>
                    );
                  })}
                </div>
              </div>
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
                class="checkbox-saved"
                checked={props.savedOnly}
                onChange={(ev) => props.onSavedToggle((ev.currentTarget as HTMLInputElement).checked)}
              />
              Saved only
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
                    {kind === 'place' ? 'Find places near me' : 'Find routes near me'}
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
                Clear filters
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
