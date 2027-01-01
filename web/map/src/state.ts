import {
  type CatalogFilter,
  type CatalogSort,
  defaultCatalogFilter,
  filterPlacesOverlay,
  filterSummariesWithLocation,
  sortResultKeys,
} from './search';
import {
  type Bounds,
  type CatalogIndex,
  type Coordinate,
  type ObjectKey,
  type ObjectKind,
  objectKeyStr,
} from './types';
import type { RadiusMi } from './urlState';

export const PAGE_SIZE = 30;

export const DEFAULT_LAYER_STATE = {
  routes: true,
  places: true,
  conditions: true,
  fuel: false,
  repair: false,
  deadZones: false,
  zips: false,
} as const;

export type PanelSection = 'catalog' | 'conditions' | 'fuel' | 'repair';
export type ConditionsFilter = 'all' | 'routes' | 'closed' | 'seal';

export interface PriorResultsContext {
  filter: CatalogFilter;
  page: number;
  sortByNearMe: boolean;
  sort: CatalogSort;
}

function cloneFilter(f: CatalogFilter): CatalogFilter {
  return {
    ...f,
    tags: [...f.tags],
    appliedBounds: f.appliedBounds ? [...f.appliedBounds] : null,
  };
}

function arraysEqual(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

function boundsEqual(a: Bounds | null, b: Bounds | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a[0] === b[0] && a[1] === b[1] && a[2] === b[2] && a[3] === b[3];
}

export class CatalogState {
  pendingBounds: Bounds | null = null;
  viewportBounds: Bounds | null = null;
  filter: CatalogFilter = defaultCatalogFilter();
  page = 0;
  selectedKey: ObjectKey | null = null;
  selectionGeneration = 0;
  filterGeneration = 0;
  priorResultsContext: PriorResultsContext | null = null;
  returnRouteKey: ObjectKey | null = null;
  placesOverlayVisible: boolean = DEFAULT_LAYER_STATE.places;
  panel: PanelSection = 'catalog';
  conditionsOverlayVisible: boolean = DEFAULT_LAYER_STATE.conditions;
  conditionsFilter: ConditionsFilter = 'all';
  routesOverlayVisible: boolean = DEFAULT_LAYER_STATE.routes;
  hillCountryVisible = false;
  fuelLayerVisible: boolean = DEFAULT_LAYER_STATE.fuel;
  deadZonesLayerVisible: boolean = DEFAULT_LAYER_STATE.deadZones;
  zipsLayerVisible: boolean = DEFAULT_LAYER_STATE.zips;
  repairLayerVisible: boolean = DEFAULT_LAYER_STATE.repair;
  nearbyRoutesVisible = false;
  savedKeys = new Set<string>();
  rememberedRouteTags: string[] = [];
  rememberedPlaceTags: string[] = [];
  priorViewportBounds: Bounds | null = null;
  userLocation: Coordinate | null = null;
  activeZip: string | null = null;
  sortByNearMe = false;
  sort: CatalogSort = 'title';
  rememberedRouteSort: CatalogSort = 'title';
  syncToViewport = true;

  setQuery(query: string): void {
    if (this.filter.query !== query) {
      this.filter.query = query;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  closeDrawer(): void {
    this.selectedKey = null;
    this.priorResultsContext = null;
    this.returnRouteKey = null;
    this.priorViewportBounds = null;
    this.selectionGeneration += 1;
  }

  setKind(kind: ObjectKind): void {
    if (this.filter.kind === kind) return;
    if (this.filter.kind === 'route') {
      this.rememberedRouteTags = [...this.filter.tags];
      this.rememberedRouteSort = this.sort;
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceTags = [...this.filter.tags];
    }

    this.filter.kind = kind;
    if (kind === 'route') {
      this.routesOverlayVisible = true;
      this.filter.tags = [...this.rememberedRouteTags];
      this.sort = this.rememberedRouteSort;
    } else {
      if (kind === 'place') this.placesOverlayVisible = true;
      this.filter.tags = kind === 'place' ? [...this.rememberedPlaceTags] : [];
      this.sort = 'title';
    }
    this.page = 0;
    this.filterGeneration += 1;
    this.closeDrawer();
  }

  setTags(tags: string[]): void {
    if (!arraysEqual(this.filter.tags, tags)) {
      this.filter.tags = [...tags];
      if (this.filter.kind === 'route') {
        this.rememberedRouteTags = [...tags];
      } else if (this.filter.kind === 'place') {
        this.rememberedPlaceTags = [...tags];
      }
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setRadius(radius: RadiusMi | null): void {
    if (this.filter.radiusMi !== radius) {
      this.filter.radiusMi = radius;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setOrigin(loc: Coordinate | null, zip: string | null, radius: RadiusMi | null = 50): void {
    this.userLocation = loc ? [...loc] : null;
    this.activeZip = loc ? zip : null;
    this.filter.radiusMi = loc ? radius : null;
    this.sortByNearMe = Boolean(loc);
    this.page = 0;
    this.filterGeneration += 1;
  }

  setSavedOnly(savedOnly: boolean): void {
    if (this.filter.savedOnly !== savedOnly) {
      this.filter.savedOnly = savedOnly;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  toggleSavedKey(key: ObjectKey): boolean {
    const id = objectKeyStr(key);
    if (this.savedKeys.has(id)) {
      this.savedKeys.delete(id);
      return false;
    }
    this.savedKeys.add(id);
    return true;
  }

  setPendingBounds(bounds: Bounds | null): void {
    this.pendingBounds = bounds ? [...bounds] : null;
  }

  applyPendingBounds(): void {
    if (!boundsEqual(this.filter.appliedBounds, this.pendingBounds)) {
      this.filter.appliedBounds = this.pendingBounds ? [...this.pendingBounds] : null;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  clearBounds(): void {
    const changed = this.filter.appliedBounds !== null || this.pendingBounds !== null;
    this.pendingBounds = null;
    this.filter.appliedBounds = null;
    if (changed) {
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setUserLocation(loc: Coordinate | null): void {
    const changed =
      this.userLocation?.[0] !== loc?.[0] || this.userLocation?.[1] !== loc?.[1];
    if (changed) {
      this.userLocation = loc ? [...loc] : null;
      if (!loc) this.sortByNearMe = false;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setSortByNearMe(active: boolean): void {
    if (this.sortByNearMe !== active) {
      this.sortByNearMe = active;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setSort(sort: CatalogSort): void {
    if (this.sort !== sort || this.sortByNearMe) {
      this.sort = sort;
      if (this.filter.kind === 'route') {
        this.rememberedRouteSort = sort;
      }
      this.sortByNearMe = false;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  clearFilters(): void {
    this.filter.query = '';
    this.filter.tags = [];
    if (this.filter.kind === 'route') {
      this.rememberedRouteTags = [];
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceTags = [];
    }
    this.filter.radiusMi = null;
    this.activeZip = null;
    this.filter.savedOnly = false;
    this.sortByNearMe = false;
    this.sort = 'title';
    this.rememberedRouteSort = 'title';
    this.filter.appliedBounds = null;
    this.pendingBounds = null;
    this.syncToViewport = true;
    this.page = 0;
    this.filterGeneration += 1;
  }

  selectKey(key: ObjectKey | null): void {
    this.selectedKey = key;
    this.selectionGeneration += 1;
  }

  selectWithPriorContext(key: ObjectKey): void {
    if (!this.priorResultsContext) {
      this.priorResultsContext = {
        filter: cloneFilter(this.filter),
        page: this.page,
        sortByNearMe: this.sortByNearMe,
        sort: this.sort,
      };
      this.priorViewportBounds =
        this.viewportBounds ?? this.filter.appliedBounds ?? this.pendingBounds;
    }
    this.selectedKey = key;
    this.selectionGeneration += 1;
  }

  selectPlaceFromRoute(placeKey: ObjectKey, fromRouteKey: ObjectKey): void {
    if (!this.priorResultsContext) {
      this.priorResultsContext = {
        filter: cloneFilter(this.filter),
        page: this.page,
        sortByNearMe: this.sortByNearMe,
        sort: this.sort,
      };
      this.priorViewportBounds =
        this.viewportBounds ?? this.filter.appliedBounds ?? this.pendingBounds;
    }
    this.returnRouteKey = fromRouteKey;
    this.selectedKey = placeKey;
    this.selectionGeneration += 1;
  }

  restoreBackToResults(): void {
    if (this.priorResultsContext) {
      const ctx = this.priorResultsContext;
      this.filter = cloneFilter(ctx.filter);
      this.page = ctx.page;
      this.sortByNearMe = ctx.sortByNearMe;
      this.sort = ctx.sort;
      this.priorResultsContext = null;
    }
    this.selectedKey = null;
    this.returnRouteKey = null;
    this.priorViewportBounds = null;
    this.selectionGeneration += 1;
  }

  restoreBackToRoute(): void {
    if (this.returnRouteKey) {
      this.selectedKey = this.returnRouteKey;
      this.returnRouteKey = null;
      this.selectionGeneration += 1;
    } else {
      this.restoreBackToResults();
    }
  }

  visiblePlaceKeys(index: CatalogIndex): ObjectKey[] {
    if (!this.placesOverlayVisible) {
      if (this.selectedKey && this.selectedKey.kind === 'place') {
        return [this.selectedKey];
      }
      return [];
    }
    const tags = this.filter.kind === 'place' ? this.filter.tags : [];
    const activeBounds = this.filter.appliedBounds;
    const keys = filterPlacesOverlay(index, this.filter.query, activeBounds, tags).filter((k) => {
      const s = index.objects.find((o) => o.key.kind === 'place' && o.key.id === k.id);
      if (!s) return false;
      if (this.filter.kind === 'place' && this.userLocation && this.filter.radiusMi !== null) {
        const dx = (s.bounds[0] - this.userLocation[0]) * Math.cos((this.userLocation[1] * Math.PI) / 180) * 69.0;
        const dy = (s.bounds[1] - this.userLocation[1]) * 69.0;
        if (Math.hypot(dx, dy) > this.filter.radiusMi) return false;
      }
      return true;
    });
    if (this.selectedKey && this.selectedKey.kind === 'place') {
      const selId = objectKeyStr(this.selectedKey);
      if (!keys.some((k) => objectKeyStr(k) === selId)) {
        keys.push(this.selectedKey);
      }
    }
    return keys;
  }

  currentResults(index: CatalogIndex): ObjectKey[] {
    if (this.filter.kind === 'place' && !this.placesOverlayVisible) return [];
    if (this.filter.kind === 'route' && !this.routesOverlayVisible) return [];
    const loc = this.sortByNearMe || this.filter.radiusMi !== null ? this.userLocation : null;
    if (this.sortByNearMe) {
      return filterSummariesWithLocation(index, this.filter, this.savedKeys, loc);
    }
    const effectiveSort: CatalogSort = this.filter.kind === 'place' ? 'title' : this.sort;
    const keys = filterSummariesWithLocation(index, this.filter, this.savedKeys, loc);
    return loc ? keys : sortResultKeys(index, keys, effectiveSort);
  }

  pageSlice(items: ObjectKey[]): ObjectKey[] {
    const start = this.page * PAGE_SIZE;
    if (start >= items.length) return [];
    return items.slice(start, start + PAGE_SIZE);
  }

  totalPages(totalItems: number): number {
    return totalItems === 0 ? 1 : Math.ceil(totalItems / PAGE_SIZE);
  }
}
