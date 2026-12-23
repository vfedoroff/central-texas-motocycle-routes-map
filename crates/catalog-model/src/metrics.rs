use crate::{
    Coordinate, RouteCoverage, RouteElevation, RouteFuel, RouteSafetySummary, RouteSurface,
    RouteWaterCrossings,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const ROUTE_METRICS_SCHEMA_VERSION: u32 = 1;
pub const ROUTE_METRICS_REL_PATH: &str = "content/route-metrics.json";
pub const ROUTE_OVERRIDES_REL_PATH: &str = "content/route-overrides.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteMetricsFile {
    pub schema_version: u32,
    #[serde(default)]
    pub routes: BTreeMap<String, RouteMetricsEntry>,
}

impl Default for RouteMetricsFile {
    fn default() -> Self {
        Self {
            schema_version: ROUTE_METRICS_SCHEMA_VERSION,
            routes: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RouteMetricsEntry {
    pub geometry_sha256: String,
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
}

impl RouteMetricsEntry {
    pub fn safety_summary(&self) -> Option<RouteSafetySummary> {
        if self.fuel.is_none()
            && self.surface.is_none()
            && self.water_crossings.is_none()
            && self.coverage.is_none()
        {
            return None;
        }
        Some(RouteSafetySummary {
            max_fuel_gap_mi: self.fuel.as_ref().map(|f| f.max_gap_mi),
            fuel_stop_count: self.fuel.as_ref().map(|f| f.stop_count),
            unpaved_mi: self.surface.as_ref().map(|s| s.unpaved_mi),
            low_water_crossing_count: self.water_crossings.as_ref().map(|w| w.count),
            no_service_mi: self.coverage.as_ref().map(|c| c.no_service_mi),
            longest_dead_zone_mi: self.coverage.as_ref().map(|c| c.longest_dead_zone_mi),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CuratedFuelStop {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub coordinates: Coordinate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CuratedWaterCrossing {
    pub coordinates: Coordinate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RouteOverrideEntry {
    #[serde(default)]
    pub exclude_fuel_osm_ids: Vec<String>,
    #[serde(default)]
    pub add_fuel_stops: Vec<CuratedFuelStop>,
    #[serde(default)]
    pub fuel_notes: BTreeMap<String, String>,
    #[serde(default)]
    pub exclude_water_osm_ids: Vec<String>,
    #[serde(default)]
    pub add_water_crossings: Vec<CuratedWaterCrossing>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteOverridesFile {
    pub schema_version: u32,
    #[serde(default)]
    pub favorite_fuel_stops: Vec<CuratedFuelStop>,
    #[serde(default)]
    pub routes: BTreeMap<String, RouteOverrideEntry>,
}

impl Default for RouteOverridesFile {
    fn default() -> Self {
        Self {
            schema_version: ROUTE_METRICS_SCHEMA_VERSION,
            favorite_fuel_stops: Vec::new(),
            routes: BTreeMap::new(),
        }
    }
}

#[cfg(feature = "native")]
pub fn load_route_overrides(root: &std::path::Path) -> Result<RouteOverridesFile, String> {
    let path = root.join(ROUTE_OVERRIDES_REL_PATH);
    if !path.exists() {
        return Ok(RouteOverridesFile::default());
    }
    let bytes =
        std::fs::read(&path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    let parsed: RouteOverridesFile = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Failed to parse {}: {}", path.display(), e))?;
    if parsed.schema_version != ROUTE_METRICS_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported route-overrides schema_version {} (expected {})",
            parsed.schema_version, ROUTE_METRICS_SCHEMA_VERSION
        ));
    }
    Ok(parsed)
}

#[cfg(feature = "native")]
pub fn load_route_metrics(root: &std::path::Path) -> Result<RouteMetricsFile, String> {
    let path = root.join(ROUTE_METRICS_REL_PATH);
    if !path.exists() {
        return Ok(RouteMetricsFile::default());
    }
    let bytes =
        std::fs::read(&path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    let parsed: RouteMetricsFile = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Failed to parse {}: {}", path.display(), e))?;
    if parsed.schema_version != ROUTE_METRICS_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported route-metrics schema_version {} (expected {})",
            parsed.schema_version, ROUTE_METRICS_SCHEMA_VERSION
        ));
    }
    Ok(parsed)
}

#[cfg(feature = "native")]
pub fn save_route_metrics(root: &std::path::Path, file: &RouteMetricsFile) -> Result<(), String> {
    let path = root.join(ROUTE_METRICS_REL_PATH);
    let mut json = serde_json::to_string_pretty(file)
        .map_err(|e| format!("Failed to serialize route metrics: {}", e))?;
    json.push('\n');
    std::fs::write(&path, json)
        .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;
    Ok(())
}
