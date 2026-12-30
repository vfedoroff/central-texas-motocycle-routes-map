use catalog_model::StopDetail;
use serde_json::{Value, json};

pub const MAX_GPX_TRACK_SEGMENT_M: f64 = 250.0;
pub const MAX_GPX_ROUTE_POINTS: usize = 95;
const LOOP_FINISH_OFFSET_M: f64 = 150.0;
const MIN_ROUTE_SPACING_M: f64 = 800.0;
const DEFAULT_ROUTE_SPACING_M: f64 = 3_000.0;
const INTERSECTION_TURN_DEG: f64 = 50.0;

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn haversine_m(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    let lon1 = a[0].to_radians();
    let lat1 = a[1].to_radians();
    let lon2 = b[0].to_radians();
    let lat2 = b[1].to_radians();
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let sin_lat = (dlat / 2.0).sin();
    let sin_lon = (dlon / 2.0).sin();
    let h = sin_lat * sin_lat + lat1.cos() * lat2.cos() * sin_lon * sin_lon;
    2.0 * 6_371_000.0 * h.min(1.0).sqrt().asin()
}

fn initial_bearing_deg(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    let lon1 = a[0].to_radians();
    let lat1 = a[1].to_radians();
    let lon2 = b[0].to_radians();
    let lat2 = b[1].to_radians();
    let dlon = lon2 - lon1;
    let x = dlon.sin() * lat2.cos();
    let y = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    x.atan2(y).to_degrees().rem_euclid(360.0)
}

fn turn_angle_deg(b1: f64, b2: f64) -> f64 {
    let diff = (b1 - b2).abs().rem_euclid(360.0);
    diff.min(360.0 - diff)
}

fn local_turn_angle_deg(coords: &[[f64; 2]], idx: usize) -> f64 {
    if idx == 0 || idx + 1 >= coords.len() {
        return 0.0;
    }
    let prev = &coords[idx - 1];
    let curr = &coords[idx];
    let next = &coords[idx + 1];
    if haversine_m(prev, curr) < 0.5 || haversine_m(curr, next) < 0.5 {
        return 0.0;
    }
    turn_angle_deg(
        initial_bearing_deg(prev, curr),
        initial_bearing_deg(curr, next),
    )
}

/// Densify a route coordinate sequence so no consecutive segment exceeds `max_segment_m`.
/// Preserves every original vertex verbatim (including exact loop closure).
pub fn densify_track_coords(coords: &[[f64; 2]], max_segment_m: f64) -> Vec<[f64; 2]> {
    if coords.len() < 2 || max_segment_m <= 0.0 {
        return coords.to_vec();
    }

    let mut out = Vec::with_capacity(coords.len());
    out.push(coords[0]);

    for pair in coords.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let dist = haversine_m(&a, &b);
        if dist > max_segment_m {
            let steps = (dist / max_segment_m).ceil() as usize;
            for step in 1..steps {
                let t = step as f64 / steps as f64;
                let lon = round6(a[0] + (b[0] - a[0]) * t);
                let lat = round6(a[1] + (b[1] - a[1]) * t);
                out.push([lon, lat]);
            }
        }
        out.push(b);
    }

    out
}

fn cumulative_lengths_m(coords: &[[f64; 2]]) -> Vec<f64> {
    let mut cum = Vec::with_capacity(coords.len());
    cum.push(0.0);
    for pair in coords.windows(2) {
        let next = cum.last().copied().unwrap_or(0.0) + haversine_m(&pair[0], &pair[1]);
        cum.push(next);
    }
    cum
}

fn perp_distance_m(p: [f64; 2], a: [f64; 2], b: [f64; 2], cos_lat: f64) -> f64 {
    let kx = 111_320.0 * cos_lat;
    let ky = 110_540.0;
    let px = p[0] * kx;
    let py = p[1] * ky;
    let ax = a[0] * kx;
    let ay = a[1] * ky;
    let bx = b[0] * kx;
    let by = b[1] * ky;
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-10 {
        return (px - ax).hypot(py - ay);
    }
    ((px - ax) * dy - (py - ay) * dx).abs() / len_sq.sqrt()
}

