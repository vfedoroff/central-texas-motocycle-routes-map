//! Offline FCC H3 Resolution 7 areal coverage-zone cache built from the public
//! Esri Living Atlas mirror of the FCC Mobile Broadband Data Collection (BDC).
//! Cached under `.cache/fcc-coverage/` (gitignored, persisted in CI via `actions/cache`),
//! matching the `.cache/census-zips/` and `.cache/social-maps/` build-cache pattern.

use anyhow::{Context, Result, anyhow};
use catalog_model::{CatalogObject, Coordinate, ObjectKind};
use geo::{LineString, Polygon};
use h3o::{
    CellIndex, LatLng, Resolution,
    geom::{ContainmentMode, SolventBuilder, TilerBuilder},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

pub const FCC_RES7_QUERY_URL: &str = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/1/query";
pub const FCC_RES7_META_URL: &str = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/1?f=json";
pub const FCC_SOURCE_LABEL: &str = "FCC Broadband Data Collection (Mobile 4G/5G · H3 Res 7)";
pub const FCC_SOURCE_URL: &str = "https://broadbandmap.fcc.gov/location-summary/mobile";
pub const CACHE_VERSION: u32 = 1;
const BBOX_PAD_DEG: f64 = 0.25;
const ROUTE_PROXIMITY_KM: f64 = 6.0;
const PAGE_SIZE: usize = 2000;

#[derive(Clone, Debug, serde::Serialize, Deserialize, PartialEq, Eq)]
pub struct FccZonesMetadata {
    pub fetched_on: Option<String>,
    pub source_edited_on: Option<String>,
    pub resolution: u32,
}

/// Convert Unix epoch milliseconds to an ISO `"YYYY-MM-DD"` UTC date string.
pub fn epoch_ms_to_iso_date(ms: i64) -> Option<String> {
    if ms <= 0 {
        return None;
    }
    let days = ms.div_euclid(86_400_000);
    // Howard Hinnant's civil_from_days algorithm (Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    if !(1970..=2100).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{m:02}-{d:02}"))
}

fn fetch_fcc_source_edited_on(agent: &ureq::Agent) -> Option<String> {
    let mut resp = agent
        .get(FCC_RES7_META_URL)
        .header("User-Agent", "RideAtlas/1.0 (+https://ride.v79tx.com)")
        .call()
        .ok()?;
    let body = resp.body_mut().read_to_string().ok()?;
    let val: Value = serde_json::from_str(&body).ok()?;
    let info = val.get("editingInfo")?;
    let ms = info
        .get("dataLastEditDate")
        .or_else(|| info.get("lastEditDate"))
        .and_then(Value::as_i64)?;
    epoch_ms_to_iso_date(ms)
}

/// Read freshness metadata embedded in a cached FCC H3 zones GeoJSON file.
pub fn read_fcc_zones_metadata(path: &Path) -> Option<FccZonesMetadata> {
    let bytes = fs::read(path).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    let meta = val.get("metadata")?;
    Some(FccZonesMetadata {
        fetched_on: meta
            .get("fetched_on")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        source_edited_on: meta
            .get("source_edited_on")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        resolution: meta.get("resolution").and_then(Value::as_u64).unwrap_or(7) as u32,
    })
}

#[derive(Deserialize)]
struct ArcGisQueryResponse {
    #[serde(default)]
    features: Vec<ArcGisFeature>,
    #[serde(rename = "exceededTransferLimit", default)]
    exceeded_transfer_limit: bool,
}

#[derive(Deserialize)]
struct ArcGisFeature {
    attributes: ArcGisAttrs,
}

#[derive(Deserialize)]
struct ArcGisAttrs {
    h3_id: Option<String>,
    #[serde(rename = "Best_Available_Tech")]
    best_available_tech: Option<i32>,
    #[serde(rename = "ATT_4GLTE_minsignal")]
    att_4g: Option<i32>,
    #[serde(rename = "TMobile_4GLTE_minsignal")]
    tmobile_4g: Option<i32>,
    #[serde(rename = "Verizon_4GLTE_minsignal")]
    verizon_4g: Option<i32>,
}

fn round4(v: f64) -> f64 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn round1(v: f64) -> f64 {
    let r = (v * 10.0).round() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

fn object_bbox(obj: &CatalogObject) -> Option<[f64; 4]> {
    if let Some(ref geom) = obj.geometry {
        let mut min_lon = f64::INFINITY;
        let mut min_lat = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        for pt in geom {
            if pt[0] < min_lon {
                min_lon = pt[0];
            }
            if pt[1] < min_lat {
                min_lat = pt[1];
            }
            if pt[0] > max_lon {
                max_lon = pt[0];
            }
            if pt[1] > max_lat {
                max_lat = pt[1];
            }
        }
        if min_lon.is_finite() {
            return Some([min_lon, min_lat, max_lon, max_lat]);
        }
    }
    match &obj.payload {
        catalog_model::CatalogPayload::Place { coordinates, .. } => Some([
            coordinates[0],
            coordinates[1],
            coordinates[0],
            coordinates[1],
        ]),
        _ => None,
    }
}

/// Compute disjoint padded region bounding boxes covering all catalog routes
/// (falling back to places if no routes exist). Deterministic across builds.
pub fn merged_region_bboxes(objects: &[CatalogObject]) -> Vec<[f64; 4]> {
    let mut boxes: Vec<[f64; 4]> = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .filter_map(object_bbox)
        .collect();
    if boxes.is_empty() {
        boxes = objects
            .iter()
            .filter(|o| o.key.kind == ObjectKind::Place)
            .filter_map(object_bbox)
            .collect();
    }
    let padded: Vec<[f64; 4]> = boxes
        .into_iter()
        .map(|b| {
            [
                (b[0] - BBOX_PAD_DEG).clamp(-180.0, 180.0),
                (b[1] - BBOX_PAD_DEG).clamp(-85.0, 85.0),
                (b[2] + BBOX_PAD_DEG).clamp(-180.0, 180.0),
                (b[3] + BBOX_PAD_DEG).clamp(-85.0, 85.0),
            ]
        })
        .collect();

    let mut merged: Vec<[f64; 4]> = Vec::new();
    for b in padded {
        let mut cur = b;
        let mut changed = true;
        while changed {
            changed = false;
            let mut next = Vec::with_capacity(merged.len());
            for m in merged.drain(..) {
                if cur[0] <= m[2] && cur[2] >= m[0] && cur[1] <= m[3] && cur[3] >= m[1] {
                    cur = [
                        cur[0].min(m[0]),
                        cur[1].min(m[1]),
                        cur[2].max(m[2]),
                        cur[3].max(m[3]),
                    ];
                    changed = true;
                } else {
                    next.push(m);
                }
            }
            merged = next;
        }
        merged.push(cur);
    }
    merged.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then_with(|| a[1].total_cmp(&b[1]))
            .then_with(|| a[2].total_cmp(&b[2]))
            .then_with(|| a[3].total_cmp(&b[3]))
    });
    merged
}

