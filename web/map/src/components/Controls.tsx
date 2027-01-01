import { useEffect, useRef, useState } from 'preact/hooks';
import type { CountedOption } from '../filters';
import type { CatalogSort } from '../search';
import type { PanelSection } from '../state';
import { PLACE_TAG_OPTIONS, ROUTE_TAG_OPTIONS, placeTagLabel, routeTagLabel } from '../tags';
import type { ObjectKind } from '../types';
import { RADIUS_OPTIONS_MI, type RadiusMi } from '../urlState';

interface ControlsProps {
  idPrefix: 'desktop' | 'mobile';
  compact?: boolean;
  panel: PanelSection;
  kind: ObjectKind;
  query: string;
  tags: string[];
  routeTagOptions: CountedOption[];
  placeTagOptions: CountedOption[];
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
  onTagToggle: (tag: string) => void;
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
  const debounceRef = useRef<number | null>(null);
  const filtersBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setSearchText(props.query);
  }, [props.query]);

  useEffect(() => {
    setZipText(props.activeZip ?? '');
  }, [props.activeZip]);

  const activeFiltersCount =
    props.tags.length +
    (props.activeZip || props.isNearMe ? 1 : 0) +
    (props.savedOnly ? 1 : 0) +
    (props.hasAppliedBounds ? 1 : 0);

  const handleSearchInput = (value: string) => {
    setSearchText(value);
    if (debounceRef.current !== null) window.clearTimeout(debounceRef.current);
    const trimmed = value.trim();
    if (/^\d{5}$/.test(trimmed)) {
      setSearchText('');
      props.onZipSubmit(trimmed, props.radiusMi ?? 50);
      return;
    }
    debounceRef.current = window.setTimeout(() => props.onQueryChange(value), 120);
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
  const quickOptions = kind === 'place' ? PLACE_TAG_OPTIONS : ROUTE_TAG_OPTIONS;
  const tagOptions = kind === 'place' ? props.placeTagOptions : props.routeTagOptions;

  const formatTagLabel = (id: string) => (kind === 'place' ? placeTagLabel(id) : routeTagLabel(id));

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

          {catalogActive && (
            <div class="inline-category-pills" role="group" aria-label={kind === 'place' ? 'Quick stop tags' : 'Quick route tags'}>
              <button
                type="button"
                class={props.tags.length === 0 ? 'cat-pill cat-active' : 'cat-pill'}
                aria-pressed={props.tags.length === 0 ? 'true' : 'false'}
                onClick={() => {
                  for (const t of props.tags) props.onTagToggle(t);
                }}
              >
                All
              </button>
              {quickOptions.map((opt) => {
                const active = props.tags.includes(opt.id);
                return (
                  <button
                    key={opt.id}
                    type="button"
                    class={active ? 'cat-pill cat-active' : 'cat-pill'}
                    style={{ '--cat-color': opt.color } as Record<string, string>}
                    aria-pressed={active ? 'true' : 'false'}
                    onClick={() => props.onTagToggle(opt.id)}
                  >
                    <span class="cat-dot" style={{ backgroundColor: opt.color }} />
                    {opt.label}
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
          {props.tags.map((tag) => (
            <button
              key={tag}
              type="button"
              class="chip-active-category"
              aria-label={`Remove ${formatTagLabel(tag)} filter`}
              onClick={() => props.onTagToggle(tag)}
            >
              {formatTagLabel(tag)}
              <span class="chip-remove" aria-hidden="true">
                {' '}
                ✕
              </span>
            </button>
          ))}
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
            onClick={props.onClearFilters}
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

          <div class="filter-section">
            <span class="filter-heading">Tags</span>
            <div class="category-pills">
              {tagOptions.map((opt) => {
                const active = props.tags.includes(opt.value);
                return (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={opt.disabled && !active}
                    class={active ? 'cat-pill cat-active' : 'cat-pill'}
                    aria-pressed={active ? 'true' : 'false'}
                    onClick={() => props.onTagToggle(opt.value)}
                  >
                    {opt.label} ({opt.count})
                  </button>
                );
              })}
            </div>
          </div>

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
                onClick={props.onClearFilters}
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
