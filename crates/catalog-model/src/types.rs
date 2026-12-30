use serde::{Deserialize, Deserializer, Serialize};

pub type Bounds = [f64; 4];
pub type Coordinate = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Route,
    Road,
    Place,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectKey {
    pub kind: ObjectKind,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Forward,
    Reverse,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdgeId {
    pub way_id: i64,
    pub segment_index: u32,
    pub direction: Direction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Review,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub key: Option<ObjectKey>,
    pub file: String,
    pub json_pointer: Option<String>,
    pub coordinate_range: Option<[usize; 2]>,
    pub edge_id: Option<EdgeId>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    pub url: String,
    pub accessed_on: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Photo {
    pub path: String,
    pub alt: String,
    pub credit: String,
    pub rights: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisitStatus {
    Planned,
    Visited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recommendation {
    Recommend,
    Mixed,
    NotRecommended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorNote {
    pub visit_status: VisitStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visited_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<Recommendation>,
    pub text: String,
    pub updated_on: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceCategory {
    Viewpoint,
    Food,
    Landmark,
    Stop,
    Nature,
    History,
    Film,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteType {
    Loop,
    Corridor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurvinessLevel {
    Cruising,
    Flowing,
    Twisty,
    Technical,
}

impl CurvinessLevel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Cruising => "Cruising",
            Self::Flowing => "Flowing",
            Self::Twisty => "Twisty",
            Self::Technical => "Technical",
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::Cruising => "cruising",
            Self::Flowing => "flowing",
            Self::Twisty => "twisty",
            Self::Technical => "technical",
        }
    }
}

impl std::fmt::Display for CurvinessLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.slug())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteCurviness {
    pub total_turns: u32,
    pub turns_per_mile: f64,
    pub sweepers: u32,
    pub medium_turns: u32,
    pub tight_turns: u32,
    pub hairpins: u32,
    pub twisty_pct: f64,
    pub longest_straight_mi: f64,
    pub peak_5mi_turns_per_mile: f64,
    pub score: f64,
    pub level: CurvinessLevel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElevationSample {
    pub distance_mi: f64,
    pub elevation_ft: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteElevationSummary {
    pub gain_ft: u32,
    pub gain_per_mile_ft: f64,
    pub min_ft: i32,
    pub max_ft: i32,
    pub max_grade_pct: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteElevation {
    pub gain_ft: u32,
    pub loss_ft: u32,
    pub gain_per_mile_ft: f64,
    pub min_ft: i32,
    pub max_ft: i32,
    pub relief_ft: u32,
    pub max_grade_pct: f64,
    #[serde(default)]
    pub profile: Vec<ElevationSample>,
    pub source: String,
    pub updated_on: String,
}

impl RouteElevation {
    pub fn summary(&self) -> RouteElevationSummary {
        RouteElevationSummary {
            gain_ft: self.gain_ft,
            gain_per_mile_ft: self.gain_per_mile_ft,
            min_ft: self.min_ft,
            max_ft: self.max_ft,
            max_grade_pct: self.max_grade_pct,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FuelStop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osm_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub coordinates: Coordinate,
    pub mile: f64,
    pub off_route_mi: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_url: Option<String>,
    pub maps_url: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteFuel {
    pub stop_count: u32,
    pub max_gap_mi: f64,
    pub max_gap_start_mi: f64,
    pub max_gap_end_mi: f64,
    #[serde(default)]
    pub stops: Vec<FuelStop>,
    pub source: String,
    pub updated_on: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnpavedSegment {
    pub start_mi: f64,
    pub end_mi: f64,
    pub length_mi: f64,
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub road_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteSurface {
    pub unpaved_mi: f64,
    pub unpaved_pct: f64,
    #[serde(default)]
    pub unpaved_segments: Vec<UnpavedSegment>,
    pub source: String,
    pub updated_on: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaterCrossing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osm_id: Option<String>,
    pub coordinates: Coordinate,
    pub mile: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteWaterCrossings {
    pub count: u32,
    #[serde(default)]
    pub crossings: Vec<WaterCrossing>,
    pub source: String,
    pub updated_on: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeadZoneSegment {
    pub start_mi: f64,
    pub end_mi: f64,
    pub length_mi: f64,
    /// "no_service" (no 4G/5G from any carrier) or "weak" (outdoor-stationary only / single carrier)
    pub severity: String,
    #[serde(default)]
    pub coordinates: Vec<Coordinate>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteCoverage {
    pub no_service_mi: f64,
    pub no_service_pct: f64,
    pub longest_dead_zone_mi: f64,
    pub weak_signal_mi: f64,
    #[serde(default)]
    pub dead_zones: Vec<DeadZoneSegment>,
    pub source: String,
    pub source_url: String,
    pub updated_on: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RouteSafetySummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fuel_gap_mi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel_stop_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpaved_mi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_water_crossing_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_service_mi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longest_dead_zone_mi: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    Paved,
}

impl std::fmt::Display for VisitStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Planned => write!(f, "planned"),
            Self::Visited => write!(f, "visited"),
        }
    }
}

impl std::fmt::Display for Recommendation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Recommend => write!(f, "recommend"),
            Self::Mixed => write!(f, "mixed"),
            Self::NotRecommended => write!(f, "not_recommended"),
        }
    }
}

impl std::fmt::Display for PlaceCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Viewpoint => write!(f, "viewpoint"),
            Self::Food => write!(f, "food"),
            Self::Landmark => write!(f, "landmark"),
            Self::Stop => write!(f, "stop"),
            Self::Nature => write!(f, "nature"),
            Self::History => write!(f, "history"),
            Self::Film => write!(f, "film"),
            Self::Other => write!(f, "other"),
        }
    }
}

impl std::fmt::Display for RouteType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Loop => write!(f, "loop"),
            Self::Corridor => write!(f, "corridor"),
        }
    }
}

impl std::fmt::Display for Surface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Paved => write!(f, "paved"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavigationJunction {
    pub node_id: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinates: Option<Coordinate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredStop {
    pub place_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn nonempty_sources<'de, D>(deserializer: D) -> Result<Vec<Source>, D::Error>
where
    D: Deserializer<'de>,
{
    let sources = Vec::<Source>::deserialize(deserializer)?;
    if sources.is_empty() {
        return Err(serde::de::Error::custom(
            "surface_evidence must be nonempty",
        ));
    }
    Ok(sources)
}

fn nonempty_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    if value.trim().is_empty() {
        return Err(serde::de::Error::custom("value must be nonempty"));
    }
    Ok(value)
}

fn nonempty_strings<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let values = Vec::<String>::deserialize(deserializer)?;
    if values.is_empty() || values.iter().any(|value| value.trim().is_empty()) {
        return Err(serde::de::Error::custom(
            "list must contain nonempty values",
        ));
    }
    Ok(values)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredPlace {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub body_markdown: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub photos: Vec<Photo>,
    #[serde(default)]
    pub related: Vec<ObjectKey>,
    #[serde(default)]
    pub updated_on: Option<String>,
    #[serde(default)]
    pub author_note: Option<AuthorNote>,
    pub place_category: PlaceCategory,
    pub coordinates: Coordinate,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub google_place_id: Option<String>,
    #[serde(default)]
    pub photos_url: Option<String>,
    #[serde(default)]
    pub hours: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteSurfaceKind {
    Paved,
    Dirt,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredRoad {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub body_markdown: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub photos: Vec<Photo>,
    #[serde(default)]
    pub related: Vec<ObjectKey>,
    #[serde(default)]
    pub updated_on: Option<String>,
    #[serde(default)]
    pub author_note: Option<AuthorNote>,
    pub geometry_path: String,
    pub surface: Surface,
    #[serde(deserialize_with = "nonempty_sources")]
    pub surface_evidence: Vec<Source>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredRoute {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub body_markdown: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub photos: Vec<Photo>,
    #[serde(default)]
    pub related: Vec<ObjectKey>,
    #[serde(default)]
    pub updated_on: Option<String>,
    #[serde(default)]
    pub author_note: Option<AuthorNote>,
    pub category: String,
    pub color: String,
    pub distance_mi: f64,
    #[serde(deserialize_with = "nonempty_strings")]
    pub waypoints: Vec<String>,
    #[serde(deserialize_with = "nonempty_string")]
    pub via: String,
    pub geometry_path: String,
    pub route_type: RouteType,
    #[serde(default)]
    pub surface: Option<RouteSurfaceKind>,
    #[serde(default)]
    pub navigation_junctions: Vec<NavigationJunction>,
    #[serde(default)]
    pub stops: Vec<AuthoredStop>,
}

#[cfg(feature = "native")]
#[derive(Clone, Debug)]
pub struct Catalog {
    pub objects: Vec<CatalogObject>,
}

#[cfg(feature = "native")]
#[derive(Clone, Debug)]
pub struct CatalogObject {
    pub schema_version: u32,
    pub source_path: String,
    pub key: ObjectKey,
    pub title: String,
    pub summary: String,
    pub body_markdown: String,
    pub tags: Vec<String>,
    pub sources: Vec<Source>,
    pub photos: Vec<Photo>,
    pub related: Vec<ObjectKey>,
    pub updated_on: Option<String>,
    pub author_note: Option<AuthorNote>,
    pub payload: CatalogPayload,
    pub geometry: Option<Vec<Coordinate>>,
}

#[cfg(feature = "native")]
#[derive(Clone, Debug)]
pub enum CatalogPayload {
    Route {
        category: String,
        color: String,
        distance_mi: f64,
        waypoints: Vec<String>,
        via: String,
        geometry_path: String,
        route_type: RouteType,
        surface: Option<RouteSurfaceKind>,
        navigation_junctions: Vec<NavigationJunction>,
        stops: Vec<AuthoredStop>,
    },
    Road {
        geometry_path: String,
        surface: Surface,
        surface_evidence: Vec<Source>,
    },
    Place {
        place_category: PlaceCategory,
        coordinates: Coordinate,
        address: Option<String>,
        google_place_id: Option<String>,
        photos_url: Option<String>,
        hours: Option<String>,
        phone: Option<String>,
        website: Option<String>,
    },
}

#[cfg(feature = "native")]
impl From<AuthoredPlace> for CatalogObject {
    fn from(value: AuthoredPlace) -> Self {
        Self {
            schema_version: value.schema_version,
            source_path: String::new(),
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: value.id,
            },
            title: value.title,
            summary: value.summary,
            body_markdown: value.body_markdown,
            tags: value.tags,
            sources: value.sources,
            photos: value.photos,
            related: value.related,
            updated_on: value.updated_on,
            author_note: value.author_note,
            payload: CatalogPayload::Place {
                place_category: value.place_category,
                coordinates: value.coordinates,
                address: value.address,
                google_place_id: value.google_place_id,
                photos_url: value.photos_url,
                hours: value.hours,
                phone: value.phone,
                website: value.website,
            },
            geometry: None,
        }
    }
}

#[cfg(feature = "native")]
impl From<AuthoredRoad> for CatalogObject {
    fn from(value: AuthoredRoad) -> Self {
        Self {
            schema_version: value.schema_version,
            source_path: String::new(),
            key: ObjectKey {
                kind: ObjectKind::Road,
                id: value.id,
            },
            title: value.title,
            summary: value.summary,
            body_markdown: value.body_markdown,
            tags: value.tags,
            sources: value.sources,
            photos: value.photos,
            related: value.related,
            updated_on: value.updated_on,
            author_note: value.author_note,
            payload: CatalogPayload::Road {
                geometry_path: value.geometry_path,
                surface: value.surface,
                surface_evidence: value.surface_evidence,
            },
            geometry: None,
        }
    }
}

#[cfg(feature = "native")]
impl From<AuthoredRoute> for CatalogObject {
    fn from(value: AuthoredRoute) -> Self {
        Self {
            schema_version: value.schema_version,
            source_path: String::new(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: value.id,
            },
            title: value.title,
            summary: value.summary,
            body_markdown: value.body_markdown,
            tags: value.tags,
            sources: value.sources,
            photos: value.photos,
            related: value.related,
            updated_on: value.updated_on,
            author_note: value.author_note,
            payload: CatalogPayload::Route {
                category: value.category,
                color: value.color,
                distance_mi: value.distance_mi,
                waypoints: value.waypoints,
                via: value.via,
                geometry_path: value.geometry_path,
                route_type: value.route_type,
                surface: value.surface,
                navigation_junctions: value.navigation_junctions,
                stops: value.stops,
            },
            geometry: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogIndex {
    pub schema_version: u32,
    pub objects: Vec<CatalogSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogSummary {
    pub key: ObjectKey,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub search_text: String,
    pub bounds: Bounds,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub point: Option<Coordinate>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub distance_mi: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub curviness: Option<RouteCurviness>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub elevation: Option<RouteElevationSummary>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub safety: Option<RouteSafetySummary>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub place_category: Option<PlaceCategory>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub town: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub surface_kind: Option<RouteSurfaceKind>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub estimated_ride_time_min: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub route_type: Option<RouteType>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub start_label: Option<String>,
    pub page_url: String,
    pub detail_url: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub overview_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub geometry_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoVariant {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputPhoto {
    pub alt: String,
    pub credit: String,
    pub rights: String,
    pub variants: Vec<PhotoVariant>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelatedObject {
    pub key: ObjectKey,
    pub title: String,
    pub page_url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StopDetail {
    pub key: ObjectKey,
    pub title: String,
    pub page_url: String,
    pub coordinates: Coordinate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearbyPlace {
    pub key: ObjectKey,
    pub title: String,
    pub page_url: String,
    pub coordinates: Coordinate,
    pub distance_m: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationMode {
    Destination,
    Start,
    Stage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavigationLink {
    pub label: String,
    pub url: String,
    pub mode: NavigationMode,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaceRouteBacklink {
    pub key: ObjectKey,
    pub title: String,
    pub page_url: String,
    pub color: String,
    pub distance_label: String,
    pub relation_label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectDetail {
    pub schema_version: u32,
    pub key: ObjectKey,
    pub title: String,
    pub summary: String,
    pub body_html: String,
    #[serde(default)]
    pub body_markdown: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub photos: Vec<OutputPhoto>,
    #[serde(default)]
    pub related: Vec<RelatedObject>,
    #[serde(default)]
    pub stops: Vec<StopDetail>,
    #[serde(default)]
    pub nearby_places: Vec<NearbyPlace>,
    pub bounds: Bounds,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinates: Option<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_mi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curviness: Option<RouteCurviness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<RouteElevation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel: Option<RouteFuel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<RouteSurface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_crossings: Option<RouteWaterCrossings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<RouteCoverage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waypoints: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_type: Option<RouteType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_kind: Option<RouteSurfaceKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_ride_time_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_category: Option<PlaceCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub town: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(default)]
    pub nearby_routes: Vec<PlaceRouteBacklink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photos_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_note: Option<AuthorNote>,
    #[serde(default)]
    pub navigation_links: Vec<NavigationLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpx_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpx_route_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostKind {
    Announcement,
    Story,
}

impl PostKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Announcement => "Announcement",
            Self::Story => "Story",
        }
    }
}

impl std::fmt::Display for PostKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Announcement => write!(f, "announcement"),
            Self::Story => write!(f, "story"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlogPost {
    pub schema_version: u32,
    pub id: String,
    pub source_path: String,
    pub kind: PostKind,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub published_on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_on: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_on: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_photo: Option<Photo>,
    #[serde(default)]
    pub related_routes: Vec<String>,
    #[serde(default)]
    pub related_places: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub body_markdown: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlogPostSummary {
    pub id: String,
    pub kind: PostKind,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub published_on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_on: Option<String>,
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_on: Option<String>,
    pub draft: bool,
    pub url: String,
    #[serde(default)]
    pub related_routes: Vec<String>,
    #[serde(default)]
    pub related_places: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlogPostDetail {
    pub schema_version: u32,
    pub id: String,
    pub kind: PostKind,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub published_on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_on: Option<String>,
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_on: Option<String>,
    pub draft: bool,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_photo: Option<OutputPhoto>,
    #[serde(default)]
    pub related_routes: Vec<String>,
    #[serde(default)]
    pub related_places: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub body_markdown: String,
    pub body_html: String,
}
