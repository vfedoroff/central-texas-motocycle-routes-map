import { DEFAULT_LAYER_STATE } from './state';
import type { Coordinate, ObjectKey } from './types';

export type DistanceBucket = 'lt50' | '50-100' | '100-200' | '200p';
export type RideCharacter = 'twisty' | 'technical' | 'flowing' | 'cruising';
export type SurfaceFilter = 'paved' | 'dirt';
export type UrlTab = 'routes' | 'places' | 'alerts' | 'fuel' | 'repair';

export const RADIUS_OPTIONS_MI = [10, 25, 50, 100] as const;
export type RadiusMi = (typeof RADIUS_OPTIONS_MI)[number];

export interface LayerFlags {
  routes: boolean;
  places: boolean;
  conditions: boolean;
  fuel: boolean;
  repair: boolean;
  deadZones: boolean;
}

export interface MapViewportCenter {
  lat: number;
  lng: number;
  zoom: number;
}

export interface ParsedMapUrlState {
  viewport: MapViewportCenter | null;
  tab: UrlTab | null;
  layers: LayerFlags | null;
  query: string;
  zip: string | null;
  near: Coordinate | null; // [lon, lat]
  radiusMi: RadiusMi | null;
  distBucket: DistanceBucket | null;
  characters: RideCharacter[];
  surface: SurfaceFilter | null;
  placeCategories: string[];
  town: string | null;
  selection: ObjectKey | null;
}

const VALID_DIST: ReadonlySet<string> = new Set(['lt50', '50-100', '100-200', '200p']);
const VALID_CHAR: ReadonlySet<string> = new Set(['twisty', 'technical', 'flowing', 'cruising']);
const VALID_SURFACE: ReadonlySet<string> = new Set(['paved', 'dirt']);
const VALID_RADII: ReadonlySet<number> = new Set(RADIUS_OPTIONS_MI);

function parseFinite(raw: string | null): number | null {
  if (!raw || !raw.trim()) return null;
  const n = Number(raw);
  return Number.isFinite(n) ? n : null;
}

function parseList(raw: string | null): string[] {
  if (!raw) return [];
  return raw
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
}

export function parseUrlTab(raw: string | null): UrlTab | null {
  if (!raw) return null;
  switch (raw.toLowerCase()) {
    case 'routes':
    case 'rides':
      return 'routes';
    case 'places':
    case 'stops':
      return 'places';
    case 'alerts':
    case 'conditions':
      return 'alerts';
    case 'fuel':
      return 'fuel';
    case 'repair':
      return 'repair';
    default:
      return null;
  }
}

export function parseLayersParam(raw: string | null): LayerFlags | null {
  if (raw === null) return null;
  const active = new Set(parseList(raw).map((s) => s.toLowerCase()));
  return {
    routes: active.has('routes'),
    places: active.has('places'),
    conditions: active.has('alerts') || active.has('conditions'),
    fuel: active.has('fuel'),
    repair: active.has('repair'),
    deadZones: active.has('nocell') || active.has('deadzones') || active.has('dead_zones'),
  };
}

export function serializeLayersParam(layers: LayerFlags): string | null {
  const isDefault =
    layers.routes === DEFAULT_LAYER_STATE.routes &&
    layers.places === DEFAULT_LAYER_STATE.places &&
    layers.conditions === DEFAULT_LAYER_STATE.conditions &&
    layers.fuel === DEFAULT_LAYER_STATE.fuel &&
    layers.repair === DEFAULT_LAYER_STATE.repair &&
    layers.deadZones === DEFAULT_LAYER_STATE.deadZones;
  if (isDefault) return null;
  const list: string[] = [];
  if (layers.routes) list.push('routes');
  if (layers.places) list.push('places');
  if (layers.conditions) list.push('alerts');
  if (layers.fuel) list.push('fuel');
  if (layers.repair) list.push('repair');
  if (layers.deadZones) list.push('nocell');
  return list.join(',');
}

