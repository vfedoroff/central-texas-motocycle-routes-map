export interface TagDef {
  id: string;
  label: string;
  color: string;
}

export const ROUTE_TAG_OPTIONS: readonly TagDef[] = [
  { id: 'paved', label: 'Paved', color: '#1e3a8a' },
  { id: 'dirt', label: 'Dirt', color: '#92400e' },
];

export const PLACE_TAG_OPTIONS: readonly TagDef[] = [
  { id: 'landmarks', label: 'Landmarks & History', color: '#7c3aed' },
  { id: 'views', label: 'Views & Nature', color: '#16a34a' },
  { id: 'stops', label: 'Fuel & Stops', color: '#d97706' },
  { id: 'food', label: 'Food & Drink', color: '#ea580c' },
];

const ROUTE_TAG_MAP = new Map(ROUTE_TAG_OPTIONS.map((t) => [t.id, t]));
const PLACE_TAG_MAP = new Map(PLACE_TAG_OPTIONS.map((t) => [t.id, t]));

export function isCanonicalRouteTag(id: string): boolean {
  return ROUTE_TAG_MAP.has(id.trim().toLowerCase());
}

export function isCanonicalPlaceTag(id: string): boolean {
  return PLACE_TAG_MAP.has(id.trim().toLowerCase());
}

export function routeTagLabel(id?: string | null): string {
  const norm = (id ?? '').trim().toLowerCase();
  return ROUTE_TAG_MAP.get(norm)?.label ?? (id ?? '');
}

export function placeTagLabel(id?: string | null): string {
  const norm = (id ?? '').trim().toLowerCase();
  return PLACE_TAG_MAP.get(norm)?.label ?? (id ?? '');
}

export function routeTagColor(id?: string | null): string {
  const norm = (id ?? '').trim().toLowerCase();
  return ROUTE_TAG_MAP.get(norm)?.color ?? '#1e3a8a';
}

export function placeTagColor(id?: string | null): string {
  const norm = (id ?? '').trim().toLowerCase();
  return PLACE_TAG_MAP.get(norm)?.color ?? '#2563eb';
}

export function routeCanonicalTags(tags?: readonly string[] | null): string[] {
  const out: string[] = [];
  for (const raw of tags ?? []) {
    const id = raw.trim().toLowerCase();
    if (isCanonicalRouteTag(id) && !out.includes(id)) {
      out.push(id);
    }
  }
  return out;
}

export function placeCanonicalTags(tags?: readonly string[] | null): string[] {
  const out: string[] = [];
  for (const raw of tags ?? []) {
    const id = raw.trim().toLowerCase();
    if (isCanonicalPlaceTag(id) && !out.includes(id)) {
      out.push(id);
    }
  }
  return out;
}

export function primaryRouteTag(tags?: readonly string[] | null, surfaceKind?: string | null): string {
  const canon = routeCanonicalTags(tags);
  if (canon.length > 0) return canon[0];
  if (surfaceKind === 'dirt') return 'dirt';
  return 'paved';
}

export function primaryPlaceTag(tags?: readonly string[] | null): string {
  const canon = placeCanonicalTags(tags);
  return canon[0] ?? 'stops';
}

export function isDirtTags(tags?: readonly string[] | null, surfaceKind?: string | null): boolean {
  if (surfaceKind === 'dirt') return true;
  return routeCanonicalTags(tags).includes('dirt');
}

export function formatPlaceTagLabels(tags?: readonly string[] | null): string {
  return placeCanonicalTags(tags)
    .map((id) => placeTagLabel(id))
    .join(' · ');
}

export function mapLegacyCategoryToTag(raw: string): string | null {
  switch (raw.trim().toLowerCase()) {
    case 'paved':
    case 'dirt':
    case 'landmarks':
    case 'views':
    case 'stops':
    case 'food':
      return raw.trim().toLowerCase();
    case 'dirt roads':
      return 'dirt';
    case 'viewpoint':
    case 'nature':
      return 'views';
    case 'history':
    case 'landmark':
    case 'film':
      return 'landmarks';
    case 'stop':
    case 'other':
    case 'fuel':
      return 'stops';
    default:
      return null;
  }
}
