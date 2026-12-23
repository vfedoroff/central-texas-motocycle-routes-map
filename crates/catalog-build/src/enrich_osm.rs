use anyhow::{Context, Result, anyhow, bail};
use catalog_model::{
    Catalog, CatalogPayload, Coordinate, CuratedFuelStop, FuelStop, ObjectKind, RouteFuel,
    RouteOverrideEntry, RouteSurface, RouteType, RouteWaterCrossings, UnpavedSegment,
    WaterCrossing,
};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    thread,
    time::Duration,
};

const METERS_PER_MILE: f64 = 1609.344;
const FUEL_CORRIDOR_M: f64 = 1200.0; // ~0.75 mi
const FUEL_DEDUP_M: f64 = 90.0;
const FUEL_CLUSTER_SPACING_MI: f64 = 2.5;
const PLACE_MATCH_M: f64 = 120.0;
const SURFACE_MATCH_M: f64 = 35.0;
const MIN_UNPAVED_SEG_MI: f64 = 0.05;
const WATER_MATCH_M: f64 = 45.0;
const WATER_DEDUP_M: f64 = 120.0;
const OSM_SOURCE: &str = "OpenStreetMap (ODbL)";

const OVERPASS_ENDPOINTS: &[&str] = &[
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://overpass-api.de/api/interpreter",
];

#[derive(Deserialize)]
struct OverpassResponse {
    elements: Vec<OverpassElement>,
}

#[derive(Deserialize)]
struct OverpassCenter {
    lat: f64,
    lon: f64,
}

#[derive(Deserialize)]
struct OverpassElement {
    #[serde(rename = "type")]
    kind: String,
    id: i64,
    lat: Option<f64>,
    lon: Option<f64>,
    center: Option<OverpassCenter>,
    #[serde(default)]
    geometry: Vec<OverpassCenter>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

impl OverpassElement {
    fn osm_id(&self) -> String {
        format!("{}/{}", self.kind, self.id)
    }

