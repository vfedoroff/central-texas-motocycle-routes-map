use anyhow::{Context, Result, anyhow, bail};
use catalog_model::{
    CatalogPayload, Coordinate, ElevationSample, ObjectKind, RouteElevation, RouteMetricsEntry,
    RouteType, current_utc_yyyy_mm_dd, load_catalog, load_route_metrics, load_route_overrides,
    save_route_metrics,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::PathBuf, thread, time::Duration};

const METERS_PER_MILE: f64 = 1609.344;
const FEET_PER_METER: f64 = 3.28084;
const MAX_SAMPLE_POINTS: usize = 200;
const MIN_SAMPLE_STEP_M: f64 = 250.0;
const OPENTOPODATA_BATCH_SIZE: usize = 100;
const OPENTOPODATA_DELAY_MS: u64 = 1150;
const ELEVATION_HYSTERESIS_FT: f64 = 15.0;
const GRADE_WINDOW_M: f64 = 250.0;
const PROFILE_TARGET_POINTS: usize = 80;
const ELEVATION_SOURCE: &str = "USGS NED 10m (OpenTopoData)";

#[derive(Clone, Debug)]
pub struct EnrichOptions {
    pub root: PathBuf,
    pub routes: Vec<String>,
    pub force: bool,
    pub only: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct EnrichReport {
    pub updated: usize,
    pub skipped: usize,
    pub total_routes: usize,
}

#[derive(Deserialize)]
struct OpenTopoDataResult {
    elevation: Option<f64>,
}

#[derive(Deserialize)]
struct OpenTopoDataResponse {
    status: String,
    results: Vec<OpenTopoDataResult>,
}

fn haversine_m(p1: Coordinate, p2: Coordinate) -> f64 {
    let lat1 = p1[1].to_radians();
    let lat2 = p2[1].to_radians();
    let dlat = (p2[1] - p1[1]).to_radians();
    let dlon = (p2[0] - p1[0]).to_radians();
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    6_371_008.8 * 2.0 * a.sqrt().asin()
}

pub fn geometry_sha256(coords: &[Coordinate]) -> String {
    let mut hasher = Sha256::new();
    for c in coords {
        hasher.update(format!("{:.6},{:.6};", c[0], c[1]).as_bytes());
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn sample_along_track(
    coords: &[Coordinate],
    max_points: usize,
    min_step_m: f64,
) -> Vec<(f64, Coordinate)> {
    if coords.is_empty() {
        return Vec::new();
    }
    if coords.len() == 1 {
        return vec![(0.0, coords[0])];
    }

    let mut cum_m = Vec::with_capacity(coords.len());
    cum_m.push(0.0_f64);
    for w in coords.windows(2) {
        let prev = *cum_m.last().unwrap_or(&0.0);
        cum_m.push(prev + haversine_m(w[0], w[1]));
    }
    let total_m = *cum_m.last().unwrap_or(&0.0);
    if total_m <= 1.0 {
        return vec![(0.0, coords[0])];
    }

    let step_m = (total_m / (max_points.saturating_sub(1).max(1) as f64)).max(min_step_m);
    let mut out = Vec::new();
    out.push((0.0, coords[0]));

    let mut target_m = step_m;
    let mut seg_idx = 0;

    while target_m < total_m - 1.0 {
        while seg_idx + 1 < coords.len() && cum_m[seg_idx + 1] < target_m {
            seg_idx += 1;
        }
        if seg_idx + 1 >= coords.len() {
            break;
        }
        let d0 = cum_m[seg_idx];
        let d1 = cum_m[seg_idx + 1];
        let span = (d1 - d0).max(1e-6);
        let t = ((target_m - d0) / span).clamp(0.0, 1.0);
        let a = coords[seg_idx];
        let b = coords[seg_idx + 1];
        let pt = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        out.push((target_m / METERS_PER_MILE, pt));
        target_m += step_m;
    }

    if let Some(&last) = coords.last() {
        out.push((total_m / METERS_PER_MILE, last));
    }
    out
}

fn fetch_elevation_batch(coords: &[Coordinate]) -> Result<Vec<f64>> {
    let locations = coords
        .iter()
        .map(|c| format!("{:.5},{:.5}", c[1], c[0]))
        .collect::<Vec<_>>()
        .join("|");
    let url = format!("https://api.opentopodata.org/v1/ned10m?locations={locations}");

    let mut last_err = None;
    for attempt in 0..5 {
        match ureq::get(&url).call() {
            Ok(mut resp) => {
                let body = resp
                    .body_mut()
                    .read_to_string()
                    .context("Failed to read OpenTopoData elevation response")?;
                let parsed: OpenTopoDataResponse = serde_json::from_str(&body)
                    .context("Failed to parse OpenTopoData elevation JSON")?;
                if parsed.status != "OK" {
                    bail!("OpenTopoData returned status '{}'", parsed.status);
                }
                if parsed.results.len() != coords.len() {
                    bail!(
                        "OpenTopoData returned {} elevations for {} points",
                        parsed.results.len(),
                        coords.len()
                    );
                }
                let mut out = Vec::with_capacity(coords.len());
                let mut last_valid = 0.0_f64;
                for r in parsed.results {
                    let val = r.elevation.unwrap_or(last_valid);
                    last_valid = val;
                    out.push(val);
                }
                return Ok(out);
            }
            Err(err) => {
                last_err = Some(err.to_string());
                let wait_ms = 1500_u64 * (1_u64 << attempt);
                thread::sleep(Duration::from_millis(wait_ms));
            }
        }
    }

    Err(anyhow!(
        "OpenTopoData elevation request failed after retries: {}",
        last_err.unwrap_or_else(|| "unknown error".to_string())
    ))
}

fn fetch_elevations_m(coords: &[Coordinate]) -> Result<Vec<f64>> {
    let mut all = Vec::with_capacity(coords.len());
    for chunk in coords.chunks(OPENTOPODATA_BATCH_SIZE) {
        let batch = fetch_elevation_batch(chunk)?;
        all.extend(batch);
        thread::sleep(Duration::from_millis(OPENTOPODATA_DELAY_MS));
    }
    Ok(all)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Compute elevation statistics and a compact profile from `(distance_mi, elevation_m)` samples.
pub fn compute_route_elevation(
    samples_m: &[(f64, f64)],
    source: &str,
    updated_on: &str,
) -> Option<RouteElevation> {
    if samples_m.len() < 2 {
        return None;
    }

    let total_mi = samples_m.last()?.0;
    if total_mi <= 0.05 {
        return None;
    }

    let raw_ft: Vec<f64> = samples_m.iter().map(|(_, m)| m * FEET_PER_METER).collect();

    // Light 3-point weighted smoothing [0.25, 0.5, 0.25] preserving endpoints.
    let mut smooth_ft = raw_ft.clone();
    if raw_ft.len() >= 3 {
        for i in 1..raw_ft.len() - 1 {
            smooth_ft[i] = 0.25 * raw_ft[i - 1] + 0.5 * raw_ft[i] + 0.25 * raw_ft[i + 1];
        }
    }

    // Hysteresis gain/loss accumulation to avoid counting tiny DEM noise.
    let mut gain_ft = 0.0_f64;
    let mut loss_ft = 0.0_f64;
    let mut anchor = smooth_ft[0];
    for &elev in &smooth_ft[1..] {
        let diff = elev - anchor;
        if diff >= ELEVATION_HYSTERESIS_FT {
            gain_ft += diff;
            anchor = elev;
        } else if diff <= -ELEVATION_HYSTERESIS_FT {
            loss_ft += -diff;
            anchor = elev;
        }
    }

    let mut min_ft = f64::INFINITY;
    let mut max_ft = f64::NEG_INFINITY;
    let mut min_idx = 0;
    let mut max_idx = 0;
    for (i, &elev) in smooth_ft.iter().enumerate() {
        if elev < min_ft {
            min_ft = elev;
            min_idx = i;
        }
        if elev > max_ft {
            max_ft = elev;
            max_idx = i;
        }
    }

    // Max sustained grade over >= GRADE_WINDOW_M horizontal distance.
    let mut max_grade_pct = 0.0_f64;
    for i in 0..samples_m.len() {
        let d0_m = samples_m[i].0 * METERS_PER_MILE;
        let e0_m = smooth_ft[i] / FEET_PER_METER;
        let mut j = i + 1;
        while j < samples_m.len() && (samples_m[j].0 * METERS_PER_MILE - d0_m) < GRADE_WINDOW_M {
            j += 1;
        }
        if j < samples_m.len() {
            let dx_m = samples_m[j].0 * METERS_PER_MILE - d0_m;
            if dx_m >= GRADE_WINDOW_M * 0.9 {
                let dz_m = (smooth_ft[j] / FEET_PER_METER - e0_m).abs();
                let grade = (dz_m / dx_m) * 100.0;
                if grade <= 30.0 {
                    max_grade_pct = max_grade_pct.max(grade);
                }
            }
        }
    }

    // Downsample profile to ~PROFILE_TARGET_POINTS while retaining endpoints, min, and max.
    let n = smooth_ft.len();
    let mut keep_indices = Vec::new();
    if n <= PROFILE_TARGET_POINTS {
        keep_indices.extend(0..n);
    } else {
        let step = (n - 1) as f64 / (PROFILE_TARGET_POINTS - 1) as f64;
        for k in 0..PROFILE_TARGET_POINTS {
            keep_indices.push(((k as f64) * step).round() as usize);
        }
        keep_indices.push(min_idx);
        keep_indices.push(max_idx);
        keep_indices.sort_unstable();
        keep_indices.dedup();
    }

    let profile: Vec<ElevationSample> = keep_indices
        .into_iter()
        .map(|i| ElevationSample {
            distance_mi: round1(samples_m[i].0),
            elevation_ft: smooth_ft[i].round() as i32,
        })
        .collect();

    let min_i32 = min_ft.round() as i32;
    let max_i32 = max_ft.round() as i32;
    let relief_ft = (max_i32 - min_i32).max(0) as u32;
    let gain_u32 = gain_ft.round() as u32;
    let loss_u32 = loss_ft.round() as u32;

    Some(RouteElevation {
        gain_ft: gain_u32,
        loss_ft: loss_u32,
        gain_per_mile_ft: round1(gain_u32 as f64 / total_mi),
        min_ft: min_i32,
        max_ft: max_i32,
        relief_ft,
        max_grade_pct: round1(max_grade_pct),
        profile,
        source: source.to_string(),
        updated_on: updated_on.to_string(),
    })
}

pub fn enrich_routes(opts: &EnrichOptions) -> Result<EnrichReport> {
    let only = opts.only.as_deref().unwrap_or("all");
    if !matches!(only, "all" | "elevation" | "osm" | "coverage") {
        bail!(
            "Unsupported --only value '{}'. Supported values: elevation, osm, coverage, all",
            only
        );
    }
    let want_elevation = matches!(only, "all" | "elevation");
    let want_osm = matches!(only, "all" | "osm");
    let want_coverage = matches!(only, "all" | "coverage");

    let catalog = load_catalog(&opts.root)
        .map_err(|diags| anyhow!("Failed to load catalog ({} error(s))", diags.len()))?;
    let mut metrics_file = load_route_metrics(&opts.root).map_err(|e| anyhow!(e))?;
    let overrides_file = load_route_overrides(&opts.root).map_err(|e| anyhow!(e))?;
    let today = current_utc_yyyy_mm_dd();

    let route_objects: Vec<_> = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .collect();

    let existing_route_ids: HashSet<&str> =
        route_objects.iter().map(|o| o.key.id.as_str()).collect();

    // Prune entries for deleted routes when running full catalog pass.
    if opts.routes.is_empty() {
        metrics_file
            .routes
            .retain(|id, _| existing_route_ids.contains(id.as_str()));
    } else {
        for requested in &opts.routes {
            if !existing_route_ids.contains(requested.as_str()) {
                bail!("Unknown route id '{}'", requested);
            }
        }
    }

    let filter_set: HashSet<&str> = opts.routes.iter().map(String::as_str).collect();
    let mut report = EnrichReport {
        total_routes: route_objects.len(),
        ..Default::default()
    };

    for obj in route_objects {
        if !filter_set.is_empty() && !filter_set.contains(obj.key.id.as_str()) {
            continue;
        }
        let coords = obj.geometry.as_deref().unwrap_or(&[]);
        if coords.len() < 2 {
            report.skipped += 1;
            continue;
        }
        let route_type = match &obj.payload {
            CatalogPayload::Route { route_type, .. } => *route_type,
            _ => RouteType::Corridor,
        };

        let geom_hash = geometry_sha256(coords);
        let existing = metrics_file.routes.get(&obj.key.id);
        let hash_changed = existing.is_none_or(|e| e.geometry_sha256 != geom_hash);

        let needs_elevation = want_elevation
            && (opts.force || hash_changed || existing.is_none_or(|e| e.elevation.is_none()));
        let needs_osm = want_osm
            && (opts.force
                || hash_changed
                || existing.is_none_or(|e| {
                    e.fuel.is_none() || e.surface.is_none() || e.water_crossings.is_none()
                }));
        let needs_coverage = want_coverage
            && (opts.force || hash_changed || existing.is_none_or(|e| e.coverage.is_none()));

        if !needs_elevation && !needs_osm && !needs_coverage {
            report.skipped += 1;
            continue;
        }

        let mut updated_elevation = existing.and_then(|e| e.elevation.clone());
        let mut updated_fuel = existing.and_then(|e| e.fuel.clone());
        let mut updated_surface = existing.and_then(|e| e.surface.clone());
        let mut updated_water = existing.and_then(|e| e.water_crossings.clone());
        let mut updated_coverage = existing.and_then(|e| e.coverage.clone());

        if needs_elevation {
            let sampled = sample_along_track(coords, MAX_SAMPLE_POINTS, MIN_SAMPLE_STEP_M);
            let sample_coords: Vec<Coordinate> = sampled.iter().map(|(_, c)| *c).collect();
            eprintln!(
                "  [enrich:elevation] {} ({} sample points)...",
                obj.key.id,
                sample_coords.len()
            );
            let elevations_m = fetch_elevations_m(&sample_coords)
                .with_context(|| format!("Failed to fetch elevation for route '{}'", obj.key.id))?;
            let pairs: Vec<(f64, f64)> = sampled
                .iter()
                .zip(elevations_m.iter())
                .map(|((d, _), &e)| (*d, e))
                .collect();

            let elevation = compute_route_elevation(&pairs, ELEVATION_SOURCE, &today);
            if let Some(ref elev) = elevation {
                eprintln!(
                    "                     +{} ft ({} ft/mi), {}–{} ft, max grade {}%",
                    elev.gain_ft,
                    elev.gain_per_mile_ft,
                    elev.min_ft,
                    elev.max_ft,
                    elev.max_grade_pct
                );
            }
            updated_elevation = elevation;
        }

        if needs_osm {
            eprintln!("  [enrich:osm] {}...", obj.key.id);
            let ov = overrides_file.routes.get(&obj.key.id);
            let osm = crate::enrich_osm::enrich_route_from_osm(
                coords,
                route_type,
                &catalog,
                ov,
                &overrides_file.favorite_fuel_stops,
                &today,
            )
            .with_context(|| format!("Failed to fetch OSM metrics for route '{}'", obj.key.id))?;
            eprintln!(
                "               fuel: {} stops (max gap {:.1} mi) | unpaved: {:.1} mi | LWC: {}",
                osm.fuel.stop_count,
                osm.fuel.max_gap_mi,
                osm.surface.unpaved_mi,
                osm.water_crossings.count
            );
            updated_fuel = Some(osm.fuel);
            updated_surface = Some(osm.surface);
            updated_water = Some(osm.water_crossings);
            thread::sleep(Duration::from_millis(900));
        }

        if needs_coverage {
            eprintln!("  [enrich:coverage] {}...", obj.key.id);
            let cov =
                crate::enrich_fcc::enrich_route_from_fcc(coords, &today).with_context(|| {
                    format!("Failed to fetch FCC coverage for route '{}'", obj.key.id)
                })?;
            eprintln!(
                "                    no service: {:.1} mi ({:.0}%, longest {:.1} mi) | weak: {:.1} mi",
                cov.no_service_mi, cov.no_service_pct, cov.longest_dead_zone_mi, cov.weak_signal_mi
            );
            updated_coverage = Some(cov);
            thread::sleep(Duration::from_millis(200));
        }

        let entry = metrics_file
            .routes
            .entry(obj.key.id.clone())
            .or_insert_with(|| RouteMetricsEntry {
                geometry_sha256: geom_hash.clone(),
                ..Default::default()
            });
        entry.geometry_sha256 = geom_hash;
        entry.elevation = updated_elevation;
        entry.fuel = updated_fuel;
        entry.surface = updated_surface;
        entry.water_crossings = updated_water;
        entry.coverage = updated_coverage;
        report.updated += 1;

        // Save incrementally so partial progress survives network hiccups.
        save_route_metrics(&opts.root, &metrics_file).map_err(|e| anyhow!(e))?;
    }

    // Ensure file is saved even if only deletions occurred.
    save_route_metrics(&opts.root, &metrics_file).map_err(|e| anyhow!(e))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevation_stats_apply_hysteresis_and_compute_grade() {
        // 4 miles: 0->2 mi climbs 300m (~984 ft), 2->4 mi descends 200m (~656 ft)
        let mut samples = Vec::new();
        for i in 0..=40 {
            let dist_mi = i as f64 * 0.1;
            let elev_m = if i <= 20 {
                200.0 + (i as f64) * 15.0
            } else {
                500.0 - ((i - 20) as f64) * 10.0
            };
            samples.push((dist_mi, elev_m));
        }
        let elev =
            compute_route_elevation(&samples, "Test DEM", "2026-12-23").expect("valid elevation");
        assert!(
            elev.gain_ft >= 940 && elev.gain_ft <= 1020,
            "gain={}",
            elev.gain_ft
        );
        assert!(
            elev.loss_ft >= 610 && elev.loss_ft <= 690,
            "loss={}",
            elev.loss_ft
        );
        assert!(
            elev.min_ft >= 640 && elev.min_ft <= 670,
            "min={}",
            elev.min_ft
        );
        assert!(
            elev.max_ft >= 1620 && elev.max_ft <= 1650,
            "max={}",
            elev.max_ft
        );
        assert!(
            elev.max_grade_pct >= 8.5 && elev.max_grade_pct <= 10.0,
            "grade={}",
            elev.max_grade_pct
        );
        assert!(!elev.profile.is_empty());
    }

    #[test]
    fn flat_route_with_tiny_dem_ripple_has_zero_gain() {
        let samples: Vec<(f64, f64)> = (0..=20)
            .map(|i| (i as f64 * 0.5, 300.0 + if i % 2 == 0 { 0.8 } else { -0.8 }))
            .collect();
        let elev = compute_route_elevation(&samples, "Test DEM", "2026-12-23")
            .expect("valid flat elevation");
        assert_eq!(elev.gain_ft, 0);
        assert_eq!(elev.loss_ft, 0);
    }
}
