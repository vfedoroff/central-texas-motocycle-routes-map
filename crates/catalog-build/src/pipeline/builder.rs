use anyhow::{Context, Result, bail};
use catalog_model::{
    BlogPost, BlogPostDetail, BlogPostSummary, Catalog, CatalogPayload, ManualConditionsPayload,
    ObjectDetail, ObjectKind, RelatedObject, Severity, load_catalog, load_posts,
    load_road_advisories, validate_catalog_with_options, validate_posts, validate_road_advisories,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    build_index_with_metrics,
    geometry::{DEFAULT_OVERVIEW_TOLERANCE_M, simplify_overview},
    index::compute_bounds,
    places_along_route::route_places,
    staging::{StagingDirectory, validate_build_paths},
};

pub struct BuildConfig {
    pub root: PathBuf,
    pub out: PathBuf,

    pub environment: String, // "development" or "production"

    pub ui_dir: Option<PathBuf>,
}

const DEFAULT_PRODUCTION_URL: &str = "https://ride.v79tx.com";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteConfig {
    pub schema_version: u32,
    pub title: String,
    pub region_label: String,
    #[serde(default)]
    pub region_short: Option<String>,
    #[serde(default)]
    pub region_description: Option<String>,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub default_map_bounds: Option<[[f64; 2]; 2]>,
    #[serde(default)]
    pub static_overrides_dir: Option<String>,
    pub production_url: String,
    pub language: String,
    pub nearby_radius_m: u32,
    pub nearby_limit: usize,
    pub results_page_size: usize,
    pub analytics: AnalyticsConfig,
    pub pwa: PwaConfig,
    #[serde(default)]
    pub featured_routes: Vec<String>,
    #[serde(default)]
    pub default_author: Option<String>,
    #[serde(default)]
    pub api_base_url: Option<String>,
}

impl SiteConfig {
    pub fn branding(&self) -> crate::pages::SiteBranding {
        let defaults = crate::pages::SiteBranding::default();
        crate::pages::SiteBranding {
            site_title: self.title.clone(),
            region_short: self
                .region_short
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.region_short),
            region_description: self
                .region_description
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.region_description),
            repository_url: self
                .repository_url
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.repository_url),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyticsConfig {
    pub enabled: bool,
    pub measurement_id: Option<String>,
    pub production_host: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PwaConfig {
    pub enabled: bool,
}

pub fn load_site_config(root: &Path) -> Result<SiteConfig> {
    let path = root.join("config/site.json");
    let config: SiteConfig = if path.exists() {
        serde_json::from_slice(&fs::read(&path)?)?
    } else {
        serde_json::from_value(json!({
            "schema_version": 1,
            "title": "Ride Atlas",
            "region_label": "Central Texas Routes",
            "production_url": DEFAULT_PRODUCTION_URL,
            "language": "en",
            "nearby_radius_m": 2000,
            "nearby_limit": 20,
            "results_page_size": 30,
            "analytics": { "enabled": false, "measurement_id": null, "production_host": "ride.v79tx.com" },
            "pwa": { "enabled": true }
        }))?
    };
    if let Some(ref repo_url) = config.repository_url {
        let parsed = url::Url::parse(repo_url)
            .with_context(|| format!("Invalid config/site.json repository_url: {repo_url}"))?;
        if parsed.scheme() != "https" || parsed.host_str().is_none() {
            bail!("config/site.json repository_url must be an HTTPS URL");
        }
    }
    if let Some([[min_lon, min_lat], [max_lon, max_lat]]) = config.default_map_bounds
        && (!min_lon.is_finite()
            || !min_lat.is_finite()
            || !max_lon.is_finite()
            || !max_lat.is_finite()
            || !(-180.0..=180.0).contains(&min_lon)
            || !(-180.0..=180.0).contains(&max_lon)
            || !(-85.0..=85.0).contains(&min_lat)
            || !(-85.0..=85.0).contains(&max_lat)
            || min_lon >= max_lon
            || min_lat >= max_lat)
    {
        bail!(
            "config/site.json default_map_bounds must be valid [[min_lon, min_lat], [max_lon, max_lat]]"
        );
    }
    if config.schema_version != 1
        || config.title.trim().is_empty()
        || config.region_label.trim().is_empty()
        || config.language.trim().is_empty()
        || config.nearby_radius_m == 0
        || config.nearby_limit == 0
        || config.results_page_size == 0
    {
        bail!("Invalid config/site.json values");
    }
    let url = url::Url::parse(&config.production_url)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("config/site.json production_url must be an HTTPS origin");
    }
    if config.analytics.production_host != url.host_str().unwrap_or_default() {
        bail!("config/site.json analytics.production_host must match production_url host");
    }
    Ok(config)
}

fn copy_static_overrides(root: &Path, staging_root: &Path, rel_dir: &str) -> Result<()> {
    let rel_path = Path::new(rel_dir);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        bail!("config/site.json static_overrides_dir must be a safe relative path");
    }
    let src_dir = root.join(rel_path);
    if !src_dir.exists() {
        return Ok(());
    }
    let dest_dir = staging_root.join("static");
    fs::create_dir_all(&dest_dir)?;
    copy_dir_no_symlinks(&src_dir, &dest_dir)
}

fn copy_dir_no_symlinks(src: &Path, dst: &Path) -> Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            bail!(
                "Refusing to copy symlink in static overrides: {}",
                entry.path().display()
            );
        }
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            fs::create_dir_all(&target)?;
            copy_dir_no_symlinks(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn resolve_related(
    related_keys: &[catalog_model::ObjectKey],
    catalog: &Catalog,
) -> Vec<RelatedObject> {
    let mut resolved = Vec::new();
    for rk in related_keys {
        if let Some(target) = catalog.objects.iter().find(|o| o.key == *rk) {
            let kind_str = match target.key.kind {
                ObjectKind::Route => "routes",
                ObjectKind::Road => "roads",
                ObjectKind::Place => "places",
            };
            resolved.push(RelatedObject {
                key: target.key.clone(),
                title: target.title.clone(),
                page_url: format!("/{}/{}/", kind_str, target.key.id),
            });
        }
    }
    resolved
}

fn process_photos(
    photos: &[catalog_model::Photo],
    canonical_root: &Path,
    staging_root: &Path,
) -> Result<Vec<catalog_model::OutputPhoto>> {
    let mut output_photos = Vec::new();
    if photos.is_empty() {
        return Ok(output_photos);
    }
    fs::create_dir_all(staging_root.join("media"))?;
    for photo in photos {
        let photo_path = canonical_root.join(&photo.path);
        if !photo_path.exists() {
            bail!("Photo file not found: '{}'", photo_path.display());
        }
        let bytes = fs::read(&photo_path)?;
        let processed = crate::media::process_image(photo, &bytes)?;
        for v in &processed.variants {
            fs::write(staging_root.join(format!("media/{}", v.filename)), &v.bytes)?;
        }
        output_photos.push(processed.output_photo);
    }
    Ok(output_photos)
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            bail!(
                "UI assets must not contain symlinks: {}",
                entry.path().display()
            );
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&src_path, &dst_path)?;
        } else if ty.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