pub fn cache_filename_for_bboxes(bboxes: &[[f64; 4]]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("fcc-res7-v{CACHE_VERSION}:"));
    for b in bboxes {
        hasher.update(format!("{:.2},{:.2},{:.2},{:.2};", b[0], b[1], b[2], b[3]));
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("fcc-res7-zones-v{CACHE_VERSION}-{hex}.geojson")
}

pub fn cache_filename_for_objects(objects: &[CatalogObject]) -> String {
    let bboxes = merged_region_bboxes(objects);
    if bboxes.is_empty() {
        "fcc-res7-zones-empty.geojson".to_string()
    } else {
        cache_filename_for_bboxes(&bboxes)
    }
}

fn is_weak_hex(attrs: &ArcGisAttrs) -> bool {
    let outdoor_only = matches!(attrs.best_available_tech, Some(2 | 4 | 6));
    let carriers = usize::from(attrs.att_4g.is_some())
        + usize::from(attrs.tmobile_4g.is_some())
        + usize::from(attrs.verizon_4g.is_some());
    outdoor_only || carriers <= 1
}

fn approx_distance_km(a_lon: f64, a_lat: f64, b_lon: f64, b_lat: f64) -> f64 {
    let mid_lat_rad = ((a_lat + b_lat) * 0.5).to_radians();
    let dx = (a_lon - b_lon) * 111.32 * mid_lat_rad.cos();
    let dy = (a_lat - b_lat) * 110.574;
    dx.hypot(dy)
}

