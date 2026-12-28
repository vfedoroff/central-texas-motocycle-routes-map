import { deriveSurfaceKind, matchesDistanceBucket, normalizePlaceTown } from './filters';
import { stripMarkdownInline } from './text';
import {
  type Bounds,
  type CatalogIndex,
  type CatalogSummary,
  type Coordinate,
  type ObjectKey,
  compareObjectKeys,
  objectKeyStr,
} from './types';
import { type DistanceBucket, type RadiusMi, type RideCharacter, type SurfaceFilter } from './urlState';

export type MileageFilterError =
  | { code: 'negative'; message: 'Mileage cannot be negative' }
  | { code: 'non_finite'; message: 'Mileage must be a valid number' }
  | { code: 'inverted'; message: 'Minimum distance cannot exceed maximum distance' };

export function validateMileage(
  min: number | null,
  max: number | null,
): MileageFilterError | null {
  if (min !== null) {
    if (!Number.isFinite(min)) {
      return { code: 'non_finite', message: 'Mileage must be a valid number' };
    }
    if (min < 0) {
      return { code: 'negative', message: 'Mileage cannot be negative' };
    }
  }
  if (max !== null) {
    if (!Number.isFinite(max)) {
      return { code: 'non_finite', message: 'Mileage must be a valid number' };
    }
    if (max < 0) {
      return { code: 'negative', message: 'Mileage cannot be negative' };
    }
  }
  if (min !== null && max !== null && min > max) {
    return { code: 'inverted', message: 'Minimum distance cannot exceed maximum distance' };
  }
  return null;
}

export type CatalogSort = 'title' | 'distance_ascending' | 'distance_descending';

export interface CatalogFilter {
  kind: 'route' | 'place' | 'road';
  query: string;
  categories: string[];
  minDistanceMi: number | null;
  maxDistanceMi: number | null;
  distBucket: DistanceBucket | null;
  characters: RideCharacter[];
  surface: SurfaceFilter | null;
  town: string | null;
  radiusMi: RadiusMi | null;
  appliedBounds: Bounds | null;
  savedOnly: boolean;
}

export function defaultCatalogFilter(): CatalogFilter {
  return {
    kind: 'route',
    query: '',
    categories: [],
    minDistanceMi: null,
    maxDistanceMi: null,
    distBucket: null,
    characters: [],
    surface: null,
    town: null,
    radiusMi: null,
    appliedBounds: null,
    savedOnly: false,
  };
}

export function boundsIntersect(a: Bounds, b: Bounds): boolean {
  return a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1];
}

export function haversineDistanceMi(
  lon1: number,
  lat1: number,
  lon2: number,
  lat2: number,
): number {
  const EARTH_RADIUS_MI = 3958.8;
  const toRad = (deg: number) => (deg * Math.PI) / 180;
  const dLat = toRad(lat2 - lat1);
  const dLon = toRad(lon2 - lon1);
  const lat1Rad = toRad(lat1);
  const lat2Rad = toRad(lat2);
  const a =
    Math.sin(dLat / 2) ** 2 +
    Math.cos(lat1Rad) * Math.cos(lat2Rad) * Math.sin(dLon / 2) ** 2;
  const c = 2 * Math.asin(Math.sqrt(a));
  return EARTH_RADIUS_MI * c;
}

export function distanceToUserMi(summary: CatalogSummary, userLoc: Coordinate): number {
  const [userLon, userLat] = userLoc;
  if (summary.point) {
    return haversineDistanceMi(userLon, userLat, summary.point[0], summary.point[1]);
  }
  const centerLon = (summary.bounds[0] + summary.bounds[2]) / 2;
  const centerLat = (summary.bounds[1] + summary.bounds[3]) / 2;
  return haversineDistanceMi(userLon, userLat, centerLon, centerLat);
}

function compareTitleThenKey(a: CatalogSummary, b: CatalogSummary): number {
  const ta = a.title.toLowerCase();
  const tb = b.title.toLowerCase();
  if (ta !== tb) return ta < tb ? -1 : 1;
  return compareObjectKeys(a.key, b.key);
}

function eqIgnoreAsciiCase(a: string, b: string): boolean {
  return a.toLowerCase() === b.toLowerCase();
}

export function filterSummaries(index: CatalogIndex, filter: CatalogFilter): ObjectKey[] {
  return filterSummariesWithLocation(index, filter, null, null);
}

