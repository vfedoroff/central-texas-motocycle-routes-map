use anyhow::{Result, bail};
use catalog_model::{
    ObjectKind, ResolvedRoadAdvisory, Severity, load_catalog, load_posts, load_road_advisories,
    validate_road_advisories,
};
use rstar::{AABB, RTree, RTreeObject};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

const METERS_PER_DEG_LAT: f64 = 110_540.0;
const METERS_PER_DEG_LON_EQUATOR: f64 = 111_320.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapCounts {
    pub routes: usize,
    pub places: usize,
    pub posts: usize,
}

#[derive(Clone, Debug)]
struct RouteSegment {
    route_id: String,
    p0: [f64; 2],
    p1: [f64; 2],
}

impl RTreeObject for RouteSegment {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners(
            [self.p0[0].min(self.p1[0]), self.p0[1].min(self.p1[1])],
            [self.p0[0].max(self.p1[0]), self.p0[1].max(self.p1[1])],
        )
    }
}

#[derive(Clone, Debug)]
pub struct RouteMatcher {
    tree: RTree<RouteSegment>,
    route_count: usize,
}

impl RouteMatcher {
    /// Builds an R-tree spatial index from `(route_id, polyline)` pairs.
    pub fn from_routes(routes: Vec<(String, Vec<[f64; 2]>)>) -> Self {
        let route_count = routes.len();
        let mut segments = Vec::new();
        for (route_id, coords) in routes {
            for pair in coords.windows(2) {
                segments.push(RouteSegment {
                    route_id: route_id.clone(),
                    p0: pair[0],
                    p1: pair[1],
                });
            }
        }
        Self {
            tree: RTree::bulk_load(segments),
            route_count,
        }
    }

    pub fn route_count(&self) -> usize {
        self.route_count
    }

    /// Finds sorted, deduplicated route IDs whose geometry lies within `threshold_m`
    /// meters of the GeoJSON geometry (`Point`, `LineString`, or `MultiLineString`).
    pub fn match_geometry(&self, geom: &Value, threshold_m: f64) -> Vec<String> {
        let geom_type = geom.get("type").and_then(Value::as_str).unwrap_or("");
        let coords = match geom.get("coordinates") {
            Some(c) => c,
            None => return Vec::new(),
        };

        let pad_deg = (threshold_m / METERS_PER_DEG_LAT) * 1.5;
        let mut matched = BTreeSet::new();

        match geom_type {
            "Point" => {
                if let Some(pt) = parse_point(coords) {
                    let env = AABB::from_corners(
                        [pt[0] - pad_deg, pt[1] - pad_deg],
                        [pt[0] + pad_deg, pt[1] + pad_deg],
                    );
                    for seg in self.tree.locate_in_envelope_intersecting(env) {
                        if matched.contains(&seg.route_id) {
                            continue;
                        }
                        if point_to_segment_distance_m(pt, seg.p0, seg.p1) <= threshold_m {
                            matched.insert(seg.route_id.clone());
                        }
                    }
                }
            }
            "LineString" => {
                if let Some(line) = parse_line(coords) {
                    self.match_polyline(&line, pad_deg, threshold_m, &mut matched);
                }
            }
            "MultiLineString" => {
                if let Some(lines) = coords.as_array() {
                    for raw_line in lines {
                        if let Some(line) = parse_line(raw_line) {
                            self.match_polyline(&line, pad_deg, threshold_m, &mut matched);
                        }
                    }
                }
            }
            _ => {}
        }

        matched.into_iter().collect()
    }