/// Nudge an interior candidate index forward by ~150-250 m along the road if it lands
/// right on a sharp corner (> 50°), avoiding GPS misfires at intersections.
fn nudge_off_intersection(
    coords: &[[f64; 2]],
    cum: &[f64],
    idx: usize,
    upper_exclusive: usize,
) -> usize {
    if local_turn_angle_deg(coords, idx) <= INTERSECTION_TURN_DEG {
        return idx;
    }
    let start_d = cum[idx];
    let mut fallback = None;
    for (j, &d) in cum
        .iter()
        .enumerate()
        .take(upper_exclusive)
        .skip(idx.saturating_add(1))
    {
        let advance = d - start_d;
        if advance > 250.0 {
            break;
        }
        if advance >= 150.0 && local_turn_angle_deg(coords, j) <= INTERSECTION_TURN_DEG {
            return j;
        }
        if advance >= 50.0
            && fallback.is_none()
            && local_turn_angle_deg(coords, j) <= INTERSECTION_TURN_DEG
        {
            fallback = Some(j);
        }
    }
    fallback.unwrap_or(idx)
}

/// Select up to `MAX_GPX_ROUTE_POINTS` road-placed shaping points for moto-GPS route import.
///
/// - On closed loops long enough (`> 600 m`), pulls Finish back at least 150 m from Start so
///   Garmin zūmo / BMW Navigator / TomTom Rider / Harley Boom! Box GTS do not fire
///   "Arriving at Finish" immediately upon departure.
/// - Combines Douglas-Peucker shape anchors with max-gap filling.
/// - Nudges interior points off sharp (> 50°) corners to avoid misfires at intersections.
pub fn select_route_shaping_points(coords: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = coords.len();
    if n <= 2 {
        return coords.to_vec();
    }

    let full_cum = cumulative_lengths_m(coords);
    let full_total_m = full_cum[n - 1];
    let is_closed_loop = coords[0] == coords[n - 1];

    let end_idx = if is_closed_loop && full_total_m > LOOP_FINISH_OFFSET_M * 4.0 && n > 3 {
        let mut chosen = n - 2;
        for i in (1..n - 1).rev() {
            if haversine_m(&coords[0], &coords[i]) >= LOOP_FINISH_OFFSET_M {
                chosen = i;
                break;
            }
        }
        chosen
    } else {
        n - 1
    };

    let work = &coords[..=end_idx];
    let cum = &full_cum[..=end_idx];
    let total_m = cum[end_idx];

    if work.len() <= 2 || total_m <= 1.0 {
        return vec![work[0], work[work.len() - 1]];
    }

    let interior_budget = MAX_GPX_ROUTE_POINTS - 2;
    let scaled_spacing = total_m / interior_budget as f64;
    let spacing_m = DEFAULT_ROUTE_SPACING_M
        .max(scaled_spacing)
        .max(MIN_ROUTE_SPACING_M);
    let min_sep_m = spacing_m * 0.5;

    let mut selected = vec![0_usize, end_idx];
    let dp_budget = (interior_budget * 3) / 5; // up to ~60% for key geometric turns

    let mean_lat = work.iter().map(|c| c[1]).sum::<f64>() / work.len() as f64;
    let cos_lat = mean_lat.to_radians().cos();

    // Seed loop split if start/end are close so DP doesn't collapse a loop
    if is_closed_loop && work.len() > 3 {
        let mut far_idx = 0_usize;
        let mut far_d = -1.0_f64;
        for (i, pt) in work.iter().enumerate().take(end_idx).skip(1) {
            let d = haversine_m(&work[0], pt);
            if d > far_d && cum[i] >= min_sep_m && (total_m - cum[i]) >= min_sep_m {
                far_d = d;
                far_idx = i;
            }
        }
        if far_idx > 0 {
            let nudged = nudge_off_intersection(work, cum, far_idx, end_idx);
            if cum[nudged] >= min_sep_m && (total_m - cum[nudged]) >= min_sep_m {
                selected.push(nudged);
                selected.sort_unstable();
            }
        }
    }

    // Phase A: greedy Douglas-Peucker priority selection with minimum arc separation
    while selected.len() - 2 < dp_budget {
        let mut best_dist = 0.0_f64;
        let mut best_idx = None;
        let mut best_upper = end_idx;

        for seg in selected.windows(2) {
            let lo = seg[0];
            let hi = seg[1];
            if hi <= lo + 1 {
                continue;
            }
            for i in (lo + 1)..hi {
                if cum[i] - cum[lo] < min_sep_m || cum[hi] - cum[i] < min_sep_m {
                    continue;
                }
                let d = perp_distance_m(work[i], work[lo], work[hi], cos_lat);
                if d > best_dist {
                    best_dist = d;
                    best_idx = Some(i);
                    best_upper = hi;
                }
            }
        }

        // Only keep meaningful geometric bends (> 120 m off the chord)
        let Some(raw_idx) = best_idx.filter(|_| best_dist >= 120.0) else {
            break;
        };
        let nudged = nudge_off_intersection(work, cum, raw_idx, best_upper);
        let final_idx = if nudged < best_upper && cum[best_upper] - cum[nudged] >= min_sep_m {
            nudged
        } else {
            raw_idx
        };
        if selected.contains(&final_idx) {
            break;
        }
        selected.push(final_idx);
        selected.sort_unstable();
    }

    // Phase B: fill any remaining span > spacing_m * 1.35 evenly by arc length
    let max_span_m = spacing_m * 1.35;
    let mut additions = Vec::new();
    for seg in selected.windows(2) {
        let lo = seg[0];
        let hi = seg[1];
        let span_m = cum[hi] - cum[lo];
        if span_m <= max_span_m {
            continue;
        }
        let intervals = (span_m / spacing_m).ceil() as usize;
        let mut prev_added = lo;
        for step in 1..intervals {
            let target_d = cum[lo] + span_m * (step as f64 / intervals as f64);
            let mut closest = lo + 1;
            let mut closest_err = f64::INFINITY;
            for (i, &ci) in cum.iter().enumerate().take(hi).skip(lo + 1) {
                let err = (ci - target_d).abs();
                if err < closest_err {
                    closest_err = err;
                    closest = i;
                }
            }
            if closest <= prev_added || closest >= hi {
                continue;
            }
            let nudged = nudge_off_intersection(work, cum, closest, hi);
            let chosen = if nudged > prev_added && nudged < hi {
                nudged
            } else {
                closest
            };
            if chosen > prev_added && chosen < hi {
                additions.push(chosen);
                prev_added = chosen;
            }
        }
    }

    selected.extend(additions);
    selected.sort_unstable();
    selected.dedup();

    // Enforce hard cap of MAX_GPX_ROUTE_POINTS while keeping Start and Finish
    while selected.len() > MAX_GPX_ROUTE_POINTS {
        let mut drop_pos = 1_usize;
        let mut smallest_gap = f64::INFINITY;
        for pos in 1..(selected.len() - 1) {
            let gap = cum[selected[pos + 1]] - cum[selected[pos - 1]];
            if gap < smallest_gap {
                smallest_gap = gap;
                drop_pos = pos;
            }
        }
        selected.remove(drop_pos);
    }

    selected.into_iter().map(|i| work[i]).collect()
}

