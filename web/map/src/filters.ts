import { haversineDistanceMi } from './nearMe';
import type { CatalogSummary, Coordinate } from './types';
import {
  type DistanceBucket,
  type RadiusMi,
  type RideCharacter,
  type SurfaceFilter,
} from './urlState';

export const DISTANCE_BUCKET_OPTIONS: readonly { value: DistanceBucket; label: string }[] = [
  { value: 'lt50', label: 'Under 50 mi' },
  { value: '50-100', label: '50–100 mi' },
  { value: '100-200', label: '100–200 mi' },
  { value: '200p', label: '200+ mi' },
];

export const RIDE_CHARACTER_OPTIONS: readonly { value: RideCharacter; label: string }[] = [
  { value: 'twisty', label: 'Twisty' },
  { value: 'technical', label: 'Technical' },
  { value: 'flowing', label: 'Flowing' },
  { value: 'cruising', label: 'Cruising' },
];

export const SURFACE_OPTIONS: readonly { value: SurfaceFilter; label: string }[] = [
  { value: 'paved', label: 'Paved' },
  { value: 'dirt', label: 'Dirt' },
];

export function matchesDistanceBucket(distanceMi: number | null | undefined, bucket: DistanceBucket): boolean {
  if (distanceMi == null || !Number.isFinite(distanceMi)) return false;
  switch (bucket) {
    case 'lt50':
      return distanceMi < 50;
    case '50-100':
      return distanceMi >= 50 && distanceMi < 100;
    case '100-200':
      return distanceMi >= 100 && distanceMi < 200;
    case '200p':
      return distanceMi >= 200;
  }
}

export function deriveSurfaceKind(summary: {
  surface_kind?: string | null;
  category?: string | null;
  safety?: { unpaved_mi?: number | null } | null;
  distance_mi?: number | null;
}): SurfaceFilter {
  if (summary.surface_kind === 'dirt') return 'dirt';
  if (summary.surface_kind === 'paved') return 'paved';
  if ((summary.category ?? '').toLowerCase().includes('dirt')) return 'dirt';
  const unp = summary.safety?.unpaved_mi;
  const dist = summary.distance_mi;
  if (unp != null && dist != null && dist > 0 && unp / dist >= 0.25) return 'dirt';
  return 'paved';
}

export function normalizePlaceTown(address?: string | null): string | null {
  if (!address) return null;
  let s = address.trim();
  if (!s) return null;
  s = s.replace(/^near\s+/i, '');
  const parts = s.split(',').map((p) => p.trim()).filter(Boolean);
  if (parts.length >= 2) {
    const candidate = parts.length >= 3 ? parts[parts.length - 2] : parts[0];
    const clean = candidate.replace(/\s+\d{5}(-\d{4})?$/, '').trim();
    if (clean && !/^\d/.test(clean) && !/^[A-Z]{2}$/.test(clean)) return clean;
    if (parts[0] && !/^\d/.test(parts[0])) return parts[0];
  }
  return parts[0]?.replace(/\s+TX$/i, '').trim() || null;
}

export interface UnifiedRouteCriteria {
  query?: string;
  distBucket?: DistanceBucket | null;
  characters?: RideCharacter[];
  surface?: SurfaceFilter | null;
  origin?: Coordinate | null;
  radiusMi?: RadiusMi | null;
  state?: string | null;
}

export interface UnifiedPlaceCriteria {
  query?: string;
  placeCategories?: string[];
  town?: string | null;
  origin?: Coordinate | null;
  radiusMi?: RadiusMi | null;
  state?: string | null;
}

export function summaryDistanceMi(
  summary: Pick<CatalogSummary, 'point' | 'bounds'>,
  origin: Coordinate,
): number {
  const [lon, lat] = origin;
  if (summary.point && summary.point.length >= 2) {
    return haversineDistanceMi(lon, lat, summary.point[0], summary.point[1]);
  }
  const cLon = (summary.bounds[0] + summary.bounds[2]) / 2;
  const cLat = (summary.bounds[1] + summary.bounds[3]) / 2;
  return haversineDistanceMi(lon, lat, cLon, cLat);
}