pub fn build_site(build_config: &BuildConfig) -> Result<()> {
    let (canonical_root, target_out) = validate_build_paths(&build_config.root, &build_config.out)?;
    let site_config = load_site_config(&canonical_root)?;
    let production_url = site_config.production_url.trim_end_matches('/');

    if build_config.environment != "development" && build_config.environment != "production" {
        bail!("Build environment must be development or production");
    }
    let is_production = build_config.environment == "production";

    // 1. Load catalog
    let catalog = match load_catalog(&canonical_root) {
        Ok(c) => c,
        Err(diags) => {
            for d in &diags {
                eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
            }
            bail!("Failed to load catalog with {} error(s)", diags.len());
        }
    };

    // 2. Schema and topology validation
    let schema_diags = validate_catalog_with_options(&catalog, false);
    let has_errors = schema_diags.iter().any(|d| d.severity == Severity::Error);
    if has_errors {
        for d in &schema_diags {
            if d.severity == Severity::Error {
                eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
            }
        }
        bail!("Catalog validation failed with schema/topology error(s)");
    }

    // 3. Load and validate blog posts (content/posts/*.md)
    let all_posts = match load_posts(&canonical_root) {
        Ok(p) => p,
        Err(diags) => {
            for d in &diags {
                eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
            }
            bail!("Failed to load blog posts with {} error(s)", diags.len());
        }
    };
    let post_diags = validate_posts(&all_posts, &catalog, &canonical_root);
    if post_diags.iter().any(|d| d.severity == Severity::Error) {
        for d in &post_diags {
            if d.severity == Severity::Error {
                eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
            }
        }
        bail!("Blog post validation failed with error(s)");
    }
    let visible_posts: Vec<BlogPost> = all_posts
        .into_iter()
        .filter(|p| !is_production || !p.draft)
        .collect();

    // 3b. Load and validate curated non-TxDOT road advisories (content/road-advisories.json)
    let advisories_file = match load_road_advisories(&canonical_root) {
        Ok(f) => f,
        Err(diags) => {
            for d in &diags {
                eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
            }
            bail!(
                "Failed to load road advisories with {} error(s)",
                diags.len()
            );
        }
    };
    let (resolved_advisories, advisory_diags) =
        validate_road_advisories(&advisories_file, &catalog);
    for d in &advisory_diags {
        eprintln!("[{:?}] {}: {} ({})", d.severity, d.code, d.message, d.file);
    }
    if advisory_diags.iter().any(|d| d.severity == Severity::Error) {
        bail!("Road advisories validation failed with error(s)");
    }

    // 3c. Load optional precomputed route metrics (content/route-metrics.json)
    let route_metrics = catalog_model::load_route_metrics(&canonical_root)
        .map_err(|e| anyhow::anyhow!("Failed to load route metrics: {}", e))?;

    // 4. Staging transaction
    let staging = StagingDirectory::new(&target_out)?;
    let staging_root = &staging.staging_path;

    // Create delivery directories
    fs::create_dir_all(staging_root.join("data/routes"))?;
    fs::create_dir_all(staging_root.join("data/roads"))?;
    fs::create_dir_all(staging_root.join("data/places"))?;
    fs::create_dir_all(staging_root.join("data/overview/routes"))?;
    fs::create_dir_all(staging_root.join("data/overview/roads"))?;
    fs::create_dir_all(staging_root.join("data/geometry/routes"))?;
    fs::create_dir_all(staging_root.join("data/geometry/roads"))?;
    fs::create_dir_all(staging_root.join("downloads/routes"))?;

    // 5. Build and write /catalog-index.json
    let index = build_index_with_metrics(&catalog, &route_metrics);
    fs::write(
        staging_root.join("catalog-index.json"),
        serde_json::to_string(&index)?,
    )?;

    // 5b. Write validated curated non-TxDOT road advisories
    let manual_conditions = ManualConditionsPayload {
        schema_version: 1,
        advisories: resolved_advisories,
    };
    let manual_conditions_json = serde_json::to_string(&manual_conditions)?;
    let advisories_version = {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(manual_conditions_json.as_bytes());
        digest[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    fs::write(
        staging_root.join("data/manual-conditions.json"),
        &manual_conditions_json,
    )?;

    // 6. Precompute route <-> place links deterministically, then generate details and geometries
    let mut places_by_route: std::collections::BTreeMap<
        String,
        crate::places_along_route::RoutePlaces,
    > = std::collections::BTreeMap::new();
    let mut routes_by_place_raw: std::collections::BTreeMap<
        String,
        Vec<(bool, f64, crate::pages::PlaceRouteLink)>,
    > = std::collections::BTreeMap::new();

    for obj in &catalog.objects {
        if let CatalogPayload::Route {
            category,
            color,
            distance_mi,
            route_type,
            ..
        } = &obj.payload
        {
            let places = route_places(obj, &catalog);
            let route_type_label = match route_type {
                catalog_model::RouteType::Loop => "Loop".to_string(),
                catalog_model::RouteType::Corridor => "Corridor".to_string(),
            };
            let distance_label = format!("{:.1} mi", distance_mi);
            let page_url = format!("/routes/{}/", obj.key.id);

            for stop in &places.stops {
                routes_by_place_raw
                    .entry(stop.key.id.clone())
                    .or_default()
                    .push((
                        true,
                        0.0,
                        crate::pages::PlaceRouteLink {
                            title: obj.title.clone(),
                            page_url: page_url.clone(),
                            category: category.clone(),
                            color: color.clone(),
                            distance_label: distance_label.clone(),
                            route_type_label: route_type_label.clone(),
                            relation_label: "Authored stop".to_string(),
                        },
                    ));
            }
            for near in &places.nearby_places {
                routes_by_place_raw
                    .entry(near.key.id.clone())
                    .or_default()
                    .push((
                        false,
                        near.distance_m,
                        crate::pages::PlaceRouteLink {
                            title: obj.title.clone(),
                            page_url: page_url.clone(),
                            category: category.clone(),
                            color: color.clone(),
                            distance_label: distance_label.clone(),
                            route_type_label: route_type_label.clone(),
                            relation_label: "Nearby route".to_string(),
                        },
                    ));
            }
            places_by_route.insert(obj.key.id.clone(), places);
        }
    }

    let mut routes_by_place: std::collections::BTreeMap<String, Vec<crate::pages::PlaceRouteLink>> =
        std::collections::BTreeMap::new();
    for (place_id, mut entries) in routes_by_place_raw {
        entries.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| {
                    a.2.title
                        .to_ascii_lowercase()
                        .cmp(&b.2.title.to_ascii_lowercase())
                })
                .then_with(|| a.2.page_url.cmp(&b.2.page_url))
        });
        let mut seen = std::collections::BTreeSet::new();
        let links = entries
            .into_iter()
            .filter_map(|(_, _, link)| seen.insert(link.page_url.clone()).then_some(link))
            .collect();
        routes_by_place.insert(place_id, links);
    }

    let branding = site_config.branding();
    let social_dir = staging_root.join("social/routes");
    fs::create_dir_all(&social_dir)?;
    let map_cache_dir = canonical_root.join(".cache/social-maps");
    let mut route_previews: std::collections::BTreeMap<String, crate::social::RenderedPreview> =
        std::collections::BTreeMap::new();
    for obj in &catalog.objects {
        if let CatalogPayload::Route {
            color, distance_mi, ..
        } = &obj.payload
        {
            let coords = obj.geometry.as_deref().unwrap_or(&[]);
            let rendered = crate::social::render_route_image(
                coords,
                color,
                &obj.title,
                *distance_mi,
                &social_dir.join(format!("{}.png", obj.key.id)),
                &map_cache_dir,
            )
            .with_context(|| {
                format!(
                    "Failed to generate geographic preview for route {}",
                    obj.key.id
                )
            })?;
            route_previews.insert(obj.key.id.clone(), rendered);
        }
    }

    // Generate Central Texas route overview map for Home hero and OG card
    let overview_route_slices: Vec<(&[[f64; 2]], &str)> = catalog
        .objects
        .iter()
        .filter_map(|obj| match &obj.payload {
            CatalogPayload::Route { color, .. } => {
                let coords = obj.geometry.as_deref().unwrap_or(&[]);
                (!coords.is_empty()).then_some((coords, color.as_str()))
            }
            _ => None,
        })
        .collect();
    let social_root_for_overview = staging_root.join("social");
    fs::create_dir_all(&social_root_for_overview)?;
    let overview_preview = crate::social::render_overview_image(
        &overview_route_slices,
        &social_root_for_overview.join("overview.png"),
        &map_cache_dir,
    )
    .context("Failed to generate overview map preview for home page")?;

    // Generate static map previews & OG cards for all places with bounded concurrency
    let place_social_dir = staging_root.join("social/places");
    fs::create_dir_all(&place_social_dir)?;
    let place_jobs: Vec<(String, [f64; 2], String, String, String)> = catalog
        .objects
        .iter()
        .filter_map(|obj| match &obj.payload {
            CatalogPayload::Place {
                place_category,
                coordinates,
                address,
                ..
            } => {
                let cat_label = match place_category {
                    catalog_model::PlaceCategory::Viewpoint => "Viewpoint",
                    catalog_model::PlaceCategory::Food => "Food",
                    catalog_model::PlaceCategory::Landmark => "Landmark",
                    catalog_model::PlaceCategory::Stop => "Stop",
                    catalog_model::PlaceCategory::Nature => "Nature",
                    catalog_model::PlaceCategory::History => "History",
                    catalog_model::PlaceCategory::Film => "Film",
                    catalog_model::PlaceCategory::Other => "Other",
                }
                .to_string();
                let town = address.as_deref().map(str::trim).unwrap_or("").to_string();
                Some((
                    obj.key.id.clone(),
                    *coordinates,
                    obj.title.clone(),
                    cat_label,
                    town,
                ))
            }
            _ => None,
        })
        .collect();
    let mut place_previews: std::collections::BTreeMap<String, crate::social::RenderedPreview> =
        std::collections::BTreeMap::new();
    let worker_count = 6usize.min(place_jobs.len().max(1));
    let chunk_size = place_jobs.len().div_ceil(worker_count).max(1);
    let results: Vec<Result<Vec<(String, crate::social::RenderedPreview)>>> =
        std::thread::scope(|scope| {
            let handles: Vec<_> = place_jobs
                .chunks(chunk_size)
                .map(|chunk| {
                    let dir = &place_social_dir;
                    let cache = &map_cache_dir;
                    scope.spawn(move || {
                        let mut out = Vec::with_capacity(chunk.len());
                        for (id, coord, title, cat_label, town) in chunk {
                            let rendered = crate::social::render_place_image(
                                *coord,
                                title,
                                cat_label,
                                town,
                                &dir.join(format!("{id}.png")),
                                cache,
                            )
                            .with_context(|| {
                                format!("Failed to generate geographic preview for place {id}")
                            })?;
                            out.push((id.clone(), rendered));
                        }
                        Ok(out)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("place preview worker panicked")))
                })
                .collect()
        });
    for res in results {
        for (id, preview) in res? {
            place_previews.insert(id, preview);
        }
    }

    let mut overview_route_features: Vec<serde_json::Value> = Vec::new();
    for obj in &catalog.objects {
        match &obj.payload {
            CatalogPayload::Route {
                category,
                color,
                distance_mi,
                waypoints,
                via,
                route_type,
                surface,
                navigation_junctions,
                ..
            } => {
                let coords = obj.geometry.as_deref().unwrap_or(&[]);
                let bounds = compute_bounds(coords);

                let mut route_props = serde_json::Map::new();
                route_props.insert("color".into(), json!(color));
                route_props.insert("title".into(), json!(obj.title));
                route_props.insert("category".into(), json!(category));
                let is_dirt = category == "Dirt Roads"
                    || matches!(surface, Some(catalog_model::RouteSurfaceKind::Dirt));
                route_props.insert("is_dirt".into(), json!(is_dirt));

                // Authoritative geometry Feature
                let authoritative_feat = json!({
                    "type": "Feature",
                    "properties": route_props.clone(),
                    "geometry": {
                        "type": "LineString",
                        "coordinates": coords
                    }
                });
                fs::write(
                    staging_root.join(format!("data/geometry/routes/{}.geojson", obj.key.id)),
                    serde_json::to_string(&authoritative_feat)?,
                )?;

                // Overview geometry Feature
                let overview_coords = simplify_overview(coords, DEFAULT_OVERVIEW_TOLERANCE_M);
                let overview_feat = json!({
                    "type": "Feature",
                    "properties": route_props,
                    "geometry": {
                        "type": "LineString",
                        "coordinates": overview_coords
                    }
                });
                fs::write(
                    staging_root.join(format!("data/overview/routes/{}.geojson", obj.key.id)),
                    serde_json::to_string(&overview_feat)?,
                )?;
                let mut bundled_feat = overview_feat;
                if let Some(props) = bundled_feat
                    .get_mut("properties")
                    .and_then(|p| p.as_object_mut())
                {
                    props.insert("id".to_string(), json!(obj.key.id));
                }
                overview_route_features.push(bundled_feat);

                // Resolve stops & nearby places (reusing precomputed map)
                let places = places_by_route.remove(&obj.key.id).unwrap_or_default();

                // Downloads: GPX 1.1 Track, GPX 1.1 Route (shaping points), and standalone GeoJSON
                let gpx_content =
                    crate::downloads::generate_gpx_track(&obj.title, coords, &places.stops);
                fs::write(
                    staging_root.join(format!("downloads/routes/{}.gpx", obj.key.id)),
                    gpx_content,
                )?;
                let gpx_route_content =
                    crate::downloads::generate_gpx_route(&obj.title, coords, &places.stops);
                fs::write(
                    staging_root.join(format!("downloads/routes/{}-route.gpx", obj.key.id)),
                    gpx_route_content,
                )?;
                let download_geojson = crate::downloads::generate_route_geojson(coords);
                fs::write(
                    staging_root.join(format!("downloads/routes/{}.geojson", obj.key.id)),
                    serde_json::to_string(&download_geojson)?,
                )?;

                let related = resolve_related(&obj.related, &catalog);
                let photos = process_photos(&obj.photos, &canonical_root, staging_root)?;

                let start_label = navigation_junctions
                    .first()
                    .filter(|j| j.coordinates.is_some() && !j.label.trim().is_empty())
                    .map(|j| j.label.clone());

                let route_curviness = crate::curviness::compute_route_curviness(coords);
                let route_metrics_entry = route_metrics.routes.get(&obj.key.id);
                let route_surface_kind = crate::index::derive_surface_kind(
                    *surface,
                    category,
                    *distance_mi,
                    route_metrics_entry
                        .and_then(|m| m.surface.as_ref())
                        .map(|s| s.unpaved_mi),
                );
                let route_est_min = crate::index::estimate_ride_time_min(
                    *distance_mi,
                    route_curviness.as_ref().map(|c| c.level),
                    route_surface_kind,
                );
                let start_label_fallback = start_label
                    .or_else(|| waypoints.first().filter(|w| !w.trim().is_empty()).cloned());
                let detail = ObjectDetail {
                    schema_version: 1,
                    key: obj.key.clone(),
                    title: obj.title.clone(),
                    summary: obj.summary.clone(),
                    body_html: crate::pages::render_markdown(&obj.body_markdown),
                    body_markdown: obj.body_markdown.clone(),
                    tags: obj.tags.clone(),
                    sources: obj.sources.clone(),
                    photos,
                    related,
                    stops: places.stops,
                    nearby_places: places.nearby_places,
                    bounds,
                    coordinates: None,
                    category: Some(category.clone()),
                    color: Some(color.clone()),
                    distance_mi: Some(*distance_mi),
                    curviness: route_curviness,
                    elevation: route_metrics_entry.and_then(|m| m.elevation.clone()),
                    fuel: route_metrics_entry.and_then(|m| m.fuel.clone()),
                    surface: route_metrics_entry.and_then(|m| m.surface.clone()),
                    water_crossings: route_metrics_entry.and_then(|m| m.water_crossings.clone()),
                    coverage: route_metrics_entry.and_then(|m| m.coverage.clone()),
                    waypoints: Some(waypoints.clone()),
                    via: Some(via.clone()),
                    route_type: Some(*route_type),
                    start_label: start_label_fallback,
                    surface_kind: Some(route_surface_kind),
                    estimated_ride_time_min: route_est_min,
                    place_category: None,
                    address: None,
                    town: None,
                    hours: None,
                    phone: None,
                    website: None,
                    nearby_routes: Vec::new(),
                    photos_url: None,
                    author_note: obj.author_note.clone(),
                    navigation_links: crate::maps_links::google_maps_links(obj),
                    geometry_url: Some(format!("/data/geometry/routes/{}.geojson", obj.key.id)),
                    gpx_url: Some(format!("/downloads/routes/{}.gpx", obj.key.id)),
                    gpx_route_url: Some(format!("/downloads/routes/{}-route.gpx", obj.key.id)),
                };

                fs::write(
                    staging_root.join(format!("data/routes/{}.json", obj.key.id)),
                    serde_json::to_string(&detail)?,
                )?;

                // Static HTML page
                let page_dir = staging_root.join(format!("routes/{}", obj.key.id));
                fs::create_dir_all(&page_dir)?;
                let mut more_routes = crate::pages::related_routes_for_route(
                    &obj.key.id,
                    Some(category),
                    &catalog.objects,
                    4,
                );
                for card in &mut more_routes {
                    if let Some(preview) = route_previews.get(&card.id) {
                        card.apply_preview(preview);
                    }
                }
                let preview_url = route_previews
                    .get(&obj.key.id)
                    .map(|p| format!("/social/routes/{}", p.jpg_filename))
                    .unwrap_or_else(|| format!("/social/routes/{}.jpg", obj.key.id));
                let page_html = crate::pages::render_route_page_with_branding(
                    &detail,
                    production_url,
                    build_config.environment == "development",
                    more_routes,
                    &preview_url,
                    &branding,
                )?;
                fs::write(page_dir.join("index.html"), page_html)?;
            }
            CatalogPayload::Road { .. } => {
                let coords = obj.geometry.as_deref().unwrap_or(&[]);
                let bounds = compute_bounds(coords);

                let mut road_props = serde_json::Map::new();
                road_props.insert("title".into(), json!(obj.title));

                let authoritative_feat = json!({
                    "type": "Feature",
                    "properties": road_props.clone(),
                    "geometry": {
                        "type": "LineString",
                        "coordinates": coords
                    }
                });
                fs::write(
                    staging_root.join(format!("data/geometry/roads/{}.geojson", obj.key.id)),
                    serde_json::to_string(&authoritative_feat)?,
                )?;

                let overview_coords = simplify_overview(coords, DEFAULT_OVERVIEW_TOLERANCE_M);
                let overview_feat = json!({
                    "type": "Feature",
                    "properties": road_props,
                    "geometry": {
                        "type": "LineString",
                        "coordinates": overview_coords
                    }
                });
                fs::write(
                    staging_root.join(format!("data/overview/roads/{}.geojson", obj.key.id)),
                    serde_json::to_string(&overview_feat)?,
                )?;

                let related = resolve_related(&obj.related, &catalog);
                let photos = process_photos(&obj.photos, &canonical_root, staging_root)?;

                let detail = ObjectDetail {
                    schema_version: 1,
                    key: obj.key.clone(),
                    title: obj.title.clone(),
                    summary: obj.summary.clone(),
                    body_html: crate::pages::render_markdown(&obj.body_markdown),
                    body_markdown: obj.body_markdown.clone(),
                    tags: obj.tags.clone(),
                    sources: obj.sources.clone(),
                    photos,
                    related,
                    stops: Vec::new(),
                    nearby_places: Vec::new(),
                    bounds,
                    coordinates: None,
                    category: None,
                    color: None,
                    distance_mi: None,
                    curviness: None,
                    elevation: None,
                    fuel: None,
                    surface: None,
                    water_crossings: None,
                    coverage: None,
                    waypoints: None,
                    via: None,
                    route_type: None,
                    start_label: None,
                    surface_kind: None,
                    estimated_ride_time_min: None,
                    place_category: None,
                    address: None,
                    town: None,
                    hours: None,
                    phone: None,
                    website: None,
                    nearby_routes: Vec::new(),
                    photos_url: None,
                    author_note: obj.author_note.clone(),
                    navigation_links: crate::maps_links::google_maps_links(obj),
                    geometry_url: Some(format!("/data/geometry/roads/{}.geojson", obj.key.id)),
                    gpx_url: None,
                    gpx_route_url: None,
                };

                fs::write(
                    staging_root.join(format!("data/roads/{}.json", obj.key.id)),
                    serde_json::to_string(&detail)?,
                )?;

                // Static HTML page
                let page_dir = staging_root.join(format!("roads/{}", obj.key.id));
                fs::create_dir_all(&page_dir)?;
                let page_html = crate::pages::render_road_page_with_preview(
                    &detail,
                    production_url,
                    build_config.environment == "development",
                )?;
                fs::write(page_dir.join("index.html"), page_html)?;
            }
            CatalogPayload::Place {
                place_category,
                coordinates,
                address,
                photos_url,
                hours,
                phone,
                website,
                ..
            } => {
                let bounds = [
                    coordinates[0],
                    coordinates[1],
                    coordinates[0],
                    coordinates[1],
                ];
                let related = resolve_related(&obj.related, &catalog);
                let photos = process_photos(&obj.photos, &canonical_root, staging_root)?;
                let nearby_routes = routes_by_place.remove(&obj.key.id).unwrap_or_default();
                let nearby_route_backlinks: Vec<catalog_model::PlaceRouteBacklink> = nearby_routes
                    .iter()
                    .filter_map(|r| {
                        let id = r
                            .page_url
                            .trim_matches('/')
                            .strip_prefix("routes/")
                            .unwrap_or("")
                            .to_string();
                        (!id.is_empty()).then(|| catalog_model::PlaceRouteBacklink {
                            key: catalog_model::ObjectKey {
                                kind: ObjectKind::Route,
                                id,
                            },
                            title: r.title.clone(),
                            page_url: r.page_url.clone(),
                            color: r.color.clone(),
                            distance_label: r.distance_label.clone(),
                            relation_label: r.relation_label.clone(),
                        })
                    })
                    .collect();

                let detail = ObjectDetail {
                    schema_version: 1,
                    key: obj.key.clone(),
                    title: obj.title.clone(),
                    summary: obj.summary.clone(),
                    body_html: crate::pages::render_markdown(&obj.body_markdown),
                    body_markdown: obj.body_markdown.clone(),
                    tags: obj.tags.clone(),
                    sources: obj.sources.clone(),
                    photos,
                    related,
                    stops: Vec::new(),
                    nearby_places: Vec::new(),
                    bounds,
                    coordinates: Some(*coordinates),
                    category: None,
                    color: None,
                    distance_mi: None,
                    curviness: None,
                    elevation: None,
                    fuel: None,
                    surface: None,
                    water_crossings: None,
                    coverage: None,
                    waypoints: None,
                    via: None,
                    route_type: None,
                    start_label: None,
                    surface_kind: None,
                    estimated_ride_time_min: None,
                    place_category: Some(*place_category),
                    address: address.clone(),
                    town: crate::index::normalize_place_town(address.as_deref()),
                    hours: hours.clone(),
                    phone: phone.clone(),
                    website: website.clone(),
                    nearby_routes: nearby_route_backlinks,
                    photos_url: photos_url.clone(),
                    author_note: obj.author_note.clone(),
                    navigation_links: crate::maps_links::google_maps_links(obj),
                    geometry_url: None,
                    gpx_url: None,
                    gpx_route_url: None,
                };

                fs::write(
                    staging_root.join(format!("data/places/{}.json", obj.key.id)),
                    serde_json::to_string(&detail)?,
                )?;

                // Static HTML page
                let page_dir = staging_root.join(format!("places/{}", obj.key.id));
                fs::create_dir_all(&page_dir)?;
                let nearby_places = crate::pages::nearby_places_for_place(
                    &obj.key.id,
                    *coordinates,
                    &catalog.objects,
                    80_467.2,
                    4,
                );
                let place_preview_url = place_previews
                    .get(&obj.key.id)
                    .map(|p| format!("/social/places/{}", p.jpg_filename));
                let place_social_url = detail
                    .photos
                    .first()
                    .and_then(|ph| ph.variants.last())
                    .map(|v| format!("{production_url}{}", v.url))
                    .or_else(|| {
                        place_previews
                            .contains_key(&obj.key.id)
                            .then(|| format!("{production_url}/social/places/{}.png", obj.key.id))
                    });
                let page_html = crate::pages::render_place_page_with_media(
                    &detail,
                    production_url,
                    build_config.environment == "development",
                    nearby_routes,
                    nearby_places,
                    place_preview_url,
                    place_social_url,
                    &branding,
                )?;
                fs::write(page_dir.join("index.html"), page_html)?;
            }
        }
    }

    // Write bundled overview routes GeoJSON so initial map load uses 1 request instead of N
    let overview_collection = json!({
        "type": "FeatureCollection",
        "features": overview_route_features
    });
    fs::write(
        staging_root.join("data/overview/routes.geojson"),
        serde_json::to_string(&overview_collection)?,
    )?;

    // 7. Generate static CSS, Home page (/), Blog (/blog/, /blog/{id}/, /blog/feed.xml, /data/posts-index.json), About (/about/), and Privacy (/privacy/)
    fs::create_dir_all(staging_root.join("static"))?;
    fs::write(staging_root.join("static/site.css"), crate::pages::SITE_CSS)?;
    fs::write(
        staging_root.join("static/404-road-glide.avif"),
        crate::pages::NOT_FOUND_IMAGE_AVIF,
    )?;
    fs::write(
        staging_root.join("static/404-road-glide.jpg"),
        crate::pages::NOT_FOUND_IMAGE_JPG,
    )?;
    if let Some(ref overrides_rel) = site_config.static_overrides_dir {
        copy_static_overrides(&canonical_root, staging_root, overrides_rel)?;
    }
    let not_found_html = crate::pages::render_not_found_page_with_branding(&branding)?;
    fs::write(staging_root.join("404.html"), not_found_html)?;

    let overview_image_url = format!("/social/{}", overview_preview.jpg_filename);
    let home_og_image_url = Some(format!("{production_url}/social/overview.png"));
    let default_author = site_config
        .default_author
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Ride Atlas");

    let place_thumbs: std::collections::BTreeMap<String, String> = place_previews
        .iter()
        .map(|(id, p)| {
            (
                id.clone(),
                format!("/social/places/{}", p.card_jpg_filename),
            )
        })
        .collect();

    let routes_dir = staging_root.join("routes");
    fs::create_dir_all(&routes_dir)?;
    let routes_index_html = crate::pages::render_routes_index_with_branding(
        production_url,
        &catalog.objects,
        &route_previews,
        &branding,
    )?;
    fs::write(routes_dir.join("index.html"), routes_index_html)?;

    let places_dir = staging_root.join("places");
    fs::create_dir_all(&places_dir)?;
    let places_pages = crate::pages::render_places_index_pages(
        production_url,
        &catalog.objects,
        &place_thumbs,
        &branding,
    )?;
    for (page_num, html) in places_pages {
        if page_num == 1 {
            fs::write(places_dir.join("index.html"), html)?;
        } else {
            let pg_dir = places_dir.join(format!("page/{page_num}"));
            fs::create_dir_all(&pg_dir)?;
            fs::write(pg_dir.join("index.html"), html)?;
        }
    }

    let blog_dir = staging_root.join("blog");
    fs::create_dir_all(&blog_dir)?;
    let blog_index_html = crate::pages::render_blog_index(production_url, &visible_posts)?;
    fs::write(blog_dir.join("index.html"), blog_index_html)?;

    let blog_rss = crate::pages::render_blog_rss(production_url, &visible_posts);
    fs::write(blog_dir.join("feed.xml"), blog_rss)?;

    let posts_data_dir = staging_root.join("data/posts");
    fs::create_dir_all(&posts_data_dir)?;

    let mut post_summaries = Vec::with_capacity(visible_posts.len());
    for post in &visible_posts {
        let cover_processed = if let Some(ref photo) = post.cover_photo {
            let processed =
                process_photos(std::slice::from_ref(photo), &canonical_root, staging_root)?;
            processed.into_iter().next()
        } else {
            None
        };
        let post_dir = blog_dir.join(&post.id);
        fs::create_dir_all(&post_dir)?;
        let post_html = crate::pages::render_blog_post(
            post,
            production_url,
            &catalog.objects,
            cover_processed.as_ref(),
        )?;
        fs::write(post_dir.join("index.html"), post_html)?;

        let post_detail = BlogPostDetail {
            schema_version: 1,
            id: post.id.clone(),
            kind: post.kind,
            title: post.title.clone(),
            summary: post.summary.clone(),
            author: post
                .author
                .clone()
                .or_else(|| Some(default_author.to_string())),
            published_on: post.published_on.clone(),
            updated_on: post.updated_on.clone(),
            pinned: post.pinned,
            expires_on: post.expires_on.clone(),
            draft: post.draft,
            url: format!("/blog/{}/", post.id),
            cover_photo: cover_processed,
            related_routes: post.related_routes.clone(),
            related_places: post.related_places.clone(),
            tags: post.tags.clone(),
            body_markdown: post.body_markdown.clone(),
            body_html: crate::pages::render_markdown(&post.body_markdown),
        };
        fs::write(
            posts_data_dir.join(format!("{}.json", post.id)),
            serde_json::to_string(&post_detail)?,
        )?;

        post_summaries.push(BlogPostSummary {
            id: post.id.clone(),
            kind: post.kind,
            title: post.title.clone(),
            summary: post.summary.clone(),
            author: post
                .author
                .clone()
                .or_else(|| Some(default_author.to_string())),
            published_on: post.published_on.clone(),
            updated_on: post.updated_on.clone(),
            pinned: post.pinned,
            expires_on: post.expires_on.clone(),
            draft: post.draft,
            url: format!("/blog/{}/", post.id),
            related_routes: post.related_routes.clone(),
            related_places: post.related_places.clone(),
            tags: post.tags.clone(),
        });
    }
    fs::write(
        staging_root.join("data/posts-index.json"),
        serde_json::to_string(&post_summaries)?,
    )?;

    let about_dir = staging_root.join("about");
    fs::create_dir_all(&about_dir)?;
    let about_html = crate::pages::render_about_page_with_branding(production_url, &branding)?;
    fs::write(about_dir.join("index.html"), about_html)?;

    let sources_dir = staging_root.join("sources");
    fs::create_dir_all(&sources_dir)?;
    let sources_html = crate::pages::render_sources_page_with_branding(production_url, &branding)?;
    fs::write(sources_dir.join("index.html"), sources_html)?;

    // 7a. Generate static map overlay GeoJSON layers (/data/fuel-stops.geojson & /data/cell-dead-zones.geojson)
    struct AggregatedFuel {
        id: String,
        coordinates: [f64; 2],
        name: String,
        brand: Option<String>,
        address: Option<String>,
        description: Option<String>,
        note: Option<String>,
        maps_url: String,
        place_url: Option<String>,
        osm_url: Option<String>,
        routes: Vec<String>,
        source: String,
        updated_on: String,
    }
    let mut agg_fuel: Vec<AggregatedFuel> = Vec::new();

    for obj in &catalog.objects {
        if obj.key.kind != ObjectKind::Route {
            continue;
        }
        let Some(metrics) = route_metrics.routes.get(&obj.key.id) else {
            continue;
        };
        if let Some(ref fuel) = metrics.fuel {
            for stop in &fuel.stops {
                let route_entry = format!("{} (mi {:.1})", obj.title, stop.mile);
                if let Some(existing) = agg_fuel.iter_mut().find(|f| {
                    let dx = (f.coordinates[0] - stop.coordinates[0]) * 96_000.0;
                    let dy = (f.coordinates[1] - stop.coordinates[1]) * 110_540.0;
                    dx.hypot(dy) <= 90.0
                }) {
                    if !existing.routes.contains(&route_entry) {
                        existing.routes.push(route_entry);
                    }
                    if existing.address.is_none() {
                        existing.address = stop.address.clone();
                    }
                    if existing.place_url.is_none() {
                        existing.place_url = stop.place_url.clone();
                    }
                } else {
                    let osm_url = stop
                        .osm_id
                        .as_deref()
                        .map(|id| format!("https://www.openstreetmap.org/{id}"));
                    agg_fuel.push(AggregatedFuel {
                        id: catalog_model::fuel_stop_slug_id(stop),
                        coordinates: stop.coordinates,
                        name: stop.name.clone(),
                        brand: stop.brand.clone(),
                        address: stop.address.clone(),
                        description: stop.description.clone(),
                        note: stop.note.clone(),
                        maps_url: stop.maps_url.clone(),
                        place_url: stop.place_url.clone(),
                        osm_url,
                        routes: vec![route_entry],
                        source: stop.source.clone(),
                        updated_on: fuel.updated_on.clone(),
                    });
                }
            }
        }
    }

    let fuel_features: Vec<_> = agg_fuel
        .into_iter()
        .map(|f| {
            let routes_summary = if f.routes.len() <= 3 {
                f.routes.join(" · ")
            } else {
                format!("{} +{} more", f.routes[..2].join(" · "), f.routes.len() - 2)
            };
            json!({
                "type": "Feature",
                "geometry": {
                    "type": "Point",
                    "coordinates": f.coordinates
                },
                "properties": {
                    "id": f.id,
                    "name": f.name,
                    "brand": f.brand,
                    "address": f.address,
                    "description": f.description,
                    "note": f.note,
                    "routes_summary": routes_summary,
                    "maps_url": f.maps_url,
                    "place_url": f.place_url,
                    "osm_url": f.osm_url,
                    "source": f.source,
                    "updated_on": f.updated_on
                }
            })
        })
        .collect();

    fs::write(
        staging_root.join("data/fuel-stops.geojson"),
        serde_json::to_string(&json!({
            "type": "FeatureCollection",
            "features": fuel_features
        }))?,
    )?;
    let fcc_zones_path = crate::fcc_zones::ensure_fcc_zones_cache(
        &canonical_root.join(".cache/fcc-coverage"),
        &catalog.objects,
    )
    .context("Failed to prepare offline FCC H3 coverage zones cache")?;
    fs::copy(
        &fcc_zones_path,
        staging_root.join("data/cell-dead-zones.geojson"),
    )?;

    // Copy & enrich curated motorcycle repair shops overlay (/data/repair-shops.geojson)
    let repair_src_path = canonical_root.join("content/repair-shops.geojson");
    let mut repair_geojson = if repair_src_path.exists() {
        let raw = fs::read(&repair_src_path).with_context(|| {
            format!(
                "Failed to read repair shops overlay at {}",
                repair_src_path.display()
            )
        })?;
        serde_json::from_slice::<serde_json::Value>(&raw).with_context(|| {
            format!(
                "Invalid JSON in repair shops overlay at {}",
                repair_src_path.display()
            )
        })?
    } else {
        json!({ "type": "FeatureCollection", "features": [] })
    };
    if let Some(features) = repair_geojson
        .get_mut("features")
        .and_then(|v| v.as_array_mut())
    {
        for feat in features.iter_mut() {
            let coords = feat
                .get("geometry")
                .and_then(|g| g.get("coordinates"))
                .and_then(|c| c.as_array())
                .and_then(|arr| {
                    if arr.len() >= 2 {
                        Some((arr[0].as_f64()?, arr[1].as_f64()?))
                    } else {
                        None
                    }
                });
            if let (Some((lon, lat)), Some(props)) = (
                coords,
                feat.get_mut("properties").and_then(|p| p.as_object_mut()),
            ) {
                let has_maps_url = props
                    .get("maps_url")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_maps_url {
                    let name = props.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let town = props.get("town").and_then(|v| v.as_str()).unwrap_or("");
                    let query = if !name.is_empty() && !town.is_empty() {
                        format!("{name} {town} TX")
                    } else if !name.is_empty() {
                        name.to_string()
                    } else {
                        format!("{lat:.6},{lon:.6}")
                    };
                    let encoded: String =
                        url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                    props.insert(
                        "maps_url".to_string(),
                        json!(format!(
                            "https://www.google.com/maps/search/{encoded}/@{lat:.6},{lon:.6},18z"
                        )),
                    );
                }
            }
        }
    }
    fs::write(
        staging_root.join("data/repair-shops.geojson"),
        serde_json::to_string(&repair_geojson)?,
    )?;

    // 7b. Generate /alerts/ share landing page and /social/alerts.png preview image
    let route_slices: Vec<(&[[f64; 2]], &str)> = catalog
        .objects
        .iter()
        .filter_map(|obj| match &obj.payload {
            CatalogPayload::Route { color, .. } => {
                let coords = obj.geometry.as_deref().unwrap_or(&[]);
                (!coords.is_empty()).then_some((coords, color.as_str()))
            }
            _ => None,
        })
        .collect();
    let alert_pins: Vec<([f64; 2], bool)> = manual_conditions
        .advisories
        .iter()
        .filter_map(|adv| {
            adv.lat
                .zip(adv.lon)
                .map(|(lat, lon)| ([lon, lat], adv.kind == "Z"))
        })
        .collect();
    let social_root_dir = staging_root.join("social");
    fs::create_dir_all(&social_root_dir)?;
    let alerts_preview = crate::social::render_alerts_image(
        &route_slices,
        &alert_pins,
        &social_root_dir.join("alerts.png"),
        &canonical_root.join(".cache/social-maps"),
    )
    .context("Failed to generate geographic preview for /alerts/")?;
    let alerts_dir = staging_root.join("alerts");
    fs::create_dir_all(&alerts_dir)?;
    let alerts_preview_url = format!("/social/{}", alerts_preview.jpg_filename);
    let alerts_html = crate::pages::render_alerts_page_with_branding(
        production_url,
        &manual_conditions.advisories,
        &alerts_preview_url,
        &branding,
    )?;
    fs::write(alerts_dir.join("index.html"), alerts_html)?;

    // 8. Generate sitemap.xml and robots.txt
    let sitemap = crate::pages::generate_sitemap_with_sections(
        production_url,
        &catalog.objects,
        &visible_posts,
        &manual_conditions.advisories,
    );
    fs::write(staging_root.join("sitemap.xml"), sitemap)?;
    let robots_txt = crate::pages::generate_robots_txt(production_url, is_production);
    fs::write(staging_root.join("robots.txt"), robots_txt)?;

    // 9. Generate privacy/index.html
    let privacy_dir = staging_root.join("privacy");
    fs::create_dir_all(&privacy_dir)?;
    let privacy_html = crate::pages::render_privacy_page(
        production_url,
        build_config.environment == "development",
    )?;
    fs::write(privacy_dir.join("index.html"), privacy_html)?;

    // 9. Prepare client config (force analytics off in non-production builds)
    let effective_analytics = if is_production {
        site_config.analytics.clone()
    } else {
        AnalyticsConfig {
            enabled: false,
            measurement_id: None,
            production_host: site_config.analytics.production_host.clone(),
        }
    };
    let client_config = json!({
        "environment": build_config.environment,
        "analytics": effective_analytics,
        "api_base_url": site_config.api_base_url,
        "advisories_version": advisories_version,
    });
    let config_json = serde_json::to_string(&client_config)?;
    fs::write(staging_root.join("data/site-config.json"), &config_json)?;

    // 9b. Copy offline Texas ZIP centroids from .cache/census-zips/ (downloading on cache miss)
    let tx_zips_path =
        crate::zips::ensure_tx_zips_cache(&canonical_root.join(".cache/census-zips"))
            .context("Failed to prepare offline Texas ZIP centroid cache")?;
    fs::copy(&tx_zips_path, staging_root.join("data/tx-zips.json"))?;

    // 9c. Emit unified site-wide search index (/search-index.json)
    let search_index =
        crate::index::build_search_index(&index, &manual_conditions.advisories, &visible_posts);
    fs::write(
        staging_root.join("search-index.json"),
        serde_json::to_string(&search_index)?,
    )?;

    // 9d. Emit /how-to-use-gpx/ static guide page
    let gpx_guide_dir = staging_root.join("how-to-use-gpx");
    fs::create_dir_all(&gpx_guide_dir)?;
    let gpx_guide_html =
        crate::pages::render_how_to_use_gpx_page_with_branding(production_url, &branding)?;
    fs::write(gpx_guide_dir.join("index.html"), gpx_guide_html)?;

    // 9d-2. Emit /links/ static Rider Links page
    let links_dir = staging_root.join("links");
    fs::create_dir_all(&links_dir)?;
    let links_html = crate::pages::render_links_page_with_branding(production_url, &branding)?;
    fs::write(links_dir.join("index.html"), links_html)?;

    // 9d-3. Emit /bookmarks/ account bookmarks page (noindex, excluded from sitemap)
    let route_thumb_map: std::collections::BTreeMap<&str, String> = route_previews
        .iter()
        .map(|(id, p)| {
            (
                id.as_str(),
                format!("/social/routes/{}", p.card_jpg_filename),
            )
        })
        .collect();
    let thumbs_json = serde_json::to_string(&serde_json::json!({
        "routes": route_thumb_map,
        "places": &place_thumbs,
    }))?;
    let bookmarks_dir = staging_root.join("bookmarks");
    fs::create_dir_all(&bookmarks_dir)?;
    let bookmarks_html =
        crate::pages::render_bookmarks_page_with_branding(production_url, &branding, &thumbs_json)?;
    fs::write(bookmarks_dir.join("index.html"), bookmarks_html)?;

    // 9e. Emit /build-info.json for production freshness verification
    let route_count = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .count();
    let place_count = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .count();
    let git_sha = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(&canonical_root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let fcc_meta = crate::fcc_zones::read_fcc_zones_metadata(
        &canonical_root.join(".cache/fcc-coverage").join(
            crate::fcc_zones::cache_filename_for_objects(&catalog.objects),
        ),
    );
    let zips_meta = crate::zips::read_tx_zips_metadata(&canonical_root.join(".cache/census-zips"));
    let route_metrics_updated_on = route_metrics
        .routes
        .values()
        .flat_map(|m| {
            [
                m.elevation.as_ref().map(|x| x.updated_on.as_str()),
                m.fuel.as_ref().map(|x| x.updated_on.as_str()),
                m.surface.as_ref().map(|x| x.updated_on.as_str()),
                m.water_crossings.as_ref().map(|x| x.updated_on.as_str()),
                m.coverage.as_ref().map(|x| x.updated_on.as_str()),
            ]
        })
        .flatten()
        .filter(|s| !s.is_empty())
        .max()
        .map(ToOwned::to_owned);
    let build_info = json!({
        "route_count": route_count,
        "place_count": place_count,
        "post_count": visible_posts.len(),
        "advisory_count": manual_conditions.advisories.len(),
        "environment": build_config.environment,
        "git_sha": git_sha,
        "datasets": {
            "fcc_h3_zones": {
                "fetched_on": fcc_meta.as_ref().and_then(|m| m.fetched_on.clone()),
                "source_edited_on": fcc_meta.as_ref().and_then(|m| m.source_edited_on.clone()),
                "resolution": fcc_meta.as_ref().map(|m| m.resolution).unwrap_or(7),
            },
            "census_tx_zips": {
                "dataset_year": zips_meta.dataset_year,
                "fetched_on": zips_meta.fetched_on,
            },
            "route_metrics_updated_on": route_metrics_updated_on,
        },
    });
    fs::write(
        staging_root.join("build-info.json"),
        serde_json::to_string_pretty(&build_info)?,
    )?;

    // 10. Compose UI assets if ui_dir provided, and capture map_head_assets for Home hero map
    let mut map_head_assets = String::new();
    let mut widgets_script_url = String::new();
    let mut analytics_script_url = String::new();
    if let Some(ui_dir) = &build_config.ui_dir {
        if ui_dir.exists() {
            if ui_dir.is_symlink() || !ui_dir.canonicalize()?.starts_with(&canonical_root) {
                bail!("UI asset directory must be inside the build root and not a symlink");
            }
            compose_ui(
                ui_dir,
                staging_root,
                build_config.environment == "development",
                &config_json,
                production_url,
                &catalog.objects,
            )?;
            let ui_index = fs::read_to_string(ui_dir.join("index.html"))?;
            map_head_assets = extract_head_assets(&ui_index)?;
            if let Ok(entries) = fs::read_dir(staging_root.join("app")) {
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if fname.starts_with("site-widgets-") && fname.ends_with(".js") {
                        fs::copy(entry.path(), staging_root.join("app/site-widgets.js"))?;
                        widgets_script_url = format!("/app/{fname}");
                    } else if fname.starts_with("analytics-adapter-") && fname.ends_with(".js") {
                        fs::copy(entry.path(), staging_root.join("app/analytics-adapter.js"))?;
                        analytics_script_url = format!("/app/{fname}");
                    }
                }
            }
        } else {
            bail!("Provided ui_dir does not exist: '{}'", ui_dir.display());
        }
    }

    // 10b. Render Home page (/) with the live shared hero map & data-driven landing sections
    let home_head_assets = make_stylesheets_non_blocking(&map_head_assets);
    let home_html = crate::pages::render_home_page_full(
        production_url,
        &catalog.objects,
        &site_config.featured_routes,
        &visible_posts,
        &route_previews,
        &place_thumbs,
        &overview_image_url,
        home_og_image_url,
        manual_conditions.advisories.len(),
        &home_head_assets,
        &config_json,
        &widgets_script_url,
        default_author,
        &branding,
    )?;
    fs::write(staging_root.join("index.html"), home_html)?;

    // 10c. Rewrite un-fingerprinted script tags in generated HTML to fingerprinted bundle URLs
    // so CDN/browser caches pick up UI updates immediately after deploy.
    if !widgets_script_url.is_empty() || !analytics_script_url.is_empty() {
        rewrite_html_script_urls(staging_root, &widgets_script_url, &analytics_script_url)?;
    }

    // 11. Generate PWA assets and offline route packs if PWA is enabled
    if site_config.pwa.enabled {
        crate::pwa::generate_pwa_icons(staging_root)?;
        crate::pwa::generate_manifest(staging_root, &site_config.title)?;
        let packs = crate::pwa::generate_offline_route_packs(&catalog, staging_root)?;
        let site_version = crate::pwa::compute_site_version(staging_root)?;
        let shell_urls =
            crate::pwa::generate_global_offline_manifest(staging_root, &site_version, packs)?;
        crate::pwa::generate_service_worker(staging_root, &site_version, &shell_urls)?;
    }

    // 12. Commit atomic replacement
    staging.commit()?;

    Ok(())
}