fn subsample_route_coords(objects: &[CatalogObject]) -> Vec<Coordinate> {
    let mut pts = Vec::new();
    for obj in objects {
        if obj.key.kind != ObjectKind::Route {
            continue;
        }
        let Some(ref geom) = obj.geometry else {
            continue;
        };
        let mut last: Option<Coordinate> = None;
        for &pt in geom {
            let keep = match last {
                None => true,
                Some(prev) => approx_distance_km(prev[0], prev[1], pt[0], pt[1]) >= 2.0,
            };
            if keep {
                pts.push(pt);
                last = Some(pt);
            }
        }
        if let Some(&end) = geom.last() {
            pts.push(end);
        }
    }
    pts
}

fn enumerate_bbox_res7_cells(bbox: [f64; 4]) -> Result<HashSet<CellIndex>> {
    let [min_lon, min_lat, max_lon, max_lat] = bbox;
    let exterior = LineString::from(vec![
        (min_lon, min_lat),
        (max_lon, min_lat),
        (max_lon, max_lat),
        (min_lon, max_lat),
        (min_lon, min_lat),
    ]);
    let poly = Polygon::new(exterior, Vec::new());
    let mut tiler = TilerBuilder::new(Resolution::Seven)
        .containment_mode(ContainmentMode::ContainsCentroid)
        .build();
    tiler.add(poly)?;
    Ok(tiler.into_coverage().collect())
}

fn classify_uncovered_cells(
    bbox_cells: &HashSet<CellIndex>,
    covered: &HashSet<CellIndex>,
    route_pts: &[Coordinate],
    near_route_km: f64,
) -> HashSet<CellIndex> {
    let mut outside = HashSet::new();
    let mut queue = VecDeque::new();

    // Seed BFS from uncovered cells on the bbox perimeter (touching outside bbox).
    for &cell in bbox_cells {
        if covered.contains(&cell) {
            continue;
        }
        let on_boundary = cell
            .grid_disk::<Vec<_>>(1)
            .into_iter()
            .any(|n| !bbox_cells.contains(&n));
        if on_boundary && outside.insert(cell) {
            queue.push_back(cell);
        }
    }

    while let Some(cur) = queue.pop_front() {
        for nb in cur.grid_disk::<Vec<_>>(1) {
            if nb == cur || !bbox_cells.contains(&nb) || covered.contains(&nb) {
                continue;
            }
            if outside.insert(nb) {
                queue.push_back(nb);
            }
        }
    }

    let mut no_service = HashSet::new();
    for &cell in bbox_cells {
        if covered.contains(&cell) {
            continue;
        }
        if !outside.contains(&cell) {
            no_service.insert(cell);
            continue;
        }
        if near_route_km > 0.0 && !route_pts.is_empty() {
            let ll = LatLng::from(cell);
            let clat = ll.lat();
            let clon = ll.lng();
            if route_pts
                .iter()
                .any(|p| approx_distance_km(clon, clat, p[0], p[1]) <= near_route_km)
            {
                no_service.insert(cell);
            }
        }
    }
    no_service
}

fn ring_area_km2(ring: &[(f64, f64)]) -> f64 {
    if ring.len() < 4 {
        return 0.0;
    }
    let avg_lat: f64 = ring.iter().map(|p| p.1).sum::<f64>() / ring.len() as f64;
    let cos_lat = avg_lat.to_radians().cos();
    let mut sum = 0.0;
    for pair in ring.windows(2) {
        let x1 = pair[0].0 * 111.32 * cos_lat;
        let y1 = pair[0].1 * 110.574;
        let x2 = pair[1].0 * 111.32 * cos_lat;
        let y2 = pair[1].1 * 110.574;
        sum += x1 * y2 - x2 * y1;
    }
    (sum * 0.5).abs()
}

