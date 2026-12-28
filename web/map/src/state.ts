import {
  type CatalogFilter,
  type CatalogSort,
  type MileageFilterError,
  defaultCatalogFilter,
  filterPlacesOverlay,
  filterSummariesWithLocation,
  sortResultKeys,
  validateMileage,
} from './search';
import {
  type Bounds,
  type CatalogIndex,
  type Coordinate,
  type ObjectKey,
  type ObjectKind,
  objectKeyStr,
} from './types';

export const PAGE_SIZE = 30;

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
    categories: [...f.categories],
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
  placesOverlayVisible = false;
  panel: PanelSection = 'catalog';
  conditionsOverlayVisible = false;
  conditionsFilter: ConditionsFilter = 'all';
  routesOverlayVisible = true;
  hillCountryVisible = false;
  fuelLayerVisible = false;
  deadZonesLayerVisible = false;
  repairLayerVisible = false;
  nearbyRoutesVisible = false;
  savedKeys = new Set<string>();
  rememberedRouteCategories: string[] = [];
  rememberedPlaceCategories: string[] = [];
  rememberedMinDistanceMi: number | null = null;
  rememberedMaxDistanceMi: number | null = null;
  rememberedStartTown: string | null = null;
  priorViewportBounds: Bounds | null = null;
  userLocation: Coordinate | null = null;
  sortByNearMe = false;
  sort: CatalogSort = 'title';
  rememberedRouteSort: CatalogSort = 'title';

  setQuery(query: string): void {
    if (this.filter.query !== query) {
      this.filter.query = query;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setKind(kind: ObjectKind): void {
    if (this.filter.kind === kind) return;
    if (this.filter.kind === 'route') {
      this.rememberedRouteCategories = [...this.filter.categories];
      this.rememberedMinDistanceMi = this.filter.minDistanceMi;
      this.rememberedMaxDistanceMi = this.filter.maxDistanceMi;
      this.rememberedStartTown = this.filter.startTown;
      this.rememberedRouteSort = this.sort;
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceCategories = [...this.filter.categories];
    }

    this.filter.kind = kind;
    if (kind === 'route') {
      this.filter.categories = [...this.rememberedRouteCategories];
      this.filter.minDistanceMi = this.rememberedMinDistanceMi;
      this.filter.maxDistanceMi = this.rememberedMaxDistanceMi;
      this.filter.startTown = this.rememberedStartTown;
      this.sort = this.rememberedRouteSort;
    } else {
      this.filter.categories = [...this.rememberedPlaceCategories];
      this.filter.minDistanceMi = null;
      this.filter.maxDistanceMi = null;
      this.filter.startTown = null;
      this.sort = 'title';
    }
    this.page = 0;
    this.filterGeneration += 1;
  }

  setCategories(categories: string[]): void {
    if (!arraysEqual(this.filter.categories, categories)) {
      this.filter.categories = [...categories];
      if (this.filter.kind === 'route') {
        this.rememberedRouteCategories = [...categories];
      } else if (this.filter.kind === 'place') {
        this.rememberedPlaceCategories = [...categories];
      }
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setMileage(min: number | null, max: number | null): MileageFilterError | null {
    const err = validateMileage(min, max);
    if (err) return err;
    if (this.filter.minDistanceMi !== min || this.filter.maxDistanceMi !== max) {
      this.filter.minDistanceMi = min;
      this.filter.maxDistanceMi = max;
      if (this.filter.kind === 'route') {
        this.rememberedMinDistanceMi = min;
        this.rememberedMaxDistanceMi = max;
      }
      this.page = 0;
      this.filterGeneration += 1;
    }
    return null;
  }

  setStartTown(town: string | null): void {
    const normalized = town && town.trim() ? town.trim() : null;
    if (this.filter.startTown !== normalized) {
      this.filter.startTown = normalized;
      if (this.filter.kind === 'route') {
        this.rememberedStartTown = normalized;
      }
      this.page = 0;
      this.filterGeneration += 1;
    }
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
    this.filter.categories = [];
    if (this.filter.kind === 'route') {
      this.rememberedRouteCategories = [];
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceCategories = [];
    }
    this.filter.minDistanceMi = null;
    this.filter.maxDistanceMi = null;
    this.filter.startTown = null;
    this.rememberedMinDistanceMi = null;
    this.rememberedMaxDistanceMi = null;
    this.rememberedStartTown = null;
    this.filter.savedOnly = false;
    this.sortByNearMe = false;
    this.sort = 'title';
    this.rememberedRouteSort = 'title';
    this.filter.appliedBounds = null;
    this.pendingBounds = null;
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
    if (this.placesOverlayVisible || this.filter.kind === 'place') {
      const cats = this.filter.kind === 'place' ? this.filter.categories : [];
      const keys = filterPlacesOverlay(index, this.filter.query, this.filter.appliedBounds, cats);
      if (this.selectedKey && this.selectedKey.kind === 'place') {
        const selId = objectKeyStr(this.selectedKey);
        if (!keys.some((k) => objectKeyStr(k) === selId)) {
          keys.push(this.selectedKey);
        }
      }
      return keys;
    }
    if (this.selectedKey && this.selectedKey.kind === 'place') {
      return [this.selectedKey];
    }
    return [];
  }

  currentResults(index: CatalogIndex): ObjectKey[] {
    if (this.sortByNearMe) {
      return filterSummariesWithLocation(index, this.filter, this.savedKeys, this.userLocation);
    }
    const effectiveSort: CatalogSort = this.filter.kind === 'place' ? 'title' : this.sort;
    const keys = filterSummariesWithLocation(index, this.filter, this.savedKeys, null);
    return sortResultKeys(index, keys, effectiveSort);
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
