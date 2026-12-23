use catalog_model::{Coordinate, CurvinessLevel, RouteCurviness};

const RESAMPLE_STEP_M: f64 = 25.0;
const TURN_STEP_THRESH_DEG: f64 = 2.0;
const MIN_TURN_ANGLE_DEG: f64 = 25.0;
const METERS_PER_MILE: f64 = 1609.344;

#[derive(Clone, Copy, Debug)]
struct MetricPoint {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TurnKind {
    Sweeper,
    Medium,
    Tight,
}

#[derive(Clone, Copy, Debug)]
struct DetectedTurn {
    start_m: f64,
    end_m: f64,
    mid_m: f64,
    angle_deg: f64,
    arc_len_m: f64,
    kind: TurnKind,
    is_hairpin: bool,
}

fn project(coord: Coordinate, cos_lat: f64) -> MetricPoint {
    MetricPoint {
        x: coord[0] * cos_lat * 111_320.0,
        y: coord[1] * 110_540.0,
    }
}

fn resample(pts: &[MetricPoint], step_m: f64) -> Vec<MetricPoint> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    let mut accum = 0.0;
    let mut prev = pts[0];

    for &p in &pts[1..] {
        let mut dx = p.x - prev.x;
        let mut dy = p.y - prev.y;
        let mut seg_len = dx.hypot(dy);
        if seg_len < 1e-6 {
            continue;
        }
        while accum + seg_len >= step_m {
            let rem = step_m - accum;
            let t = rem / seg_len;
            let next = MetricPoint {
                x: prev.x + dx * t,
                y: prev.y + dy * t,
            };
            out.push(next);
            prev = next;
            dx = p.x - prev.x;
            dy = p.y - prev.y;
            seg_len = dx.hypot(dy);
            accum = 0.0;
        }
        accum += seg_len;
        prev = p;
    }

    if accum > 1.0
        && let Some(&last) = pts.last()
    {
        out.push(last);
    }
    out
}

