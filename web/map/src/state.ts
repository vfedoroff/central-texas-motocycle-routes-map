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
import type { DistanceBucket, RadiusMi, RideCharacter, SurfaceFilter } from './urlState';

export const PAGE_SIZE = 30;

export const DEFAULT_LAYER_STATE = {
  routes: true,
  places: true,
  conditions: true,
  fuel: false,
  repair: false,
  deadZones: false,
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
    categories: [...f.categories],
    characters: [...f.characters],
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
  repairLayerVisible: boolean = DEFAULT_LAYER_STATE.repair;
  nearbyRoutesVisible = false;
  savedKeys = new Set<string>();
  rememberedRouteCategories: string[] = [];
  rememberedPlaceCategories: string[] = [];
  rememberedMinDistanceMi: number | null = null;
  rememberedMaxDistanceMi: number | null = null;
  rememberedDistBucket: DistanceBucket | null = null;
  rememberedCharacters: RideCharacter[] = [];
  rememberedSurface: SurfaceFilter | null = null;
  rememberedTown: string | null = null;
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
      this.rememberedRouteCategories = [...this.filter.categories];
      this.rememberedMinDistanceMi = this.filter.minDistanceMi;
      this.rememberedMaxDistanceMi = this.filter.maxDistanceMi;
      this.rememberedDistBucket = this.filter.distBucket;
      this.rememberedCharacters = [...this.filter.characters];
      this.rememberedSurface = this.filter.surface;
      this.rememberedRouteSort = this.sort;
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceCategories = [...this.filter.categories];
      this.rememberedTown = this.filter.town;
    }

    this.filter.kind = kind;
    if (kind === 'route') {
      this.routesOverlayVisible = true;
      this.filter.categories = [...this.rememberedRouteCategories];
      this.filter.minDistanceMi = this.rememberedMinDistanceMi;
      this.filter.maxDistanceMi = this.rememberedMaxDistanceMi;
      this.filter.distBucket = this.rememberedDistBucket;
      this.filter.characters = [...this.rememberedCharacters];
      this.filter.surface = this.rememberedSurface;
      this.filter.town = null;
      this.sort = this.rememberedRouteSort;
    } else {
      if (kind === 'place') this.placesOverlayVisible = true;
      this.filter.categories = [...this.rememberedPlaceCategories];
      this.filter.minDistanceMi = null;
      this.filter.maxDistanceMi = null;
      this.filter.distBucket = null;
      this.filter.characters = [];
      this.filter.surface = null;
      this.filter.town = kind === 'place' ? this.rememberedTown : null;
      this.sort = 'title';
    }
    this.page = 0;
    this.filterGeneration += 1;
    this.closeDrawer();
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

  setDistBucket(bucket: DistanceBucket | null): void {
    if (this.filter.distBucket !== bucket) {
      this.filter.distBucket = bucket;
      if (this.filter.kind === 'route') this.rememberedDistBucket = bucket;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setCharacters(chars: RideCharacter[]): void {
    if (!arraysEqual(this.filter.characters, chars)) {
      this.filter.characters = [...chars];
      if (this.filter.kind === 'route') this.rememberedCharacters = [...chars];
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setSurface(surface: SurfaceFilter | null): void {
    if (this.filter.surface !== surface) {
      this.filter.surface = surface;
      if (this.filter.kind === 'route') this.rememberedSurface = surface;
      this.page = 0;
      this.filterGeneration += 1;
    }
  }

  setTown(town: string | null): void {
    const norm = town && town.trim() ? town.trim() : null;
    if (this.filter.town !== norm) {
      this.filter.town = norm;
      if (this.filter.kind === 'place') this.rememberedTown = norm;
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
    this.filter.categories = [];
    if (this.filter.kind === 'route') {
      this.rememberedRouteCategories = [];
    } else if (this.filter.kind === 'place') {
      this.rememberedPlaceCategories = [];
    }
    this.filter.minDistanceMi = null;
    this.filter.maxDistanceMi = null;
    this.filter.distBucket = null;
    this.filter.characters = [];
    this.filter.surface = null;
    this.filter.town = null;
    this.filter.radiusMi = null;
    this.activeZip = null;
    this.rememberedMinDistanceMi = null;
    this.rememberedMaxDistanceMi = null;
    this.rememberedDistBucket = null;
    this.rememberedCharacters = [];
    this.rememberedSurface = null;
    this.rememberedTown = null;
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
    const cats = this.filter.kind === 'place' ? this.filter.categories : [];
    const activeBounds = this.filter.appliedBounds;
    const keys = filterPlacesOverlay(index, this.filter.query, activeBounds, cats).filter((k) => {
      const s = index.objects.find((o) => o.key.kind === 'place' && o.key.id === k.id);
      if (!s) return false;
      if (this.filter.kind === 'place' && this.filter.town) {
        if ((s.town ?? '').toLowerCase() !== this.filter.town.toLowerCase()) return false;
      }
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