fn dissolve_cells_to_features(
    cells: &HashSet<CellIndex>,
    severity: &str,
    fetched_on: &str,
    source_edited_on: Option<&str>,
) -> Result<Vec<Value>> {
    if cells.is_empty() {
        return Ok(Vec::new());
    }
    let solvent = SolventBuilder::new().build();
    let mp = solvent.dissolve(cells.iter().copied())?;
    let mut features = Vec::with_capacity(mp.0.len());

    for poly in mp.0 {
        let ext: Vec<(f64, f64)> = poly.exterior().coords().map(|c| (c.x, c.y)).collect();
        if ext.len() < 4 {
            continue;
        }
        let mut area_km2 = ring_area_km2(&ext);
        let mut rings: Vec<Vec<[f64; 2]>> = Vec::with_capacity(1 + poly.interiors().len());
        rings.push(ext.iter().map(|&(x, y)| [round4(x), round4(y)]).collect());
        for interior in poly.interiors() {
            let hole: Vec<(f64, f64)> = interior.coords().map(|c| (c.x, c.y)).collect();
            if hole.len() >= 4 {
                area_km2 = (area_km2 - ring_area_km2(&hole)).max(0.0);
                rings.push(hole.iter().map(|&(x, y)| [round4(x), round4(y)]).collect());
            }
        }
        let area_sq_mi = round1(area_km2 / 2.58999);
        let mut props = serde_json::Map::new();
        props.insert("severity".into(), json!(severity));
        props.insert("area_sq_mi".into(), json!(area_sq_mi));
        props.insert("source".into(), json!(FCC_SOURCE_LABEL));
        props.insert("source_url".into(), json!(FCC_SOURCE_URL));
        props.insert("fetched_on".into(), json!(fetched_on));
        if let Some(edited) = source_edited_on {
            props.insert("source_edited_on".into(), json!(edited));
        }
        features.push(json!({
            "type": "Feature",
            "geometry": {
                "type": "Polygon",
                "coordinates": rings
            },
            "properties": Value::Object(props)
        }));
    }
    Ok(features)
}

fn fetch_fcc_res7_for_bbox(bbox: [f64; 4]) -> Result<(HashSet<CellIndex>, HashSet<CellIndex>)> {
    let [min_lon, min_lat, max_lon, max_lat] = bbox;
    let geom_str = format!("{min_lon:.4},{min_lat:.4},{max_lon:.4},{max_lat:.4}");
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(45)))
        .build()
        .new_agent();

    let mut covered = HashSet::new();
    let mut weak = HashSet::new();
    let mut offset = 0usize;

    loop {
        let offset_str = offset.to_string();
        let count_str = PAGE_SIZE.to_string();
        let mut parsed_opt = None;
        let mut last_err = None;

        for attempt in 0..4 {
            let resp = agent
                .post(FCC_RES7_QUERY_URL)
                .header("User-Agent", "RideAtlas/1.0 (+https://ride.v79tx.com)")
                .send_form([
                    ("where", "1=1"),
                    ("geometry", geom_str.as_str()),
                    ("geometryType", "esriGeometryEnvelope"),
                    ("inSR", "4326"),
                    ("spatialRel", "esriSpatialRelIntersects"),
                    (
                        "outFields",
                        "h3_id,Best_Available_Tech,ATT_4GLTE_minsignal,TMobile_4GLTE_minsignal,Verizon_4GLTE_minsignal",
                    ),
                    ("returnGeometry", "false"),
                    ("resultOffset", offset_str.as_str()),
                    ("resultRecordCount", count_str.as_str()),
                    ("f", "json"),
                ]);

            match resp {
                Ok(mut r) => {
                    let body = r
                        .body_mut()
                        .read_to_string()
                        .context("Failed to read FCC Res-7 FeatureServer response")?;
                    match serde_json::from_str::<ArcGisQueryResponse>(&body) {
                        Ok(q) => {
                            parsed_opt = Some(q);
                            break;
                        }
                        Err(e) => last_err = Some(format!("JSON parse error: {e}")),
                    }
                }
                Err(e) => last_err = Some(e.to_string()),
            }
            thread::sleep(Duration::from_millis(700 * (1_u64 << attempt)));
        }

        let page = parsed_opt.ok_or_else(|| {
            anyhow!(
                "FCC Res-7 FeatureServer query failed for bbox {geom_str}: {}",
                last_err.unwrap_or_else(|| "unknown error".to_string())
            )
        })?;

        let batch_len = page.features.len();
        for feat in page.features {
            let Some(ref id_str) = feat.attributes.h3_id else {
                continue;
            };
            let Ok(raw) = u64::from_str_radix(id_str.trim(), 16) else {
                continue;
            };
            let Ok(cell) = CellIndex::try_from(raw) else {
                continue;
            };
            covered.insert(cell);
            if is_weak_hex(&feat.attributes) {
                weak.insert(cell);
            }
        }

        if batch_len < PAGE_SIZE && !page.exceeded_transfer_limit {
            break;
        }
        if batch_len == 0 {
            break;
        }
        offset += batch_len;
    }

    Ok((covered, weak))
}

