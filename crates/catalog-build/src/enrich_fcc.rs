use anyhow::{Context, Result, anyhow};
use catalog_model::{Coordinate, DeadZoneSegment, RouteCoverage};
use serde::Deserialize;
use std::{thread, time::Duration};

const SAMPLE_STEP_M: f64 = 600.0; // ~0.37 mi (matches H3 Resolution 8 hex ~0.9 km diameter)
const MIN_DEAD_ZONE_MI: f64 = 0.5;
const FCC_SOURCE: &str = "FCC Broadband Data Collection (Mobile 4G/5G)";
pub const FCC_SOURCE_URL: &str = "https://broadbandmap.fcc.gov/location-summary/mobile";
const FCC_RES8_QUERY_URL: &str = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/2/query";

#[derive(Deserialize)]
struct ArcGisFeatureCollection {
    #[serde(default)]
    features: Vec<ArcGisFeature>,
    #[serde(rename = "exceededTransferLimit", default)]
    exceeded_transfer_limit: bool,
}

#[derive(Deserialize)]
struct ArcGisFeature {
    properties: ArcGisProps,
    geometry: Option<ArcGisGeom>,
}

#[derive(Deserialize)]
struct ArcGisProps {
    #[serde(rename = "Best_Available_Tech")]
    best_available_tech: Option<i32>,
    #[serde(rename = "ATT_4GLTE_minsignal")]
    att_4g: Option<i32>,
    #[serde(rename = "TMobile_4GLTE_minsignal")]
    tmobile_4g: Option<i32>,
    #[serde(rename = "Verizon_4GLTE_minsignal")]
    verizon_4g: Option<i32>,
}