    fn coord(&self) -> Option<Coordinate> {
        if let (Some(lon), Some(lat)) = (self.lon, self.lat) {
            Some([lon, lat])
        } else if let Some(c) = &self.center {
            Some([c.lon, c.lat])
        } else if !self.geometry.is_empty() {
            let n = self.geometry.len() as f64;
            let lon = self.geometry.iter().map(|p| p.lon).sum::<f64>() / n;
            let lat = self.geometry.iter().map(|p| p.lat).sum::<f64>() / n;
            Some([lon, lat])
        } else {
            None
        }
    }
}

pub struct OsmRouteEnrichment {
    pub fuel: RouteFuel,
    pub surface: RouteSurface,
    pub water_crossings: RouteWaterCrossings,
}

fn haversine_m(p1: Coordinate, p2: Coordinate) -> f64 {
    let lat1 = p1[1].to_radians();
    let lat2 = p2[1].to_radians();
    let dlat = (p2[1] - p1[1]).to_radians();
    let dlon = (p2[0] - p1[0]).to_radians();
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    6_371_008.8 * 2.0 * a.sqrt().asin()
}

fn cumulative_meters(coords: &[Coordinate]) -> Vec<f64> {
    let mut cum = Vec::with_capacity(coords.len());
    if coords.is_empty() {
        return cum;
    }
    cum.push(0.0);
    for w in coords.windows(2) {
        let prev = *cum.last().unwrap_or(&0.0);
        cum.push(prev + haversine_m(w[0], w[1]));
    }
    cum
}

/// Project a point onto a polyline, returning `(perpendicular_distance_m, along_track_m)`.
fn project_to_polyline(p: Coordinate, coords: &[Coordinate], cum_m: &[f64]) -> (f64, f64) {
    if coords.is_empty() {
        return (f64::INFINITY, 0.0);
    }
    if coords.len() == 1 {
        return (haversine_m(p, coords[0]), 0.0);
    }

    let cos_lat = p[1].to_radians().cos();
    let mx = 111_320.0 * cos_lat;
    let my = 110_540.0;

    let mut best_dist_sq = f64::INFINITY;
    let mut best_along = 0.0;

    for i in 0..coords.len() - 1 {
        let a = coords[i];
        let b = coords[i + 1];

        let dx = (b[0] - a[0]) * mx;
        let dy = (b[1] - a[1]) * my;
        let seg_len_sq = dx * dx + dy * dy;

        let px = (p[0] - a[0]) * mx;
        let py = (p[1] - a[1]) * my;

        let t = if seg_len_sq <= 1e-6 {
            0.0
        } else {
            ((px * dx + py * dy) / seg_len_sq).clamp(0.0, 1.0)
        };

        let rx = px - t * dx;
        let ry = py - t * dy;
        let d_sq = rx * rx + ry * ry;
        if d_sq < best_dist_sq {
            best_dist_sq = d_sq;
            best_along = cum_m[i] + t * (cum_m[i + 1] - cum_m[i]);
        }
    }

    (best_dist_sq.sqrt(), best_along)
}

fn round1(v: f64) -> f64 {
    let r = (v * 10.0).round() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

fn round2(v: f64) -> f64 {
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 { 0.0 } else { r }
}

fn google_maps_pin_url(name: &str, address: Option<&str>, coord: Coordinate) -> String {
    let clean_name = name.trim();
    let lower = clean_name.to_lowercase();
    let has_type_word = lower.contains("gas")
        || lower.contains("fuel")
        || lower.contains("store")
        || lower.contains("mart")
        || lower.contains("travel")
        || lower.contains("truck")
        || lower.contains("stop");
    let query = if !clean_name.is_empty() && clean_name != "Fuel Station" {
        if let Some(addr) = address.map(str::trim).filter(|a| !a.is_empty()) {
            format!("{clean_name}, {addr}")
        } else if has_type_word {
            clean_name.to_string()
        } else {
            format!("{clean_name} gas station")
        }
    } else {
        "gas station".to_string()
    };
    let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
    format!(
        "https://www.google.com/maps/search/{encoded}/@{:.6},{:.6},18z",
        coord[1], coord[0]
    )
}

fn is_big_box_fuel(name: &str, brand: Option<&str>) -> bool {
    const BIG_BOX_PATTERNS: &[&str] = &[
        "h-e-b",
        "heb ",
        "heb fuel",
        "costco",
        "sam's club",
        "sams club",
        "walmart",
        "murphy usa",
        "murphy express",
        "kroger",
        "randalls",
        "tom thumb",
        "albertsons",
        "target",
        "bj's",
        "brookshire",
        "winco",
        "fiesta",
    ];
    let hay_name = name.to_lowercase();
    let hay_brand = brand.unwrap_or("").to_lowercase();
    BIG_BOX_PATTERNS
        .iter()
        .any(|p| hay_name.contains(p) || hay_brand.contains(p) || hay_name == "heb")
}

fn fuel_stop_quality(s: &FuelStop) -> i32 {
    let mut score = 0;
    if s.source == "curated" || s.place_url.is_some() {
        score += 100;
    }
    if s.note.is_some() {
        score += 30;
    }
    if s.description.as_deref().is_some_and(|d| d.contains("24/7")) {
        score += 15;
    }
    if s.description.is_some() {
        score += 8;
    }
    let lower = format!(
        "{} {}",
        s.name.to_lowercase(),
        s.brand.as_deref().unwrap_or("").to_lowercase()
    );
    if lower.contains("buc-ee") {
        score += 25;
    } else if [
        "shell",
        "chevron",
        "exxon",
        "texaco",
        "quiktrip",
        "qt",
        "phillips 66",
        "conoco",
    ]
    .iter()
    .any(|b| lower.contains(b))
    {
        score += 18;
    } else if ["valero", "stripes", "cefco", "love's", "loves", "pilot"]
        .iter()
        .any(|b| lower.contains(b))
    {
        score += 11;
    }
    // Prefer stations right on the route rather than 0.5+ mi off-route
    score -= (s.off_route_mi * 25.0).round() as i32;
    score
}

/// Thin densely packed suburban stations into ~1 rider-friendly stop per `min_spacing_mi`,
/// while keeping the boundary stations of the longest fuel gap intact.
fn thin_fuel_stops(stops: Vec<FuelStop>, min_spacing_mi: f64) -> Vec<FuelStop> {
    if stops.len() <= 2 {
        return stops;
    }
    let mut out: Vec<FuelStop> = Vec::new();
    let mut cluster: Vec<FuelStop> = Vec::new();

    for stop in stops {
        if let Some(first) = cluster.first()
            && (stop.mile - first.mile) > min_spacing_mi
            && let Some(best) = cluster.drain(..).max_by_key(fuel_stop_quality)
        {
            out.push(best);
        }
        cluster.push(stop);
    }
    if let Some(best) = cluster.into_iter().max_by_key(fuel_stop_quality) {
        out.push(best);
    }
    out
}

fn extract_osm_address(tags: &HashMap<String, String>) -> Option<String> {
    let street = match (tags.get("addr:housenumber"), tags.get("addr:street")) {
        (Some(num), Some(st)) if !num.trim().is_empty() && !st.trim().is_empty() => {
            Some(format!("{} {}", num.trim(), st.trim()))
        }
        (_, Some(st)) if !st.trim().is_empty() => Some(st.trim().to_string()),
        _ => None,
    };
    let city = tags
        .get("addr:city")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let state = tags
        .get("addr:state")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let mut parts = Vec::new();
    if let Some(s) = street {
        parts.push(s);
    }
    if let Some(c) = city {
        if let Some(st) = state {
            parts.push(format!("{c}, {st}"));
        } else {
            parts.push(c.to_string());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

fn summarize_fuel_tags(tags: &HashMap<String, String>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(hours) = tags.get("opening_hours") {
        if hours.trim() == "24/7" {
            parts.push("24/7".to_string());
        } else if !hours.trim().is_empty() && hours.len() <= 28 {
            parts.push(hours.trim().to_string());
        }
    }
    if tags.get("fuel:octane_93").is_some_and(|v| v == "yes") {
        parts.push("93 octane".to_string());
    } else if tags.get("fuel:octane_91").is_some_and(|v| v == "yes") {
        parts.push("91 octane".to_string());
    }
    if tags.get("fuel:ethanol_free").is_some_and(|v| v == "yes") {
        parts.push("Ethanol-free".to_string());
    }
    if tags.get("shop").is_some_and(|v| v == "convenience") {
        parts.push("Convenience store".to_string());
    }
    if tags.get("toilets").is_some_and(|v| v == "yes") {
        parts.push("Restrooms".to_string());
    }
    if tags.get("compressed_air").is_some_and(|v| v == "yes") {
        parts.push("Air pump".to_string());
    }
    if tags.get("atm").is_some_and(|v| v == "yes") {
        parts.push("ATM".to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

fn compute_fuel_gaps(stops: &[FuelStop], total_mi: f64, route_type: RouteType) -> (f64, f64, f64) {
    if stops.is_empty() {
        return (round1(total_mi), 0.0, round1(total_mi));
    }

    let mut max_gap = 0.0_f64;
    let mut best_start = 0.0_f64;
    let mut best_end = 0.0_f64;

    for w in stops.windows(2) {
        let gap = (w[1].mile - w[0].mile).max(0.0);
        if gap > max_gap {
            max_gap = gap;
            best_start = w[0].mile;
            best_end = w[1].mile;
        }
    }

    match route_type {
        RouteType::Loop => {
            let wrap_gap = ((total_mi - stops.last().unwrap().mile) + stops[0].mile).max(0.0);
            if wrap_gap > max_gap {
                max_gap = wrap_gap;
                best_start = stops.last().unwrap().mile;
                best_end = stops[0].mile;
            }
        }
        RouteType::Corridor => {
            let start_gap = stops[0].mile.max(0.0);
            if start_gap > max_gap {
                max_gap = start_gap;
                best_start = 0.0;
                best_end = stops[0].mile;
            }
            let end_gap = (total_mi - stops.last().unwrap().mile).max(0.0);
            if end_gap > max_gap {
                max_gap = end_gap;
                best_start = stops.last().unwrap().mile;
                best_end = total_mi;
            }
        }
    }

    (round1(max_gap), round1(best_start), round1(best_end))
}

fn query_overpass_bbox(bounds: [f64; 4]) -> Result<OverpassResponse> {
    let pad = 0.018;
    let south = bounds[1] - pad;
    let west = bounds[0] - pad;
    let north = bounds[3] + pad;
    let east = bounds[2] + pad;

    let query = format!(
        "[out:json][timeout:45];\
        (\
          node[\"amenity\"=\"fuel\"]({south:.5},{west:.5},{north:.5},{east:.5});\
          way[\"amenity\"=\"fuel\"]({south:.5},{west:.5},{north:.5},{east:.5});\
          node[\"ford\"~\"^(yes|stepping_stones|boat)$\"]({south:.5},{west:.5},{north:.5},{east:.5});\
          way[\"ford\"~\"^(yes|stepping_stones|boat)$\"]({south:.5},{west:.5},{north:.5},{east:.5});\
          node[\"hazard\"=\"flooding\"]({south:.5},{west:.5},{north:.5},{east:.5});\
          way[\"highway\"][\"surface\"~\"^(unpaved|gravel|fine_gravel|compacted|dirt|earth|ground|sand|pebblestone)$\"]({south:.5},{west:.5},{north:.5},{east:.5});\
        );\
        out geom tags;"
    );

    let mut last_err = None;
    for attempt in 0..3 {
        for &endpoint in OVERPASS_ENDPOINTS {
            let resp = ureq::post(endpoint)
                .header("User-Agent", "RideAtlas/1.0 (https://ride.v79tx.com)")
                .header("Accept", "application/json")
                .send_form([("data", query.as_str())]);

            match resp {
                Ok(mut r) => {
                    let body = r
                        .body_mut()
                        .read_to_string()
                        .context("Failed to read Overpass response body")?;
                    if body.trim_start().starts_with('{') {
                        match serde_json::from_str::<OverpassResponse>(&body) {
                            Ok(parsed) => return Ok(parsed),
                            Err(e) => {
                                last_err = Some(format!("{endpoint}: JSON parse error: {e}"));
                            }
                        }
                    } else {
                        last_err = Some(format!(
                            "{endpoint}: non-JSON response ({})",
                            body.chars().take(120).collect::<String>()
                        ));
                    }
                }
                Err(err) => {
                    last_err = Some(format!("{endpoint}: {err}"));
                }
            }
            thread::sleep(Duration::from_millis(800));
        }
        let backoff = 2500_u64 * (1_u64 << attempt);
        thread::sleep(Duration::from_millis(backoff));
    }

    bail!(
        "All Overpass endpoints failed: {}",
        last_err.unwrap_or_else(|| "unknown error".to_string())
    )
}

pub fn enrich_route_from_osm(
    coords: &[Coordinate],
    route_type: RouteType,
    catalog: &Catalog,
    overrides: Option<&RouteOverrideEntry>,
    global_favorites: &[CuratedFuelStop],
    updated_on: &str,
) -> Result<OsmRouteEnrichment> {
    if coords.len() < 2 {
        return Err(anyhow!("Route geometry has fewer than 2 coordinates"));
    }

    let bounds = crate::index::compute_bounds(coords);
    let resp = query_overpass_bbox(bounds)?;
    let cum_m = cumulative_meters(coords);
    let total_m = *cum_m.last().unwrap_or(&0.0);
    let total_mi = (total_m / METERS_PER_MILE).max(0.1);

    let excluded_fuel: HashSet<&str> = overrides
        .map(|o| o.exclude_fuel_osm_ids.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let excluded_water: HashSet<&str> = overrides
        .map(|o| o.exclude_water_osm_ids.iter().map(String::as_str).collect())
        .unwrap_or_default();

    struct PlaceRef<'a> {
        id: &'a str,
        title: &'a str,
        summary: &'a str,
        address: Option<&'a str>,
        coordinates: Coordinate,
        note: Option<&'a str>,
        is_fuel: bool,
    }

    // Collect catalog places for optional matching and auto-inclusion of fuel-tagged places
    let catalog_places: Vec<PlaceRef<'_>> = catalog
        .objects
        .iter()
        .filter_map(|obj| {
            if obj.key.kind == ObjectKind::Place
                && let CatalogPayload::Place {
                    coordinates,
                    address,
                    ..
                } = &obj.payload
            {
                let note = obj.author_note.as_ref().map(|n| n.text.as_str());
                let is_fuel = obj.tags.iter().any(|t| t.eq_ignore_ascii_case("fuel"));
                Some(PlaceRef {
                    id: obj.key.id.as_str(),
                    title: obj.title.as_str(),
                    summary: obj.summary.as_str(),
                    address: address.as_deref(),
                    coordinates: *coordinates,
                    note,
                    is_fuel,
                })
            } else {
                None
            }
        })
        .collect();

    // 1. Fuel stops
    let mut raw_fuel: Vec<(FuelStop, usize)> = Vec::new();
    for el in &resp.elements {
        if el.tags.get("amenity").is_some_and(|v| v == "fuel") {
            let osm_id = el.osm_id();
            if excluded_fuel.contains(osm_id.as_str()) {
                continue;
            }
            let Some(coord) = el.coord() else {
                continue;
            };
            let (dist_m, along_m) = project_to_polyline(coord, coords, &cum_m);
            if dist_m > FUEL_CORRIDOR_M {
                continue;
            }

            let brand = el
                .tags
                .get("brand")
                .or_else(|| el.tags.get("operator"))
                .cloned();
            let name = el
                .tags
                .get("name")
                .cloned()
                .or_else(|| brand.clone())
                .unwrap_or_else(|| "Fuel Station".to_string());
            if is_big_box_fuel(&name, brand.as_deref()) {
                continue;
            }
            let description = summarize_fuel_tags(&el.tags);
            let mut address = extract_osm_address(&el.tags);
            let mut note = overrides.and_then(|o| o.fuel_notes.get(&osm_id)).cloned();
            let mut place_url = None;

            for p in &catalog_places {
                if haversine_m(coord, p.coordinates) <= PLACE_MATCH_M {
                    place_url = Some(format!("/places/{}/", p.id));
                    if address.is_none() {
                        address = p.address.map(str::to_string);
                    }
                    if note.is_none() {
                        note = p.note.map(str::to_string);
                    }
                    break;
                }
            }

            let maps_url = google_maps_pin_url(&name, address.as_deref(), coord);
            let tag_richness = el.tags.len() + usize::from(name != "Fuel Station") * 3;
            raw_fuel.push((
                FuelStop {
                    osm_id: Some(osm_id),
                    name,
                    brand,
                    address,
                    coordinates: coord,
                    mile: round1(along_m / METERS_PER_MILE),
                    off_route_mi: round2(dist_m / METERS_PER_MILE),
                    description,
                    note,
                    place_url,
                    maps_url,
                    source: "osm".to_string(),
                },
                tag_richness,
            ));
        }
    }

    // Deduplicate nearby OSM fuel stations (e.g. node + way for same station), preferring richer tags
    raw_fuel.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut fuel_stops: Vec<FuelStop> = Vec::new();
    for (candidate, _) in raw_fuel {
        let is_dup = fuel_stops.iter().any(|existing| {
            haversine_m(existing.coordinates, candidate.coordinates) <= FUEL_DEDUP_M
        });
        if !is_dup {
            fuel_stops.push(candidate);
        }
    }

    // Include catalog places tagged with "fuel" that lie along the route (e.g. Bluffton Store)
    for p in &catalog_places {
        if !p.is_fuel {
            continue;
        }
        let (dist_m, along_m) = project_to_polyline(p.coordinates, coords, &cum_m);
        if dist_m > FUEL_CORRIDOR_M {
            continue;
        }
        let already_matched = fuel_stops
            .iter()
            .any(|existing| haversine_m(existing.coordinates, p.coordinates) <= PLACE_MATCH_M);
        if !already_matched {
            fuel_stops.push(FuelStop {
                osm_id: None,
                name: p.title.to_string(),
                brand: None,
                address: p.address.map(str::to_string),
                coordinates: p.coordinates,
                mile: round1(along_m / METERS_PER_MILE),
                off_route_mi: round2(dist_m / METERS_PER_MILE),
                description: (!p.summary.trim().is_empty()).then(|| p.summary.to_string()),
                note: p.note.map(str::to_string),
                place_url: Some(format!("/places/{}/", p.id)),
                maps_url: google_maps_pin_url(p.title, p.address, p.coordinates),
                source: "curated".to_string(),
            });
        }
    }

    // Add global favorite fuel stops within corridor, replacing any generic OSM duplicate within 120m
    for fav in global_favorites {
        let (dist_m, along_m) = project_to_polyline(fav.coordinates, coords, &cum_m);
        if dist_m > FUEL_CORRIDOR_M {
            continue;
        }
        fuel_stops
            .retain(|existing| haversine_m(existing.coordinates, fav.coordinates) > PLACE_MATCH_M);
        fuel_stops.push(FuelStop {
            osm_id: None,
            name: fav.name.clone(),
            brand: fav.brand.clone(),
            address: fav.address.clone(),
            coordinates: fav.coordinates,
            mile: round1(along_m / METERS_PER_MILE),
            off_route_mi: round2(dist_m / METERS_PER_MILE),
            description: fav.description.clone(),
            note: fav.note.clone(),
            place_url: None,
            maps_url: fav.maps_url.clone().unwrap_or_else(|| {
                google_maps_pin_url(&fav.name, fav.address.as_deref(), fav.coordinates)
            }),
            source: "curated".to_string(),
        });
    }

    // Add curated fuel stops from per-route overrides
    if let Some(ov) = overrides {
        for curated in &ov.add_fuel_stops {
            let (dist_m, along_m) = project_to_polyline(curated.coordinates, coords, &cum_m);
            fuel_stops.push(FuelStop {
                osm_id: None,
                name: curated.name.clone(),
                brand: curated.brand.clone(),
                address: curated.address.clone(),
                coordinates: curated.coordinates,
                mile: round1(along_m / METERS_PER_MILE),
                off_route_mi: round2(dist_m / METERS_PER_MILE),
                description: curated.description.clone(),
                note: curated.note.clone(),
                place_url: None,
                maps_url: curated.maps_url.clone().unwrap_or_else(|| {
                    google_maps_pin_url(
                        &curated.name,
                        curated.address.as_deref(),
                        curated.coordinates,
                    )
                }),
                source: "curated".to_string(),
            });
        }
    }

    fuel_stops.sort_by(|a, b| {
        a.mile
            .partial_cmp(&b.mile)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });

    // Compute true max gap on all non-big-box stations, then thin dense suburban clusters for display
    let (max_gap_mi, max_gap_start_mi, max_gap_end_mi) =
        compute_fuel_gaps(&fuel_stops, total_mi, route_type);
    let fuel_stops = thin_fuel_stops(fuel_stops, FUEL_CLUSTER_SPACING_MI);

    let fuel = RouteFuel {
        stop_count: fuel_stops.len() as u32,
        max_gap_mi,
        max_gap_start_mi,
        max_gap_end_mi,
        stops: fuel_stops,
        source: OSM_SOURCE.to_string(),
        updated_on: updated_on.to_string(),
    };

    // 2. Unpaved / gravel surface segments
    let mut raw_unpaved: Vec<UnpavedSegment> = Vec::new();
    for el in &resp.elements {
        if el.kind == "way"
            && el.tags.contains_key("highway")
            && let Some(surface) = el.tags.get("surface")
            && !el.geometry.is_empty()
        {
            let road_name = el.tags.get("name").or_else(|| el.tags.get("ref")).cloned();
            // Walk consecutive edges of the OSM way; only count edges where BOTH endpoints
            // lie on the route and advance consistently with the edge's physical length
            // (prevents loop outbound/return jumps from creating fake multi-mile segments).
            let mut prev_match: Option<(Coordinate, f64)> = None;
            for pt in &el.geometry {
                let c = [pt.lon, pt.lat];
                let (dist_m, along_m) = project_to_polyline(c, coords, &cum_m);
                if dist_m <= SURFACE_MATCH_M {
                    let cur_mi = along_m / METERS_PER_MILE;
                    if let Some((prev_c, prev_mi)) = prev_match {
                        let edge_mi = haversine_m(prev_c, c) / METERS_PER_MILE;
                        let along_delta = (cur_mi - prev_mi).abs();
                        if edge_mi >= 0.005 && along_delta <= edge_mi * 1.6 + 0.05 {
                            let s = prev_mi.min(cur_mi);
                            let e = prev_mi.max(cur_mi);
                            if e - s >= 0.005 {
                                raw_unpaved.push(UnpavedSegment {
                                    start_mi: round2(s),
                                    end_mi: round2(e),
                                    length_mi: round2(e - s),
                                    surface: surface.clone(),
                                    road_name: road_name.clone(),
                                });
                            }
                        }
                    }
                    prev_match = Some((c, cur_mi));
                } else {
                    prev_match = None;
                }
            }
        }
    }

    raw_unpaved.sort_by(|a, b| {
        a.start_mi
            .partial_cmp(&b.start_mi)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut merged_unpaved: Vec<UnpavedSegment> = Vec::new();
    for seg in raw_unpaved {
        if let Some(last) = merged_unpaved.last_mut()
            && seg.start_mi <= last.end_mi + 0.15
        {
            last.end_mi = last.end_mi.max(seg.end_mi);
            last.length_mi = round2(last.end_mi - last.start_mi);
            if last.road_name.is_none() {
                last.road_name = seg.road_name;
            }
            continue;
        }
        merged_unpaved.push(seg);
    }

    merged_unpaved.retain(|s| s.length_mi >= MIN_UNPAVED_SEG_MI);

    let unpaved_mi = round1(merged_unpaved.iter().map(|s| s.length_mi).sum::<f64>());
    let unpaved_pct = round1((unpaved_mi / total_mi * 100.0).min(100.0));
    let surface = RouteSurface {
        unpaved_mi,
        unpaved_pct,
        unpaved_segments: merged_unpaved,
        source: OSM_SOURCE.to_string(),
        updated_on: updated_on.to_string(),
    };

    // 3. Low-water crossings (ford=yes / hazard=flooding)
    let mut crossings: Vec<WaterCrossing> = Vec::new();
    for el in &resp.elements {
        let is_ford = el
            .tags
            .get("ford")
            .is_some_and(|v| matches!(v.as_str(), "yes" | "stepping_stones" | "boat"));
        let is_flood_hazard = el.tags.get("hazard").is_some_and(|v| v == "flooding");
        if !is_ford && !is_flood_hazard {
            continue;
        }
        let osm_id = el.osm_id();
        if excluded_water.contains(osm_id.as_str()) {
            continue;
        }
        let Some(coord) = el.coord() else {
            continue;
        };
        let (dist_m, along_m) = project_to_polyline(coord, coords, &cum_m);
        if dist_m > WATER_MATCH_M {
            continue;
        }
        let is_dup = crossings
            .iter()
            .any(|existing| haversine_m(existing.coordinates, coord) <= WATER_DEDUP_M);
        if is_dup {
            continue;
        }
        let name = el
            .tags
            .get("name")
            .or_else(|| el.tags.get("waterway"))
            .cloned();
        crossings.push(WaterCrossing {
            osm_id: Some(osm_id),
            coordinates: coord,
            mile: round1(along_m / METERS_PER_MILE),
            name,
            note: None,
            source: "osm".to_string(),
        });
    }

    if let Some(ov) = overrides {
        for curated in &ov.add_water_crossings {
            let (_, along_m) = project_to_polyline(curated.coordinates, coords, &cum_m);
            crossings.push(WaterCrossing {
                osm_id: None,
                coordinates: curated.coordinates,
                mile: round1(along_m / METERS_PER_MILE),
                name: curated.name.clone(),
                note: curated.note.clone(),
                source: "curated".to_string(),
            });
        }
    }

    crossings.sort_by(|a, b| {
        a.mile
            .partial_cmp(&b.mile)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let water_crossings = RouteWaterCrossings {
        count: crossings.len() as u32,
        crossings,
        source: OSM_SOURCE.to_string(),
        updated_on: updated_on.to_string(),
    };

    Ok(OsmRouteEnrichment {
        fuel,
        surface,
        water_crossings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_stop(mile: f64) -> FuelStop {
        FuelStop {
            osm_id: None,
            name: format!("Stop {mile}"),
            brand: None,
            address: None,
            coordinates: [-98.0, 30.0],
            mile,
            off_route_mi: 0.0,
            description: None,
            note: None,
            place_url: None,
            maps_url: "https://www.google.com/maps/search/?api=1&query=30.0,-98.0".into(),
            source: "osm".into(),
        }
    }

    #[test]
    fn loop_fuel_gap_includes_wrap_around() {
        let stops = vec![sample_stop(30.0), sample_stop(60.0)];
        // Total 100 mi: 30->60 is 30 mi, wrap-around 60->100->30 is 70 mi
        let (gap, start, end) = compute_fuel_gaps(&stops, 100.0, RouteType::Loop);
        assert_eq!(gap, 70.0);
        assert_eq!(start, 60.0);
        assert_eq!(end, 30.0);
    }

    #[test]
    fn corridor_fuel_gap_checks_start_middle_and_end() {
        let stops = vec![sample_stop(15.0), sample_stop(80.0)];
        let (gap, start, end) = compute_fuel_gaps(&stops, 100.0, RouteType::Corridor);
        assert_eq!(gap, 65.0);
        assert_eq!(start, 15.0);
        assert_eq!(end, 80.0);
    }
}
