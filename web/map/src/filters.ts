import { haversineDistanceMi } from './nearMe';
import {
  PLACE_TAG_OPTIONS,
  ROUTE_TAG_OPTIONS,
  placeCanonicalTags,
  routeCanonicalTags,
} from './tags';
import type { CatalogSummary, Coordinate } from './types';
import type { RadiusMi } from './urlState';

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
  tags?: string[];
  origin?: Coordinate | null;
  radiusMi?: RadiusMi | null;
  state?: string | null;
}

export interface UnifiedPlaceCriteria {
  query?: string;
  tags?: string[];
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
  const required = criteria.tags?.map((t) => t.toLowerCase()) ?? [];
  const matched = routes.filter((r) => {
    if (!matchesTokens(r.search_text, criteria.query)) return false;
    if (required.length > 0) {
      const rTags = routeCanonicalTags(r.tags);
      if (!required.every((t) => rTags.includes(t))) return false;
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
  const required = criteria.tags?.map((t) => t.toLowerCase()) ?? [];
  const matched = places.filter((p) => {
    if (!matchesTokens(`${p.search_text} ${p.address ?? ''} ${p.town ?? ''}`, criteria.query)) {
      return false;
    }
    if (required.length > 0) {
      const pTags = placeCanonicalTags(p.tags);
      if (!required.every((t) => pTags.includes(t))) return false;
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
  color?: string;
  count: number;
  disabled: boolean;
}

export function countRouteTagOptions(
  routes: CatalogSummary[],
  criteria: UnifiedRouteCriteria,
): CountedOption[] {
  return ROUTE_TAG_OPTIONS.map((opt) => {
    const count = filterRoutes(routes, { ...criteria, tags: [opt.id] }).length;
    return { value: opt.id, label: opt.label, color: opt.color, count, disabled: count === 0 };
  });
}

export function countPlaceTagOptions(
  places: CatalogSummary[],
  criteria: UnifiedPlaceCriteria,
): CountedOption[] {
  return PLACE_TAG_OPTIONS.map((opt) => {
    const nextTags = criteria.tags?.includes(opt.id)
      ? criteria.tags
      : [...(criteria.tags ?? []), opt.id];
    const count = filterPlaces(places, { ...criteria, tags: nextTags }).length;
    return { value: opt.id, label: opt.label, color: opt.color, count, disabled: count === 0 };
  });
}