export function filterSummariesWithSaved(
  index: CatalogIndex,
  filter: CatalogFilter,
  savedKeys: ReadonlySet<string> | null,
): ObjectKey[] {
  return filterSummariesWithLocation(index, filter, savedKeys, null);
}

export function filterSummariesWithLocation(
  index: CatalogIndex,
  filter: CatalogFilter,
  savedKeys: ReadonlySet<string> | null,
  userLocation: Coordinate | null,
): ObjectKey[] {
  const tokens = filter.query
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((t) => t.toLowerCase());

  const matched = index.objects.filter((summary) => {
    if (summary.key.kind !== filter.kind) return false;

    if (filter.savedOnly) {
      if (!savedKeys || !savedKeys.has(objectKeyStr(summary.key))) return false;
    }

    if (tokens.length > 0) {
      const searchText =
        summary.key.kind === 'place'
          ? `${summary.search_text} ${summary.address ?? ''} ${summary.town ?? ''}`.toLowerCase()
          : summary.search_text.toLowerCase();
      for (const token of tokens) {
        if (!searchText.includes(token)) return false;
      }
    }

    if (filter.appliedBounds && !boundsIntersect(summary.bounds, filter.appliedBounds)) {
      return false;
    }

    if (userLocation && filter.radiusMi !== null) {
      if (distanceToUserMi(summary, userLocation) > filter.radiusMi) {
        return false;
      }
    }

    if (summary.key.kind === 'route') {
      if (filter.categories.length > 0) {
        if (!summary.category) return false;
        if (!filter.categories.some((c) => eqIgnoreAsciiCase(c, summary.category!))) {
          return false;
        }
      }
      if (filter.minDistanceMi !== null) {
        if (summary.distance_mi == null || summary.distance_mi < filter.minDistanceMi) {
          return false;
        }
      }
      if (filter.maxDistanceMi !== null) {
        if (summary.distance_mi == null || summary.distance_mi > filter.maxDistanceMi) {
          return false;
        }
      }
      if (filter.distBucket && !matchesDistanceBucket(summary.distance_mi, filter.distBucket)) {
        return false;
      }
      if (filter.characters.length > 0) {
        const lvl = summary.curviness?.level?.toLowerCase() as RideCharacter | undefined;
        if (!lvl || !filter.characters.includes(lvl)) return false;
      }
      if (filter.surface && deriveSurfaceKind(summary) !== filter.surface) {
        return false;
      }
    } else if (summary.key.kind === 'place') {
      if (filter.categories.length > 0) {
        if (!summary.place_category) return false;
        if (!filter.categories.some((c) => eqIgnoreAsciiCase(c, summary.place_category!))) {
          return false;
        }
      }
      if (filter.town) {
        const t = (summary.town ?? normalizePlaceTown(summary.address) ?? '').toLowerCase();
        if (t !== filter.town.toLowerCase()) return false;
      }
    }

    return true;
  });

  if (userLocation) {
    matched.sort((a, b) => {
      const da = distanceToUserMi(a, userLocation);
      const db = distanceToUserMi(b, userLocation);
      if (da !== db) return da - db;
      return compareTitleThenKey(a, b);
    });
  } else {
    matched.sort(compareTitleThenKey);
  }

  return matched.map((s) => s.key);
}

export function sortResultKeys(
  index: CatalogIndex,
  keys: ObjectKey[],
  sort: CatalogSort,
): ObjectKey[] {
  if (keys.length === 0) return keys;
  const summaryMap = new Map<string, CatalogSummary>();
  for (const s of index.objects) {
    summaryMap.set(objectKeyStr(s.key), s);
  }

  const sorted = [...keys];
  sorted.sort((keyA, keyB) => {
    const sumA = summaryMap.get(objectKeyStr(keyA));
    const sumB = summaryMap.get(objectKeyStr(keyB));
    const titleCmp = () => {
      const ta = sumA ? sumA.title.toLowerCase() : '';
      const tb = sumB ? sumB.title.toLowerCase() : '';
      if (ta !== tb) return ta < tb ? -1 : 1;
      return compareObjectKeys(keyA, keyB);
    };

    if (sort === 'title') return titleCmp();
    const da = sumA?.distance_mi ?? null;
    const db = sumB?.distance_mi ?? null;
    if (da !== null && db !== null) {
      if (da !== db) return sort === 'distance_ascending' ? da - db : db - da;
      return titleCmp();
    }
    if (da !== null) return -1;
    if (db !== null) return 1;
    return titleCmp();
  });
  return sorted;
}