#[derive(Deserialize)]
struct ArcGisGeom {
    #[serde(rename = "type")]
    kind: String,
    coordinates: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellState {
    Covered,
    Weak,
    NoService,
}

struct HexPoly {
    ring: Vec<Coordinate>,
    min_lon: f64,
    max_lon: f64,
    min_lat: f64,
    max_lat: f64,
    state: CellState,
}

fn round1(v: f64) -> f64 {
    let r = (v * 10.0).round() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

fn point_in_ring(pt: Coordinate, ring: &[Coordinate]) -> bool {
    let mut inside = false;
    let x = pt[0];
    let y = pt[1];
    let mut j = ring.len().saturating_sub(1);
    for i in 0..ring.len() {
        let xi = ring[i][0];
        let yi = ring[i][1];
        let xj = ring[j][0];
        let yj = ring[j][1];
        let intersect =
            ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-12) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn parse_ring(val: &serde_json::Value) -> Option<Vec<Coordinate>> {
    let arr = val.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for pt in arr {
        let pair = pt.as_array()?;
        if pair.len() >= 2 {
            out.push([pair[0].as_f64()?, pair[1].as_f64()?]);
        }
    }
    if out.len() >= 3 { Some(out) } else { None }
}

fn classify_hex(props: &ArcGisProps) -> CellState {
    let tech = props.best_available_tech.unwrap_or(7);
    if tech >= 7 {
        return CellState::NoService;
    }
    // Codes 2, 4, 6 = Outdoor Stationary only (no in-vehicle mobile signal)
    let outdoor_only = matches!(tech, 2 | 4 | 6);
    let carriers_present = usize::from(props.att_4g.is_some())
        + usize::from(props.tmobile_4g.is_some())
        + usize::from(props.verizon_4g.is_some());
    if outdoor_only || carriers_present <= 1 {
        CellState::Weak
    } else {
        CellState::Covered
    }
}

fn fetch_fcc_hexes_for_polyline(polyline: &[Coordinate]) -> Result<Vec<HexPoly>> {
    // Chunk polyline into <= 60-vertex segments so POST body stays compact and under 2000-hex limit
    let mut hexes = Vec::new();
    let chunk_size = 55;
    let mut start = 0;

    while start < polyline.len() {
        let end = (start + chunk_size).min(polyline.len());
        let slice = &polyline[start..end];
        if slice.len() < 2 {
            break;
        }
        let paths_json = serde_json::json!({
            "paths": [slice],
            "spatialReference": { "wkid": 4326 }
        })
        .to_string();

        let mut offset = 0_usize;
        loop {
            let offset_str = offset.to_string();
            let mut parsed_opt = None;
            let mut last_err = None;
            for attempt in 0..4 {
                let resp = ureq::post(FCC_RES8_QUERY_URL)
                    .header("User-Agent", "RideAtlas/1.0 (https://ride.v79tx.com)")
                    .send_form([
                        ("where", "1=1"),
                        ("geometry", paths_json.as_str()),
                        ("geometryType", "esriGeometryPolyline"),
                        ("inSR", "4326"),
                        ("spatialRel", "esriSpatialRelIntersects"),
                        (
                            "outFields",
                            "Best_Available_Tech,ATT_4GLTE_minsignal,TMobile_4GLTE_minsignal,Verizon_4GLTE_minsignal",
                        ),
                        ("returnGeometry", "true"),
                        ("outSR", "4326"),
                        ("resultOffset", offset_str.as_str()),
                        ("resultRecordCount", "2000"),
                        ("f", "geojson"),
                    ]);

                match resp {
                    Ok(mut r) => {
                        let body = r
                            .body_mut()
                            .read_to_string()
                            .context("Failed to read FCC FeatureServer response")?;
                        match serde_json::from_str::<ArcGisFeatureCollection>(&body) {
                            Ok(fc) => {
                                parsed_opt = Some(fc);
                                break;
                            }
                            Err(e) => {
                                last_err = Some(format!("JSON parse error: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        last_err = Some(e.to_string());
                    }
                }
                thread::sleep(Duration::from_millis(600 * (1_u64 << attempt)));
            }

            let fc = parsed_opt.ok_or_else(|| {
                anyhow!(
                    "FCC FeatureServer query failed: {}",
                    last_err.unwrap_or_else(|| "unknown error".to_string())
                )
            })?;
            let batch_len = fc.features.len();
            for feat in fc.features {
                let state = classify_hex(&feat.properties);
                let Some(geom) = feat.geometry else {
                    continue;
                };
                let rings: Vec<Vec<Coordinate>> = match geom.kind.as_str() {
                    "Polygon" => geom
                        .coordinates
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(parse_ring)
                        .into_iter()
                        .collect(),
                    "MultiPolygon" => geom
                        .coordinates
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|poly| poly.as_array()?.first().and_then(parse_ring))
                        .collect(),
                    _ => Vec::new(),
                };
                for ring in rings {
                    let mut min_lon = f64::INFINITY;
                    let mut max_lon = f64::NEG_INFINITY;
                    let mut min_lat = f64::INFINITY;
                    let mut max_lat = f64::NEG_INFINITY;
                    for c in &ring {
                        min_lon = min_lon.min(c[0]);
                        max_lon = max_lon.max(c[0]);
                        min_lat = min_lat.min(c[1]);
                        max_lat = max_lat.max(c[1]);
                    }
                    hexes.push(HexPoly {
                        ring,
                        min_lon,
                        max_lon,
                        min_lat,
                        max_lat,
                        state,
                    });
                }
            }

            if !fc.exceeded_transfer_limit || batch_len == 0 {
                break;
            }
            offset += batch_len;
        }

        if end >= polyline.len() {
            break;
        }
        start = end - 1;
    }

    Ok(hexes)
}

fn state_at_point(pt: Coordinate, hexes: &[HexPoly]) -> CellState {
    let mut best = CellState::NoService;
    for h in hexes {
        if pt[0] < h.min_lon || pt[0] > h.max_lon || pt[1] < h.min_lat || pt[1] > h.max_lat {
            continue;
        }
        if point_in_ring(pt, &h.ring) {
            match h.state {
                CellState::Covered => return CellState::Covered,
                CellState::Weak => best = CellState::Weak,
                CellState::NoService => {}
            }
        }
    }
    best
}

pub fn enrich_route_from_fcc(coords: &[Coordinate], updated_on: &str) -> Result<RouteCoverage> {
    if coords.len() < 2 {
        return Err(anyhow!("Route geometry has fewer than 2 coordinates"));
    }

    let sampled = crate::enrich::sample_along_track(coords, 500, SAMPLE_STEP_M);
    let total_mi = sampled.last().map(|(d, _)| *d).unwrap_or(0.0).max(0.1);
    let sample_coords: Vec<Coordinate> = sampled.iter().map(|(_, c)| *c).collect();

    let hexes = fetch_fcc_hexes_for_polyline(&sample_coords)?;

    let states: Vec<CellState> = sample_coords
        .iter()
        .map(|&pt| state_at_point(pt, &hexes))
        .collect();

    let mut no_service_mi = 0.0_f64;
    let mut weak_signal_mi = 0.0_f64;
    let mut dead_zones: Vec<DeadZoneSegment> = Vec::new();

    let mut i = 0;
    while i < states.len() {
        let st = states[i];
        if st == CellState::Covered {
            i += 1;
            continue;
        }
        let start = i;
        while i < states.len() && states[i] == st {
            i += 1;
        }
        let end_idx = i - 1;
        let seg_start_mi = if start > 0 {
            (sampled[start - 1].0 + sampled[start].0) * 0.5
        } else {
            sampled[start].0
        };
        let seg_end_mi = if end_idx + 1 < sampled.len() {
            (sampled[end_idx].0 + sampled[end_idx + 1].0) * 0.5
        } else {
            sampled[end_idx].0
        };
        let len_mi = (seg_end_mi - seg_start_mi).max(0.0);
        match st {
            CellState::NoService => no_service_mi += len_mi,
            CellState::Weak => weak_signal_mi += len_mi,
            CellState::Covered => {}
        }
        if len_mi >= MIN_DEAD_ZONE_MI {
            let mut seg_coords = Vec::new();
            if start > 0 {
                seg_coords.push(sampled[start - 1].1);
            }
            for &(_, c) in &sampled[start..=end_idx] {
                seg_coords.push(c);
            }
            if end_idx + 1 < sampled.len() {
                seg_coords.push(sampled[end_idx + 1].1);
            }
            // Keep coordinates compact (<= 40 pts per segment)
            if seg_coords.len() > 40 {
                let stride = (seg_coords.len() / 35).max(2);
                let last = *seg_coords.last().unwrap();
                seg_coords = seg_coords.into_iter().step_by(stride).collect();
                if seg_coords.last() != Some(&last) {
                    seg_coords.push(last);
                }
            }
            dead_zones.push(DeadZoneSegment {
                start_mi: round1(seg_start_mi),
                end_mi: round1(seg_end_mi),
                length_mi: round1(len_mi),
                severity: if st == CellState::NoService {
                    "no_service".to_string()
                } else {
                    "weak".to_string()
                },
                coordinates: seg_coords,
            });
        }
    }

    let longest_dead_zone_mi = dead_zones
        .iter()
        .filter(|d| d.severity == "no_service")
        .map(|d| d.length_mi)
        .fold(0.0_f64, f64::max);

    Ok(RouteCoverage {
        no_service_mi: round1(no_service_mi),
        no_service_pct: round1((no_service_mi / total_mi * 100.0).min(100.0)),
        longest_dead_zone_mi: round1(longest_dead_zone_mi),
        weak_signal_mi: round1(weak_signal_mi),
        dead_zones,
        source: FCC_SOURCE.to_string(),
        source_url: FCC_SOURCE_URL.to_string(),
        updated_on: updated_on.to_string(),
    })
}