fn push_metadata(out: &mut String, title: &str) {
    out.push_str("  <metadata>\n");
    out.push_str(&format!("    <name>{}</name>\n", xml_escape(title)));
    out.push_str("  </metadata>\n");
}

fn push_waypoints(out: &mut String, stops: &[StopDetail]) {
    for stop in stops {
        let lon = stop.coordinates[0];
        let lat = stop.coordinates[1];
        out.push_str(&format!("  <wpt lat=\"{lat}\" lon=\"{lon}\">\n"));
        out.push_str(&format!("    <name>{}</name>\n", xml_escape(&stop.title)));
        if let Some(note) = &stop.note
            && !note.trim().is_empty()
        {
            out.push_str(&format!("    <desc>{}</desc>\n", xml_escape(note.trim())));
        }
        out.push_str("  </wpt>\n");
    }
}

fn push_track(out: &mut String, name: &str, coords: &[[f64; 2]]) {
    let dense = densify_track_coords(coords, MAX_GPX_TRACK_SEGMENT_M);
    out.push_str("  <trk>\n");
    out.push_str(&format!("    <name>{}</name>\n", xml_escape(name)));
    out.push_str("    <trkseg>\n");
    for pt in dense {
        let lon = pt[0];
        let lat = pt[1];
        out.push_str(&format!("      <trkpt lat=\"{lat}\" lon=\"{lon}\"/>\n"));
    }
    out.push_str("    </trkseg>\n");
    out.push_str("  </trk>\n");
}