    fn match_polyline(
        &self,
        line: &[[f64; 2]],
        pad_deg: f64,
        threshold_m: f64,
        matched: &mut BTreeSet<String>,
    ) {
        if line.len() == 1 {
            let pt = line[0];
            let env = AABB::from_corners(
                [pt[0] - pad_deg, pt[1] - pad_deg],
                [pt[0] + pad_deg, pt[1] + pad_deg],
            );
            for seg in self.tree.locate_in_envelope_intersecting(env) {
                if !matched.contains(&seg.route_id)
                    && point_to_segment_distance_m(pt, seg.p0, seg.p1) <= threshold_m
                {
                    matched.insert(seg.route_id.clone());
                }
            }
            return;
        }

        for pair in line.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let env = AABB::from_corners(
                [a[0].min(b[0]) - pad_deg, a[1].min(b[1]) - pad_deg],
                [a[0].max(b[0]) + pad_deg, a[1].max(b[1]) + pad_deg],
            );
            for seg in self.tree.locate_in_envelope_intersecting(env) {
                if matched.contains(&seg.route_id) {
                    continue;
                }
                if segment_to_segment_distance_m(a, b, seg.p0, seg.p1) <= threshold_m {
                    matched.insert(seg.route_id.clone());
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CatalogIds {
    pub routes: HashMap<String, String>,
    pub places: HashMap<String, String>,
    pub posts: HashMap<String, String>,
}

impl CatalogIds {
    pub fn contains(&self, kind: &str, id: &str) -> bool {
        self.title_for(kind, id).is_some()
    }

    pub fn title_for(&self, kind: &str, id: &str) -> Option<&str> {
        match kind {
            "route" => self.routes.get(id).map(String::as_str),
            "place" => self.places.get(id).map(String::as_str),
            "post" => self.posts.get(id).map(String::as_str),
            _ => None,
        }
    }
}

pub struct CatalogSnapshot {
    pub matcher: RouteMatcher,
    pub counts: BootstrapCounts,
    pub catalog_version: String,
    pub manual_advisories: Vec<ResolvedRoadAdvisory>,
    pub catalog_ids: CatalogIds,
}

impl CatalogSnapshot {
    /// Loads catalog routes/places and published blog posts from `root`,
    /// builds the spatial route matcher, and computes a deterministic version hash.
    pub fn load(root: &Path) -> Result<Self> {
        let catalog = match load_catalog(root) {
            Ok(c) => c,
            Err(diags) => {
                let first = diags
                    .first()
                    .map(|d| format!("{}: {}", d.file, d.message))
                    .unwrap_or_else(|| "unknown catalog error".to_string());
                bail!("failed to load catalog ({} issues): {}", diags.len(), first);
            }
        };

        let posts = match load_posts(root) {
            Ok(p) => p,
            Err(diags) => {
                let first = diags
                    .first()
                    .map(|d| format!("{}: {}", d.file, d.message))
                    .unwrap_or_else(|| "unknown post error".to_string());
                bail!("failed to load posts ({} issues): {}", diags.len(), first);
            }
        };

        let mut routes_geom = Vec::new();
        let mut places_count = 0usize;
        let mut fingerprint_items = Vec::new();
        let mut catalog_ids = CatalogIds::default();

        for obj in &catalog.objects {
            let stamp = obj.updated_on.as_deref().unwrap_or("");
            match obj.key.kind {
                ObjectKind::Route => {
                    fingerprint_items.push(format!("route:{}:{}", obj.key.id, stamp));
                    catalog_ids
                        .routes
                        .insert(obj.key.id.clone(), obj.title.clone());
                    if let Some(coords) = &obj.geometry {
                        routes_geom.push((obj.key.id.clone(), coords.clone()));
                    }
                }
                ObjectKind::Place => {
                    places_count += 1;
                    fingerprint_items.push(format!("place:{}:{}", obj.key.id, stamp));
                    catalog_ids
                        .places
                        .insert(obj.key.id.clone(), obj.title.clone());
                }
                ObjectKind::Road => {
                    fingerprint_items.push(format!("road:{}:{}", obj.key.id, stamp));
                }
            }
        }

        let mut published_posts = 0usize;
        for post in &posts {
            if post.draft {
                continue;
            }
            published_posts += 1;
            catalog_ids
                .posts
                .insert(post.id.clone(), post.title.clone());
            let stamp = post.updated_on.as_deref().unwrap_or(&post.published_on);
            fingerprint_items.push(format!("post:{}:{}", post.id, stamp));
        }

        fingerprint_items.sort();
        let mut hasher = Sha256::new();
        for item in &fingerprint_items {
            hasher.update(item.as_bytes());
            hasher.update(b"\n");
        }
        let digest = hasher.finalize();
        let catalog_version = encode_hex_prefix(&digest, 8);

        let matcher = RouteMatcher::from_routes(routes_geom);
        let counts = BootstrapCounts {
            routes: matcher.route_count(),
            places: places_count,
            posts: published_posts,
        };

        let route_metrics = match catalog_model::load_route_metrics(root) {
            Ok(m) => m,
            Err(e) => bail!("failed to load route metrics: {e}"),
        };
        for entry in route_metrics.routes.values() {
            if let Some(fuel) = &entry.fuel {
                for stop in &fuel.stops {
                    let id = catalog_model::fuel_stop_slug_id(stop);
                    catalog_ids
                        .places
                        .entry(id)
                        .or_insert_with(|| stop.name.clone());
                }
            }
        }

        let advisories_file = match load_road_advisories(root) {
            Ok(f) => f,
            Err(diags) => {
                let first = diags
                    .first()
                    .map(|d| format!("{}: {}", d.file, d.message))
                    .unwrap_or_else(|| "unknown road advisories error".to_string());
                bail!(
                    "failed to load road advisories ({} issues): {}",
                    diags.len(),
                    first
                );
            }
        };
        let (manual_advisories, advisory_diags) =
            validate_road_advisories(&advisories_file, &catalog);
        if let Some(first_err) = advisory_diags
            .iter()
            .find(|d| d.severity == Severity::Error)
        {
            bail!(
                "invalid road advisories in {}: {}",
                first_err.file,
                first_err.message
            );
        }

        Ok(Self {
            matcher,
            counts,
            catalog_version,
            manual_advisories,
            catalog_ids,
        })
    }
}

pub(crate) fn encode_hex_prefix(bytes: &[u8], num_bytes: usize) -> String {
    let mut out = String::with_capacity(num_bytes * 2);
    for b in bytes.iter().take(num_bytes) {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn parse_point(val: &Value) -> Option<[f64; 2]> {
    let arr = val.as_array()?;
    let lon = arr.first()?.as_f64()?;
    let lat = arr.get(1)?.as_f64()?;
    if lon.is_finite() && lat.is_finite() {
        Some([lon, lat])
    } else {
        None
    }
}

fn parse_line(val: &Value) -> Option<Vec<[f64; 2]>> {
    let arr = val.as_array()?;
    let pts: Vec<[f64; 2]> = arr.iter().filter_map(parse_point).collect();
    if pts.is_empty() { None } else { Some(pts) }
}

fn project(pt: [f64; 2], origin_lon: f64, origin_lat: f64, scale_x: f64) -> (f64, f64) {
    (
        (pt[0] - origin_lon) * scale_x,
        (pt[1] - origin_lat) * METERS_PER_DEG_LAT,
    )
}

fn point_to_segment_2d(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-12 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.0 + t * dx;
    let proj_y = a.1 + t * dy;
    (p.0 - proj_x).hypot(p.1 - proj_y)
}

fn orient(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn on_segment_bbox(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> bool {
    p.0 >= a.0.min(b.0) - 1e-9
        && p.0 <= a.0.max(b.0) + 1e-9
        && p.1 >= a.1.min(b.1) - 1e-9
        && p.1 <= a.1.max(b.1) + 1e-9
}

fn segments_intersect(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);

    if ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0))
        && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
    {
        return true;
    }

    (o1.abs() <= 1e-9 && on_segment_bbox(c, a, b))
        || (o2.abs() <= 1e-9 && on_segment_bbox(d, a, b))
        || (o3.abs() <= 1e-9 && on_segment_bbox(a, c, d))
        || (o4.abs() <= 1e-9 && on_segment_bbox(b, c, d))
}

fn point_to_segment_distance_m(pt: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let lat_mid = (pt[1] + a[1] + b[1]) / 3.0;
    let scale_x = METERS_PER_DEG_LON_EQUATOR * lat_mid.to_radians().cos();
    let p = (0.0, 0.0);
    let pa = project(a, pt[0], pt[1], scale_x);
    let pb = project(b, pt[0], pt[1], scale_x);
    point_to_segment_2d(p, pa, pb)
}

fn segment_to_segment_distance_m(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let lat_mid = 0.25 * (a[1] + b[1] + c[1] + d[1]);
    let scale_x = METERS_PER_DEG_LON_EQUATOR * lat_mid.to_radians().cos();
    let pa = (0.0, 0.0);
    let pb = project(b, a[0], a[1], scale_x);
    let pc = project(c, a[0], a[1], scale_x);
    let pd = project(d, a[0], a[1], scale_x);

    if segments_intersect(pa, pb, pc, pd) {
        return 0.0;
    }

    point_to_segment_2d(pa, pc, pd)
        .min(point_to_segment_2d(pb, pc, pd))
        .min(point_to_segment_2d(pc, pa, pb))
        .min(point_to_segment_2d(pd, pa, pb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_nearby_and_intersecting_segments_only() {
        let matcher = RouteMatcher::from_routes(vec![
            (
                "rm-336".to_string(),
                vec![[-99.7500, 29.7000], [-99.7500, 29.8000]],
            ),
            (
                "far-route".to_string(),
                vec![[-98.0000, 30.0000], [-98.0000, 30.1000]],
            ),
        ]);

        // Crossing segment -> 0m distance
        let crossing = json!({
            "type": "LineString",
            "coordinates": [[-99.7600, 29.7500], [-99.7400, 29.7500]]
        });
        assert_eq!(matcher.match_geometry(&crossing, 150.0), vec!["rm-336"]);

        // Parallel 60m east (~0.00062 deg lon at 29.75N) -> matched within 150m
        let close = json!({
            "type": "LineString",
            "coordinates": [[-99.7494, 29.7200], [-99.7494, 29.7400]]
        });
        assert_eq!(matcher.match_geometry(&close, 150.0), vec!["rm-336"]);

        // Parallel 500m east (~0.0052 deg lon at 29.75N) -> ignored at 150m
        let away = json!({
            "type": "LineString",
            "coordinates": [[-99.7448, 29.7200], [-99.7448, 29.7400]]
        });
        assert!(matcher.match_geometry(&away, 150.0).is_empty());
    }

    #[test]
    fn loads_real_repository_catalog_and_matches_route() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let snapshot = CatalogSnapshot::load(&root).expect("repository catalog should load");
        assert!(snapshot.counts.routes >= 30);
        assert!(snapshot.counts.places >= 150);
        assert!(!snapshot.catalog_version.is_empty());

        // Point directly on Willow City Loop corridor
        let geom = json!({
            "type": "Point",
            "coordinates": [-98.848575, 30.437375]
        });
        let matched = snapshot.matcher.match_geometry(&geom, 150.0);
        assert!(
            matched
                .iter()
                .any(|id| id == "willow-city-loop-enchanted-rock-run"),
            "expected willow city route in matches, got {:?}",
            matched
        );
        assert!(
            snapshot
                .catalog_ids
                .contains("place", "fuel-curated-foodie-s-corner")
        );
        assert!(
            snapshot
                .catalog_ids
                .contains("place", "fuel-osm-way-131447019")
        );
    }
}