fn rewrite_html_script_urls(
    dir: &Path,
    widgets_script_url: &str,
    analytics_script_url: &str,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            rewrite_html_script_urls(&path, widgets_script_url, analytics_script_url)?;
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("html") {
            continue;
        }
        let html = fs::read_to_string(&path)?;
        let mut updated = html.clone();
        if !widgets_script_url.is_empty() {
            updated = updated.replace(
                "src=\"/app/site-widgets.js\"",
                &format!("src=\"{widgets_script_url}\""),
            );
        }
        if !analytics_script_url.is_empty() {
            updated = updated.replace(
                "src=\"/app/analytics-adapter.js\"",
                &format!("src=\"{analytics_script_url}\""),
            );
        }
        if updated != html {
            fs::write(&path, updated)?;
        }
    }
    Ok(())
}

fn make_stylesheets_non_blocking(head_assets: &str) -> String {
    let mut out = Vec::new();
    for line in head_assets.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("<link ")
            && trimmed.contains("rel=\"stylesheet\"")
            && trimmed.contains("href=\"/app/")
            && !trimmed.contains("onload=")
            && let Some(end_idx) = trimmed.rfind('>')
        {
            let inner = trimmed[..end_idx].trim_end_matches('/').trim_end();
            out.push(format!(
                "{inner} media=\"print\" onload=\"this.media='all'\">"
            ));
            out.push(format!("<noscript>{trimmed}</noscript>"));
            continue;
        }
        out.push(line.to_string());
    }
    out.join("\n")
}

