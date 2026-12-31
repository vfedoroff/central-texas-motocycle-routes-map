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

fn kebab_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.bytes() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower as char);
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 96
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn fuel_stop_slug_id(stop: &crate::FuelStop) -> String {
    if stop.source == "curated"
        && let Some(place_url) = stop.place_url.as_deref()
        && let Some(rest) = place_url.strip_prefix("/places/")
    {
        let slug = rest.trim_end_matches('/');
        if is_valid_slug(slug) {
            return slug.to_string();
        }
    }
    if let Some(osm) = stop.osm_id.as_deref() {
        let slug = kebab_slug(osm);
        if !slug.is_empty() {
            return format!("fuel-osm-{slug}");
        }
    }
    let name_slug = kebab_slug(&stop.name);
    if !name_slug.is_empty() {
        return format!("fuel-curated-{name_slug}");
    }
    let lat_e4 = (stop.coordinates[1] * 10_000.0).round() as i64;
    let lon_e4 = (stop.coordinates[0] * 10_000.0).round() as i64;
    format!(
        "fuel-pt-{}-{}",
        lat_e4.to_string().replace('-', "m"),
        lon_e4.to_string().replace('-', "m")
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FuelStop;

    fn sample_stop(
        source: &str,
        name: &str,
        osm_id: Option<&str>,
        place_url: Option<&str>,
    ) -> FuelStop {
        FuelStop {
            osm_id: osm_id.map(str::to_string),
            name: name.to_string(),
            brand: None,
            address: None,
            coordinates: [-97.880081, 30.6735252],
            mile: 0.0,
            off_route_mi: 0.0,
            description: None,
            note: None,
            place_url: place_url.map(str::to_string),
            maps_url: "https://example.com".to_string(),
            source: source.to_string(),
        }
    }

    #[test]
    fn fuel_stop_slug_id_reuses_curated_place_slug() {
        let stop = sample_stop(
            "curated",
            "Bluffton Store",
            None,
            Some("/places/bluffton-store/"),
        );
        assert_eq!(fuel_stop_slug_id(&stop), "bluffton-store");
    }

    #[test]
    fn fuel_stop_slug_id_uses_osm_id_for_osm_station_with_nearby_place_url() {
        let stop = sample_stop(
            "osm",
            "Valero",
            Some("way/1004598203"),
            Some("/places/blue-bonnet-cafe/"),
        );
        assert_eq!(fuel_stop_slug_id(&stop), "fuel-osm-way-1004598203");
    }

    #[test]
    fn fuel_stop_slug_id_slugifies_curated_favorite_name() {
        let stop = sample_stop("curated", "Foodie's Corner", None, None);
        assert_eq!(fuel_stop_slug_id(&stop), "fuel-curated-foodie-s-corner");
    }
}