/// Generate GPX 1.1 Track XML string for a route with no stops (backward-compatible helper).
pub fn generate_gpx(title: &str, coords: &[[f64; 2]]) -> String {
    generate_gpx_track(title, coords, &[])
}

/// Generate GPX 1.1 Track XML with densified trackpoints (`<= 250 m`) and stop waypoints.
/// GeoJSON coordinates are [lon, lat], whereas GPX coordinates are lat and lon.
pub fn generate_gpx_track(title: &str, coords: &[[f64; 2]], stops: &[StopDetail]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<gpx version=\"1.1\" creator=\"Ride Atlas\" xmlns=\"http://www.topografix.com/GPX/1/1\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.topografix.com/GPX/1/1 http://www.topografix.com/GPX/1/1/gpx.xsd\">\n");
    push_metadata(&mut out, title);
    push_waypoints(&mut out, stops);
    push_track(&mut out, title, coords);
    out.push_str("</gpx>\n");
    out
}

/// Generate GPX 1.1 Route XML with Garmin Trip Extensions shaping points (`<= 95` points),
/// stop waypoints, and a densified backup `<trk>` for motorcycle GPS units that require `<rte>`.
pub fn generate_gpx_route(title: &str, coords: &[[f64; 2]], stops: &[StopDetail]) -> String {
    let route_pts = select_route_shaping_points(coords);
    let last_idx = route_pts.len().saturating_sub(1);

    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<gpx version=\"1.1\" creator=\"Ride Atlas\" xmlns=\"http://www.topografix.com/GPX/1/1\" xmlns:trp=\"http://www.garmin.com/xmlschemas/TripExtensions/v1\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.topografix.com/GPX/1/1 http://www.topografix.com/GPX/1/1/gpx.xsd http://www.garmin.com/xmlschemas/TripExtensions/v1 http://www.garmin.com/xmlschemas/TripExtensionsv1.xsd\">\n");
    push_metadata(&mut out, title);
    push_waypoints(&mut out, stops);

    out.push_str("  <rte>\n");
    out.push_str(&format!("    <name>{}</name>\n", xml_escape(title)));
    for (i, pt) in route_pts.iter().enumerate() {
        let lon = pt[0];
        let lat = pt[1];
        let (name, ext) = if i == 0 {
            ("Start".to_string(), "<trp:ViaPoint/>")
        } else if i == last_idx {
            ("Finish".to_string(), "<trp:ViaPoint/>")
        } else {
            (format!("Via {i}"), "<trp:ShapingPoint/>")
        };
        out.push_str(&format!("    <rtept lat=\"{lat}\" lon=\"{lon}\">\n"));
        out.push_str(&format!("      <name>{name}</name>\n"));
        out.push_str(&format!("      <extensions>{ext}</extensions>\n"));
        out.push_str("    </rtept>\n");
    }
    out.push_str("  </rte>\n");

    push_track(&mut out, &format!("{title} (Track)"), coords);
    out.push_str("</gpx>\n");
    out
}

/// Generate standalone route GeoJSON Feature for downloads.
pub fn generate_route_geojson(coords: &[[f64; 2]]) -> Value {
    json!({
        "type": "Feature",
        "properties": {},
        "geometry": {
            "type": "LineString",
            "coordinates": coords
        }
    })
}