fn extract_head_assets(html: &str) -> Result<String> {
    let head_start = html
        .find("<head>")
        .or_else(|| html.find("<HEAD>"))
        .map(|pos| pos + 6)
        .context("Missing <head> in Trunk index.html")?;
    let head_end = html
        .find("</head>")
        .or_else(|| html.find("</HEAD>"))
        .context("Missing </head> in Trunk index.html")?;
    let head_content = &html[head_start..head_end];

    // Filter out title, common meta tags, and catalog-config script provided by root template
    let mut assets = Vec::new();
    for line in head_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("<meta ")
            || trimmed.starts_with("<title>")
            || trimmed.starts_with("</title>")
            || trimmed.starts_with("<script id=\"catalog-config\"")
        {
            continue;
        }
        assets.push(line);
    }
    Ok(assets.join("\n"))
}

fn extract_referenced_asset_urls(head_assets: &str) -> Result<Vec<String>> {
    let mut urls = Vec::new();
    let mut rest = head_assets;
    while let Some(pos) = rest.find("/app/") {
        let slice = &rest[pos..];
        let end = slice
            .find(|c: char| {
                c == '"' || c == '\'' || c == ' ' || c == '\n' || c == '\r' || c == '>' || c == ';'
            })
            .unwrap_or(slice.len());
        let url = &slice[..end];
        validate_asset_url(url)?;
        if !urls.contains(&url.to_string()) {
            urls.push(url.to_string());
        }
        rest = &slice[end..];
    }
    urls.sort();
    Ok(urls)
}

