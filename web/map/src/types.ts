export type ObjectKind = 'route' | 'place' | 'road';

export interface ObjectKey {
  kind: ObjectKind;
  id: string;
}

export function objectKeyStr(key: ObjectKey): string {
  return `${key.kind}:${key.id}`;
}

export function objectKeyEq(a: ObjectKey | null, b: ObjectKey | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.kind === b.kind && a.id === b.id;
}

export function compareObjectKeys(a: ObjectKey, b: ObjectKey): number {
  const kindOrder: Record<ObjectKind, number> = { route: 0, road: 1, place: 2 };
  if (a.kind !== b.kind) {
    return kindOrder[a.kind] - kindOrder[b.kind];
  }
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

export type Bounds = [number, number, number, number];
export type Coordinate = [number, number];
export type RouteType = 'loop' | 'corridor';

export type PlaceCategory =
  | 'viewpoint'
  | 'food'
  | 'landmark'
  | 'stop'
  | 'nature'
  | 'history'
  | 'film'
  | 'other';

export interface RouteCurviness {
  total_turns: number;
  turns_per_mile: number;
  sweepers: number;
  medium_turns: number;
  tight_turns: number;
  hairpins: number;
  twisty_pct: number;
  longest_straight_mi: number;
  peak_5mi_turns_per_mile: number;
  score: number;
  level: 'cruising' | 'flowing' | 'twisty' | 'technical';
}

export interface ElevationSample {
  distance_mi: number;
  elevation_ft: number;
}

export interface RouteElevationSummary {
  gain_ft: number;
  gain_per_mile_ft: number;
  min_ft: number;
  max_ft: number;
  max_grade_pct: number;
}

export interface RouteElevation {
  gain_ft: number;
  loss_ft: number;
  gain_per_mile_ft: number;
  min_ft: number;
  max_ft: number;
  relief_ft: number;
  max_grade_pct: number;
  profile: ElevationSample[];
  source: string;
  updated_on: string;
}

export interface RouteSafetySummary {
  max_fuel_gap_mi?: number | null;
  fuel_stop_count?: number | null;
  unpaved_mi?: number | null;
  low_water_crossing_count?: number | null;
  no_service_mi?: number | null;
  longest_dead_zone_mi?: number | null;
}

export interface RouteFuelStop {
  osm_id?: string | null;
  name: string;
  brand?: string | null;
  address?: string | null;
  coordinates: Coordinate;
  mile: number;
  off_route_mi: number;
  description?: string | null;
  note?: string | null;
  place_url?: string | null;
  maps_url: string;
  source: string;
}

export interface RouteFuel {
  stop_count: number;
  max_gap_mi: number;
  max_gap_start_mi: number;
  max_gap_end_mi: number;
  stops: RouteFuelStop[];
  source: string;
  updated_on: string;
}

export interface UnpavedSegment {
  start_mi: number;
  end_mi: number;
  length_mi: number;
  surface: string;
  road_name?: string | null;
}

export interface RouteSurface {
  unpaved_mi: number;
  unpaved_pct: number;
  unpaved_segments: UnpavedSegment[];
  source: string;
  updated_on: string;
}

export interface WaterCrossing {
  osm_id?: string | null;
  coordinates: Coordinate;
  mile: number;
  name?: string | null;
  note?: string | null;
  source: string;
}

export interface RouteWaterCrossings {
  count: number;
  crossings: WaterCrossing[];
  source: string;
  updated_on: string;
}

export interface DeadZoneSegment {
  start_mi: number;
  end_mi: number;
  length_mi: number;
  severity: string;
  coordinates: Coordinate[];
}

export interface RouteCoverage {
  no_service_mi: number;
  no_service_pct: number;
  longest_dead_zone_mi: number;
  weak_signal_mi: number;
  dead_zones: DeadZoneSegment[];
  source: string;
  source_url: string;
  updated_on: string;
}

export interface PhotoVariant {
  url: string;
  width: number;
  height: number;
}

export interface OutputPhoto {
  alt: string;
  credit: string;
  rights: string;
  variants: PhotoVariant[];
}

export interface RelatedObject {
  key: ObjectKey;
  title: string;
  page_url: string;
}

export interface StopDetail {
  key: ObjectKey;
  title: string;
  page_url: string;
  coordinates: Coordinate;
  note?: string | null;
}

export interface NearbyPlace {
  key: ObjectKey;
  title: string;
  page_url: string;
  coordinates: Coordinate;
  distance_m: number;
}

export interface CatalogSummary {
  key: ObjectKey;
  title: string;
  summary: string;
  tags?: string[];
  search_text: string;
  bounds: Bounds;
  point?: Coordinate | null;
  category?: string | null;
  place_category?: PlaceCategory | null;
  color?: string | null;
  distance_mi?: number | null;
  curviness?: RouteCurviness | null;
  elevation?: RouteElevationSummary | null;
  safety?: RouteSafetySummary | null;
  address?: string | null;
  town?: string | null;
  surface_kind?: 'paved' | 'dirt' | null;
  estimated_ride_time_min?: number | null;
  route_type?: RouteType | null;
  start_label?: string | null;
  state?: string | null;
  states?: string[];
  region?: string | null;
  overview_url?: string | null;
  detail_url?: string | null;
  geometry_url?: string | null;
  page_url?: string | null;
  gpx_url?: string | null;
}

export interface CatalogIndex {
  schema_version: number;
  objects: CatalogSummary[];
}

export interface NavigationLink {
  label: string;
  url: string;
  mode: string;
}

export interface AuthorNote {
  visit_status: string;
  visited_on?: string | null;
  recommendation?: string | null;
  text: string;
  updated_on: string;
}

export interface SourceRef {
  title: string;
  url: string;
  accessed_on: string;
}

export interface ObjectDetail {
  schema_version: number;
  key: ObjectKey;
  title: string;
  summary: string;
  body_html: string;
  body_markdown: string;
  tags: string[];
  sources: SourceRef[];
  photos?: OutputPhoto[];
  related?: RelatedObject[];
  stops?: StopDetail[];
  nearby_places?: NearbyPlace[];
  bounds?: Bounds;
  coordinates?: Coordinate | null;
  distance_mi?: number | null;
  curviness?: RouteCurviness | null;
  elevation?: RouteElevation | null;
  fuel?: RouteFuel | null;
  surface?: RouteSurface | null;
  water_crossings?: RouteWaterCrossings | null;
  coverage?: RouteCoverage | null;
  category?: string | null;
  color?: string | null;
  waypoints?: string[] | null;
  via?: string | null;
  route_type?: RouteType | null;
  start_label?: string | null;
  surface_kind?: 'paved' | 'dirt' | null;
  estimated_ride_time_min?: number | null;
  place_category?: PlaceCategory | null;
  address?: string | null;
  town?: string | null;
  hours?: string | null;
  phone?: string | null;
  website?: string | null;
  nearby_routes?: Array<{
    key: ObjectKey;
    title: string;
    page_url: string;
    color: string;
    distance_label: string;
    relation_label: string;
  }>;
  photos_url?: string | null;
  author_note?: AuthorNote | null;
  navigation_links: NavigationLink[];
  geometry_url?: string | null;
  gpx_url?: string | null;
  gpx_route_url?: string | null;
  state?: string | null;
  states?: string[];
  region?: string | null;
}

export interface CatalogConfig {
  environment: string;
  api_base_url?: string | null;
  advisories_version?: string | null;
  analytics?: {
    enabled: boolean;
    measurement_id?: string | null;
    production_host: string;
  };
}

export interface RoadCondition {
  id: string;
  road: string;
  type: string;
  severity: string;
  seal: boolean;
  from: string;
  to: string;
  desc: string;
  detour: boolean;
  lat?: number | null;
  lon?: number | null;
  route_ids: string[];
  source?: string;
  source_label?: string;
  source_url?: string | null;
  verified_on?: string;
  valid_until?: string;
}

export interface ConditionsPayload {
  schema_version: number;
  updated_at?: string;
  updated_label?: string;
  source?: string;
  stale?: boolean;
  total: number;
  alerts: RoadCondition[];
  features?: unknown[];
}

export interface FuelStop {
  name: string;
  brand?: string | null;
  address?: string | null;
  coordinates: Coordinate;
  mile: number;
  off_route_mi: number;
  maps_url: string;
  note?: string | null;
}

export interface RepairShopProperties {
  id: string;
  name: string;
  address: string;
  phone: string;
  hours: string;
  tire_service: string;
  website?: string | null;
}

export type PackStatus =
  | 'not_downloaded'
  | 'downloading'
  | 'downloaded'
  | 'outdated'
  | 'incomplete';