export function matchesTokens(searchText: string, query?: string): boolean {
  const raw = (query ?? '').trim().toLowerCase();
  if (!raw) return true;
  const tokens = raw.split(/\s+/).filter(Boolean);
  const hay = searchText.toLowerCase();
  return tokens.every((t) => hay.includes(t));
}

export function filterRoutes(
  routes: CatalogSummary[],
  criteria: UnifiedRouteCriteria,
): CatalogSummary[] {
  const matched = routes.filter((r) => {
    if (!matchesTokens(r.search_text, criteria.query)) return false;
    if (criteria.distBucket && !matchesDistanceBucket(r.distance_mi, criteria.distBucket)) {
      return false;
    }
    if (criteria.characters && criteria.characters.length > 0) {
      const lvl = r.curviness?.level?.toLowerCase() as RideCharacter | undefined;
      if (!lvl || !criteria.characters.includes(lvl)) return false;
    }
    if (criteria.surface) {
      if (deriveSurfaceKind(r) !== criteria.surface) return false;
    }
    if (criteria.state) {
      const target = criteria.state.toLowerCase();
      const primary = (r.state ?? '').toLowerCase();
      const list = (r.states ?? []).map((s) => s.toLowerCase());
      if (primary !== target && !list.includes(target)) return false;
    }
    if (criteria.origin && criteria.radiusMi) {
      if (summaryDistanceMi(r, criteria.origin) > criteria.radiusMi) return false;
    }
    return true;
  });
  if (criteria.origin) {
    const o = criteria.origin;
    matched.sort((a, b) => summaryDistanceMi(a, o) - summaryDistanceMi(b, o));
  }
  return matched;
}

export function filterPlaces(
  places: CatalogSummary[],
  criteria: UnifiedPlaceCriteria,
): CatalogSummary[] {
  const matched = places.filter((p) => {
    if (!matchesTokens(`${p.search_text} ${p.address ?? ''} ${p.town ?? ''}`, criteria.query)) {
      return false;
    }
    if (criteria.placeCategories && criteria.placeCategories.length > 0) {
      const cat = (p.place_category ?? '').toLowerCase();
      if (!criteria.placeCategories.some((c) => c.toLowerCase() === cat)) return false;
    }
    if (criteria.town) {
      const t = (p.town ?? normalizePlaceTown(p.address) ?? '').toLowerCase();
      if (t !== criteria.town.toLowerCase()) return false;
    }
    if (criteria.state) {
      const target = criteria.state.toLowerCase();
      const primary = (p.state ?? '').toLowerCase();
      const list = (p.states ?? []).map((s) => s.toLowerCase());
      if (primary !== target && !list.includes(target)) return false;
    }
    if (criteria.origin && criteria.radiusMi) {
      if (summaryDistanceMi(p, criteria.origin) > criteria.radiusMi) return false;
    }
    return true;
  });
  if (criteria.origin) {
    const o = criteria.origin;
    matched.sort((a, b) => summaryDistanceMi(a, o) - summaryDistanceMi(b, o));
  }
  return matched;
}

export interface CountedOption<T extends string = string> {
  value: T;
  label: string;
  count: number;
  disabled: boolean;
}

export function countRouteOptions(
  routes: CatalogSummary[],
  criteria: UnifiedRouteCriteria,
) {
  const distOptions: CountedOption<DistanceBucket>[] = DISTANCE_BUCKET_OPTIONS.map((opt) => {
    const count = filterRoutes(routes, { ...criteria, distBucket: opt.value }).length;
    return { ...opt, count, disabled: count === 0 };
  });
  const charOptions: CountedOption<RideCharacter>[] = RIDE_CHARACTER_OPTIONS.map((opt) => {
    const count = filterRoutes(routes, { ...criteria, characters: [opt.value] }).length;
    return { ...opt, count, disabled: count === 0 };
  });
  const surfaceOptions: CountedOption<SurfaceFilter>[] = SURFACE_OPTIONS.map((opt) => {
    const count = filterRoutes(routes, { ...criteria, surface: opt.value }).length;
    return { ...opt, count, disabled: count === 0 };
  });
  return { distOptions, charOptions, surfaceOptions };
}