fn validate_asset_url(url: &str) -> Result<()> {
    let Some(relative) = url.strip_prefix("/app/") else {
        bail!("UI asset URL must begin with /app/: {url}");
    };
    if relative.is_empty()
        || relative.split('/').any(|segment| {
            segment.is_empty()
                || segment == "."
                || segment == ".."
                || !segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
    {
        bail!("Unsafe UI asset URL: {url}");
    }
    Ok(())
}

fn validate_head_asset_attributes(head_assets: &str) -> Result<()> {
    for attribute in ["src", "href"] {
        for quote in ['\'', '"'] {
            let needle = format!("{attribute}={quote}");
            let mut rest = head_assets;
            while let Some(offset) = rest.find(&needle) {
                let before = &rest[..offset];
                if before
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    rest = &rest[offset + needle.len()..];
                    continue;
                }
                let value_start = &rest[offset + needle.len()..];
                let end = value_start
                    .find(quote)
                    .context("Unterminated Trunk asset attribute")?;
                validate_asset_url(&value_start[..end])?;
                rest = &value_start[end + 1..];
            }
        }
    }
    Ok(())
}

fn compose_ui(
    ui_dir: &Path,
    staging_root: &Path,
    development_preview: bool,
    config_json: &str,
    production_url: &str,
    catalog_objects: &[catalog_model::CatalogObject],
) -> Result<()> {
    let index_file = ui_dir.join("index.html");
    if !index_file.is_file() || index_file.is_symlink() {
        bail!(
            "Trunk index.html not found in ui_dir: '{}'",
            ui_dir.display()
        );
    }

    let index_content = fs::read_to_string(&index_file)?;
    let head_assets = extract_head_assets(&index_content)?;
    validate_head_asset_attributes(&head_assets)?;
    let referenced_urls = extract_referenced_asset_urls(&head_assets)?;

    if referenced_urls.is_empty() {
        bail!("No UI asset references found in Trunk index.html");
    }

    // Copy UI assets into staging_root/app/
    let app_dir = staging_root.join("app");
    fs::create_dir_all(&app_dir)?;

    for entry in fs::read_dir(ui_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str != "index.html" {
            let ty = entry.file_type()?;
            if ty.is_symlink() {
                bail!(
                    "UI assets must not contain symlinks: {}",
                    entry.path().display()
                );
            }
            if name_str == "manifest.json" {
                bail!("Trunk output must not supply app/manifest.json");
            }
            let dest = app_dir.join(&name);
            if ty.is_dir() {
                copy_dir_all(&entry.path(), &dest)?;
            } else if ty.is_file() {
                fs::copy(entry.path(), dest)?;
            }
        }
    }

    // Verify all referenced UI asset URLs exist in staging_root/app/
    for url in &referenced_urls {
        if let Some(rel) = url.strip_prefix("/app/") {
            let asset_path = app_dir.join(rel);
            if !asset_path.exists() {
                bail!("Referenced UI asset URL does not exist on disk: {}", url);
            }
            if !asset_path.is_file() || asset_path.is_symlink() {
                bail!("Referenced UI asset URL is not a regular file: {}", url);
            }
        }
    }
    if !referenced_urls.iter().any(|url| url.ends_with(".js"))
        || !referenced_urls.iter().any(|url| url.ends_with(".css"))
    {
        bail!("UI index.html must reference JS and CSS assets");
    }

    let manifest = json!({
        "schema_version": 1,
        "css": referenced_urls.iter().filter(|url| url.ends_with(".css")).collect::<Vec<_>>(),
        "scripts": referenced_urls.iter().filter(|url| url.ends_with(".js")).collect::<Vec<_>>(),
        "wasm": referenced_urls.iter().filter(|url| url.ends_with(".wasm")).collect::<Vec<_>>(),
        "assets": referenced_urls,
    });
    fs::write(
        app_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;

    // Render the interactive map template into staging_root/map/index.html
    let map_dir = staging_root.join("map");
    fs::create_dir_all(&map_dir)?;
    let root_html = crate::pages::render_root_map(
        &head_assets,
        development_preview,
        config_json,
        production_url,
        catalog_objects,
    )?;
    fs::write(map_dir.join("index.html"), root_html)?;

    Ok(())
}