/// Ensure `.cache/fcc-coverage/fcc-res7-zones-v1-<hash>.geojson` exists and return its path.
/// Reuses the cached GeoJSON offline when present; otherwise downloads FCC H3 Res-7
/// coverage cells for the catalog's disjoint route regions, dissolves adjacent cells
/// into clean Polygon zones (`no_service` + `weak`), and caches the result.
pub fn ensure_fcc_zones_cache(cache_dir: &Path, objects: &[CatalogObject]) -> Result<PathBuf> {
    fs::create_dir_all(cache_dir)?;
    let bboxes = merged_region_bboxes(objects);
    if bboxes.is_empty() {
        let empty_path = cache_dir.join("fcc-res7-zones-empty.geojson");
        if !empty_path.is_file() {
            fs::write(&empty_path, r#"{"type":"FeatureCollection","features":[]}"#)?;
        }
        return Ok(empty_path);
    }

    let cache_path = cache_dir.join(cache_filename_for_bboxes(&bboxes));
    if cache_path.is_file() && cache_path.metadata().map(|m| m.len() > 2).unwrap_or(false) {
        return Ok(cache_path);
    }

    let fetched_on = crate::scaffold::today_iso_date();
    let meta_agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .new_agent();
    let source_edited_on = fetch_fcc_source_edited_on(&meta_agent);

    let route_pts = subsample_route_coords(objects);
    let mut all_no_service = HashSet::new();
    let mut all_weak = HashSet::new();

    for bbox in &bboxes {
        eprintln!(
            "Fetching FCC H3 Res-7 coverage zones for bbox [{:.2}, {:.2}, {:.2}, {:.2}]...",
            bbox[0], bbox[1], bbox[2], bbox[3]
        );
        let (covered, weak) = fetch_fcc_res7_for_bbox(*bbox)?;
        let bbox_cells = enumerate_bbox_res7_cells(*bbox)?;
        let no_service =
            classify_uncovered_cells(&bbox_cells, &covered, &route_pts, ROUTE_PROXIMITY_KM);
        eprintln!(
            "  -> {} covered, {} weak, {} no_service Res-7 hexes",
            covered.len(),
            weak.len(),
            no_service.len()
        );
        all_no_service.extend(no_service);
        all_weak.extend(weak);
    }

    let mut features =
        dissolve_cells_to_features(&all_weak, "weak", &fetched_on, source_edited_on.as_deref())?;
    features.extend(dissolve_cells_to_features(
        &all_no_service,
        "no_service",
        &fetched_on,
        source_edited_on.as_deref(),
    )?);

    let fc = json!({
        "type": "FeatureCollection",
        "metadata": {
            "fetched_on": fetched_on,
            "source_edited_on": source_edited_on,
            "resolution": 7,
            "cache_version": CACHE_VERSION,
            "source": FCC_SOURCE_LABEL,
            "source_url": FCC_SOURCE_URL
        },
        "features": features
    });
    let encoded = serde_json::to_vec(&fc)?;
    let tmp_path = cache_path.with_extension("geojson.tmp");
    fs::write(&tmp_path, encoded)?;
    fs::rename(&tmp_path, &cache_path)?;
    Ok(cache_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog_model::{CatalogPayload, ObjectKey, RouteType};

    fn dummy_route(id: &str, coords: Vec<Coordinate>) -> CatalogObject {
        CatalogObject {
            schema_version: 1,
            source_path: format!("content/routes/{id}.json"),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: id.into(),
            },
            title: id.into(),
            summary: String::new(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Test".into(),
                color: "#000000".into(),
                distance_mi: 10.0,
                waypoints: vec![],
                via: String::new(),
                geometry_path: String::new(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: Some(coords),
        }
    }

    #[test]
    fn merges_overlapping_bboxes_and_separates_disjoint_regions() {
        let a = dummy_route("a", vec![[-98.0, 30.0], [-97.8, 30.2]]);
        let b = dummy_route("b", vec![[-97.7, 30.1], [-97.5, 30.3]]);
        let far = dummy_route("far", vec![[-103.5, 29.2], [-103.2, 29.5]]);
        let merged = merged_region_bboxes(&[a, b, far]);
        assert_eq!(merged.len(), 2);
        assert!(merged[0][0] < -103.5 && merged[0][2] > -103.2);
        assert!(merged[1][0] < -98.0 && merged[1][2] > -97.5);
    }

    #[test]
    fn dissolves_adjacent_h3_cells_and_excludes_exterior_uncovered() {
        let center = LatLng::new(30.3, -98.2).unwrap().to_cell(Resolution::Seven);
        let disk1: HashSet<CellIndex> = center.grid_disk::<Vec<_>>(1).into_iter().collect();
        let disk2: HashSet<CellIndex> = center.grid_disk::<Vec<_>>(2).into_iter().collect();
        let ring2: HashSet<CellIndex> = disk2.difference(&disk1).copied().collect();

        // Treat disk2 as bbox, ring2 as covered, disk1 as uncovered interior hole.
        let no_service = classify_uncovered_cells(&disk2, &ring2, &[], 0.0);
        assert_eq!(no_service, disk1);

        // If one cell on the boundary is uncovered (and no route nearby), BFS excludes it.
        let mut partial_covered = ring2.clone();
        let boundary_cell = *ring2.iter().next().unwrap();
        partial_covered.remove(&boundary_cell);
        let with_open_side = classify_uncovered_cells(&disk2, &partial_covered, &[], 0.0);
        assert!(with_open_side.is_empty());

        let feats =
            dissolve_cells_to_features(&no_service, "no_service", "2026-12-27", Some("2026-11-15"))
                .unwrap();
        assert_eq!(feats.len(), 1);
        assert_eq!(feats[0]["geometry"]["type"], "Polygon");
        assert_eq!(feats[0]["properties"]["fetched_on"], "2026-12-27");
        assert_eq!(feats[0]["properties"]["source_edited_on"], "2026-11-15");
        assert!(feats[0]["properties"]["area_sq_mi"].as_f64().unwrap() > 10.0);
    }

    #[test]
    fn converts_epoch_ms_and_reads_metadata() {
        assert_eq!(
            epoch_ms_to_iso_date(1_735_689_600_000).as_deref(),
            Some("2025-01-01")
        );
        assert_eq!(epoch_ms_to_iso_date(0), None);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("fcc.geojson");
        fs::write(
            &p,
            r#"{"type":"FeatureCollection","metadata":{"fetched_on":"2026-12-27","source_edited_on":"2026-11-01","resolution":7},"features":[]}"#,
        )
        .unwrap();
        let meta = read_fcc_zones_metadata(&p).unwrap();
        assert_eq!(meta.fetched_on.as_deref(), Some("2026-12-27"));
        assert_eq!(meta.source_edited_on.as_deref(), Some("2026-11-01"));
        assert_eq!(meta.resolution, 7);
    }
}