export function parseMapUrlState(search: string): ParsedMapUrlState {
  const params = new URLSearchParams(search);
  const lat = parseFinite(params.get('lat'));
  const lng = parseFinite(params.get('lng'));
  const z = parseFinite(params.get('z'));
  const viewport =
    lat !== null && lng !== null && z !== null && lat >= -90 && lat <= 90 && lng >= -180 && lng <= 180
      ? { lat, lng, zoom: Math.max(2, Math.min(20, z)) }
      : null;

  const rawZip = params.get('zip')?.trim() ?? '';
  const zip = /^\d{5}$/.test(rawZip) ? rawZip : null;

  let near: Coordinate | null = null;
  const rawNear = params.get('near');
  if (rawNear) {
    const [nLatStr, nLngStr] = rawNear.split(',');
    const nLat = parseFinite(nLatStr);
    const nLng = parseFinite(nLngStr);
    if (nLat !== null && nLng !== null) {
      near = [nLng, nLat];
    }
  }

  const rawRadius = parseFinite(params.get('radius'));
  const radiusMi =
    rawRadius !== null && VALID_RADII.has(rawRadius) ? (rawRadius as RadiusMi) : null;

  const rawDist = params.get('dist')?.trim().toLowerCase() ?? '';
  const distBucket = VALID_DIST.has(rawDist) ? (rawDist as DistanceBucket) : null;

  const characters = parseList(params.get('char'))
    .map((c) => c.toLowerCase())
    .filter((c): c is RideCharacter => VALID_CHAR.has(c));

  const rawSurface = params.get('surface')?.trim().toLowerCase() ?? '';
  const surface = VALID_SURFACE.has(rawSurface) ? (rawSurface as SurfaceFilter) : null;

  const placeCategories = parseList(params.get('pcat')).map((c) => c.toLowerCase());
  const town = params.get('town')?.trim() || null;

  const kind = params.get('kind');
  const id = params.get('id');
  const selection: ObjectKey | null =
    (kind === 'route' || kind === 'place' || kind === 'road') && id
      ? { kind: kind as ObjectKey['kind'], id }
      : null;

  return {
    viewport,
    tab: parseUrlTab(params.get('tab')),
    layers: parseLayersParam(params.get('layers')),
    query: params.get('q') ?? '',
    zip,
    near,
    radiusMi,
    distBucket,
    characters,
    surface,
    placeCategories,
    town,
    selection,
  };
}

export interface SerializeMapUrlInput {
  viewport?: MapViewportCenter | null;
  tab?: UrlTab | null;
  layers?: LayerFlags | null;
  query?: string;
  zip?: string | null;
  near?: Coordinate | null;
  radiusMi?: RadiusMi | null;
  distBucket?: DistanceBucket | null;
  characters?: RideCharacter[];
  surface?: SurfaceFilter | null;
  placeCategories?: string[];
  town?: string | null;
  selection?: ObjectKey | null;
}

export function serializeMapUrlParams(input: SerializeMapUrlInput): URLSearchParams {
  const params = new URLSearchParams();
  if (input.viewport) {
    params.set('lat', input.viewport.lat.toFixed(4));
    params.set('lng', input.viewport.lng.toFixed(4));
    params.set('z', input.viewport.zoom.toFixed(2));
  }
  if (input.selection) {
    params.set('kind', input.selection.kind);
    params.set('id', input.selection.id);
  }
  if (input.tab && input.tab !== 'routes') {
    params.set('tab', input.tab);
  }
  if (input.layers) {
    const layersStr = serializeLayersParam(input.layers);
    if (layersStr !== null) {
      params.set('layers', layersStr);
    }
  }
  if (input.query && input.query.trim()) {
    params.set('q', input.query.trim());
  }
  if (input.zip) {
    params.set('zip', input.zip);
  } else if (input.near) {
    params.set('near', `${input.near[1].toFixed(4)},${input.near[0].toFixed(4)}`);
  }
  if ((input.zip || input.near) && input.radiusMi) {
    params.set('radius', String(input.radiusMi));
  }
  if (input.distBucket) {
    params.set('dist', input.distBucket);
  }
  if (input.characters && input.characters.length > 0) {
    params.set('char', input.characters.join(','));
  }
  if (input.surface) {
    params.set('surface', input.surface);
  }
  if (input.placeCategories && input.placeCategories.length > 0) {
    params.set('pcat', input.placeCategories.join(','));
  }
  if (input.town) {
    params.set('town', input.town);
  }
  return params;
}

export function buildMapHref(input: SerializeMapUrlInput): string {
  const qs = serializeMapUrlParams(input).toString();
  return qs ? `/map/?${qs}` : '/map/';
}