fn angle_diff_deg(a1: f64, a2: f64) -> f64 {
    let mut d = (a2 - a1) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Compute turn and curviness telemetry from a route's 2D `[lon, lat]` coordinates.
///
/// Resamples the polyline at a fixed metric step so results are invariant to
/// GeoJSON vertex density, classifies turns by minimum local radius, and filters
/// isolated 90-degree urban/grid intersections.
pub fn compute_route_curviness(coords: &[Coordinate]) -> Option<RouteCurviness> {
    if coords.len() < 4 {
        return None;
    }

    let mean_lat = coords.iter().map(|c| c[1]).sum::<f64>() / coords.len() as f64;
    let cos_lat = mean_lat.to_radians().cos();
    let pts: Vec<MetricPoint> = coords.iter().map(|&c| project(c, cos_lat)).collect();

    let total_m: f64 = pts
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum();
    let total_mi = total_m / METERS_PER_MILE;
    if total_mi <= 0.1 {
        return None;
    }

    let rpts = resample(&pts, RESAMPLE_STEP_M);
    if rpts.len() < 4 {
        return None;
    }

    let headings: Vec<f64> = rpts
        .windows(2)
        .map(|w| (w[1].y - w[0].y).atan2(w[1].x - w[0].x).to_degrees())
        .collect();

    let dtheta: Vec<f64> = headings
        .windows(2)
        .map(|w| angle_diff_deg(w[0], w[1]))
        .collect();

    let mut raw_turns = Vec::new();
    let mut i = 0;
    let n = dtheta.len();

    while i < n {
        if dtheta[i].abs() >= TURN_STEP_THRESH_DEG {
            let sign = if dtheta[i] > 0.0 { 1.0 } else { -1.0 };
            let start = i;
            let mut j = i + 1;
            while j < n {
                let continues_turn =
                    dtheta[j] * sign > 0.0 && dtheta[j].abs() >= TURN_STEP_THRESH_DEG * 0.5;
                let bridges_single_step = j + 1 < n
                    && dtheta[j] * sign >= 0.0
                    && dtheta[j + 1] * sign > 0.0
                    && dtheta[j + 1].abs() >= TURN_STEP_THRESH_DEG;
                if continues_turn || bridges_single_step {
                    j += 1;
                } else {
                    break;
                }
            }
            let end = j;
            let total_angle: f64 = dtheta[start..end].iter().map(|a| a.abs()).sum();
            let arc_len_m = (end - start) as f64 * RESAMPLE_STEP_M;

            if total_angle >= MIN_TURN_ANGLE_DEG {
                let min_r = if end - start >= 2 {
                    let max_50m_deg = (start..end - 1)
                        .map(|k| (dtheta[k] + dtheta[k + 1]).abs())
                        .fold(0.0_f64, f64::max);
                    if max_50m_deg > 0.1 {
                        (2.0 * RESAMPLE_STEP_M) / max_50m_deg.to_radians()
                    } else {
                        9999.0
                    }
                } else {
                    let max_25m_deg = dtheta[start].abs();
                    if max_25m_deg > 0.1 {
                        RESAMPLE_STEP_M / max_25m_deg.to_radians()
                    } else {
                        9999.0
                    }
                };

                let kind = if min_r <= 100.0 || (total_angle >= 95.0 && min_r <= 150.0) {
                    TurnKind::Tight
                } else if min_r <= 250.0 {
                    TurnKind::Medium
                } else {
                    TurnKind::Sweeper
                };

                let is_hairpin = total_angle >= 110.0 && min_r <= 100.0;
                raw_turns.push(DetectedTurn {
                    start_m: start as f64 * RESAMPLE_STEP_M,
                    end_m: end as f64 * RESAMPLE_STEP_M,
                    mid_m: ((start + end) as f64 * 0.5) * RESAMPLE_STEP_M,
                    angle_deg: total_angle,
                    arc_len_m,
                    kind,
                    is_hairpin,
                });
            }
            i = end;
        } else {
            i += 1;
        }
    }

    // Filter isolated ~90-degree urban/grid intersections (short arc between long straights).
    let mut turns = Vec::with_capacity(raw_turns.len());
    for (idx, t) in raw_turns.iter().enumerate() {
        let prev_end = if idx > 0 {
            raw_turns[idx - 1].end_m
        } else {
            0.0
        };
        let next_start = if idx + 1 < raw_turns.len() {
            raw_turns[idx + 1].start_m
        } else {
            total_m
        };
        let gap_before = t.start_m - prev_end;
        let gap_after = next_start - t.end_m;
        let is_isolated_grid_corner = t.arc_len_m <= 50.0
            && (65.0..=115.0).contains(&t.angle_deg)
            && gap_before >= 150.0
            && gap_after >= 150.0;
        if !is_isolated_grid_corner {
            turns.push(*t);
        }
    }

    let mut longest_straight_m = 0.0_f64;
    let mut prev_end = 0.0_f64;
    for t in &turns {
        longest_straight_m = longest_straight_m.max(t.start_m - prev_end);
        prev_end = t.end_m;
    }
    longest_straight_m = longest_straight_m.max(total_m - prev_end);

    let window_m = (5.0 * METERS_PER_MILE).min(total_m);
    let mut peak_5mi_tpm = 0.0_f64;
    if !turns.is_empty() && window_m > 0.0 {
        let mut left = 0;
        for right in 0..turns.len() {
            while turns[right].mid_m - turns[left].mid_m > window_m {
                left += 1;
            }
            let count = (right - left + 1) as f64;
            let tpm = count / (window_m / METERS_PER_MILE);
            peak_5mi_tpm = peak_5mi_tpm.max(tpm);
        }
    }

    let mut sweepers = 0_u32;
    let mut medium_turns = 0_u32;
    let mut tight_turns = 0_u32;
    let mut hairpins = 0_u32;
    let mut twisty_m = 0.0_f64;
    let mut weighted = 0.0_f64;

    for t in &turns {
        twisty_m += t.arc_len_m;
        if t.is_hairpin {
            hairpins += 1;
        }
        match t.kind {
            TurnKind::Sweeper => {
                sweepers += 1;
                weighted += 0.5;
            }
            TurnKind::Medium => {
                medium_turns += 1;
                weighted += 1.5;
            }
            TurnKind::Tight => {
                tight_turns += 1;
                weighted += 3.0;
            }
        }
    }

    let total_turns = turns.len() as u32;
    let turns_per_mile = total_turns as f64 / total_mi;
    let twisty_pct = (twisty_m / total_m * 100.0).min(100.0);
    let score = weighted / total_mi;
    let level = if score >= 3.2 {
        CurvinessLevel::Technical
    } else if score >= 1.6 {
        CurvinessLevel::Twisty
    } else if score >= 0.8 {
        CurvinessLevel::Flowing
    } else {
        CurvinessLevel::Cruising
    };

    Some(RouteCurviness {
        total_turns,
        turns_per_mile: round1(turns_per_mile),
        sweepers,
        medium_turns,
        tight_turns,
        hairpins,
        twisty_pct: round1(twisty_pct),
        longest_straight_mi: round1(longest_straight_m / METERS_PER_MILE),
        peak_5mi_turns_per_mile: round1(peak_5mi_tpm),
        score: round2(score),
        level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_line_has_zero_turns_and_cruising_level() {
        // ~2 miles due east along lat 30.0
        let coords: Vec<Coordinate> = (0..=40)
            .map(|i| [-98.0 + (i as f64) * 0.0008, 30.0])
            .collect();
        let c = compute_route_curviness(&coords).expect("valid route");
        assert_eq!(c.total_turns, 0);
        assert_eq!(c.turns_per_mile, 0.0);
        assert_eq!(c.hairpins, 0);
        assert_eq!(c.level, CurvinessLevel::Cruising);
        assert!(c.longest_straight_mi > 1.5);
    }

    #[test]
    fn serpentine_sine_wave_detects_turns_and_high_curviness() {
        // ~2 miles of rapid S-curves (amplitude ~120m, period ~400m)
        let mut coords = Vec::new();
        let steps = 200;
        let lat0 = 30.0_f64;
        let lon0 = -98.0_f64;
        let cos_lat = lat0.to_radians().cos();
        for i in 0..=steps {
            let x_m = i as f64 * 16.0; // 3200m ~ 2 mi
            let y_m = 120.0 * (x_m * std::f64::consts::TAU / 400.0).sin();
            coords.push([lon0 + x_m / (111_320.0 * cos_lat), lat0 + y_m / 110_540.0]);
        }
        let c = compute_route_curviness(&coords).expect("valid serpentine");
        assert!(
            c.total_turns >= 12,
            "expected >=12 turns, got {}",
            c.total_turns
        );
        assert!(c.turns_per_mile >= 4.0);
        assert_eq!(c.level, CurvinessLevel::Technical);
        assert!(c.twisty_pct > 40.0);
    }

    #[test]
    fn isolated_90_degree_grid_corner_is_filtered() {
        let mut coords = Vec::new();
        // 1 km east, sharp 90-deg turn, 1 km north
        for i in 0..=40 {
            coords.push([-98.0 + (i as f64) * 0.00025, 30.0]);
        }
        let corner_lon = coords.last().unwrap()[0];
        for i in 1..=40 {
            coords.push([corner_lon, 30.0 + (i as f64) * 0.00022]);
        }
        let c = compute_route_curviness(&coords).expect("valid L-route");
        assert_eq!(
            c.total_turns, 0,
            "isolated 90° grid corner should be filtered"
        );
    }
}