export function filterPlacesOverlay(
  index: CatalogIndex,
  query: string,
  appliedBounds: Bounds | null,
  categories: string[],
): ObjectKey[] {
  const tokens = query
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((t) => t.toLowerCase());

  const matched = index.objects.filter((summary) => {
    if (summary.key.kind !== 'place') return false;
    if (categories.length > 0) {
      if (!summary.place_category) return false;
      if (!categories.some((c) => eqIgnoreAsciiCase(c, summary.place_category!))) {
        return false;
      }
    }
    if (tokens.length > 0) {
      const text = summary.search_text.toLowerCase();
      for (const token of tokens) {
        if (!text.includes(token)) return false;
      }
    }
    if (appliedBounds && !boundsIntersect(summary.bounds, appliedBounds)) {
      return false;
    }
    return true;
  });

  matched.sort(compareTitleThenKey);
  return matched.map((s) => s.key);
}

export function filterSummariesForOverview(
  index: CatalogIndex,
  filter: CatalogFilter,
  vpBounds: Bounds,
): CatalogSummary[] {
  if (filter.kind === 'place') return [];
  const tokens = filter.query
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((t) => t.toLowerCase());

  const matched = index.objects.filter((summary) => {
    if (!summary.overview_url) return false;
    if (summary.key.kind !== filter.kind) return false;
    if (tokens.length > 0) {
      const st = summary.search_text.toLowerCase();
      for (const token of tokens) {
        if (!st.includes(token)) return false;
      }
    }
    if (summary.key.kind === 'route' && filter.categories.length > 0) {
      if (!summary.category || !filter.categories.includes(summary.category)) {
        return false;
      }
    }
    if (summary.key.kind === 'route' && summary.distance_mi != null) {
      if (filter.minDistanceMi !== null && summary.distance_mi < filter.minDistanceMi) {
        return false;
      }
      if (filter.maxDistanceMi !== null && summary.distance_mi > filter.maxDistanceMi) {
        return false;
      }
    }
    if (summary.key.kind === 'route' && filter.distBucket && !matchesDistanceBucket(summary.distance_mi, filter.distBucket)) {
      return false;
    }
    if (summary.key.kind === 'route' && filter.characters.length > 0) {
      const lvl = summary.curviness?.level?.toLowerCase() as RideCharacter | undefined;
      if (!lvl || !filter.characters.includes(lvl)) return false;
    }
    if (summary.key.kind === 'route' && filter.surface && deriveSurfaceKind(summary) !== filter.surface) {
      return false;
    }
    return boundsIntersect(summary.bounds, vpBounds);
  });

  matched.sort(compareTitleThenKey);
  return matched;
}

export function placeGoogleMapsUrl(
  title: string,
  address?: string | null,
  coordinates?: Coordinate | null,
): string {
  const cleanTitle = stripMarkdownInline(title);
  const addr = address?.trim() ?? '';
  if (addr) {
    const isVagueOrRural = /^near\b/i.test(addr) || !/^\d+\s/.test(addr);
    if (isVagueOrRural && coordinates && coordinates.length >= 2) {
      return `https://www.google.com/maps/search/?api=1&query=${coordinates[1].toFixed(6)},${coordinates[0].toFixed(6)}`;
    }
    return `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(`${cleanTitle}, ${addr}`)}`;
  }
  return `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(`${cleanTitle}, Texas`)}`;
}

export function routeNearPlaces(coordinates: Coordinate[], places: Coordinate[]): boolean {
  const toRad = (deg: number) => (deg * Math.PI) / 180;
  return places.some((place) => {
    const cosLat = Math.cos(toRad(place[1]));
    const project = (pt: Coordinate): [number, number] => [
      toRad(pt[0] - place[0]) * cosLat * 6_371_000,
      toRad(pt[1] - place[1]) * 6_371_000,
    ];
    for (let i = 0; i + 1 < coordinates.length; i += 1) {
      const [ax, ay] = project(coordinates[i]);
      const [bx, by] = project(coordinates[i + 1]);
      const dx = bx - ax;
      const dy = by - ay;
      const lenSq = dx * dx + dy * dy;
      const t = lenSq === 0 ? 0 : Math.max(0, Math.min(1, -(ax * dx + ay * dy) / lenSq));
      if (Math.hypot(ax + t * dx, ay + t * dy) <= 1609.344) {
        return true;
      }
    }
    return false;
  });
}
