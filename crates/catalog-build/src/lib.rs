pub mod cli;
pub mod enrich;
pub mod error;
pub mod export;
pub mod media;
pub mod pipeline;
pub mod render;

// Re-export legacy module paths so internal callers, tests, and downstream code stay unchanged.
pub use cli::scaffold;
pub use enrich::{curviness, fcc as enrich_fcc, osm as enrich_osm};
pub use export::{
    downloads, fcc_zones, geometry, index, maps_links, places_along_route, pwa, zips,
};
pub use media::{social, social_places};
pub use pipeline::{builder, staging};
pub use render::pages;

pub use catalog_model::{NearbyPlace, StopDetail};
pub use cli::scaffold::{
    ScaffoldReport, is_valid_kebab_id, scaffold_advisory, scaffold_place, scaffold_post,
    scaffold_route, today_iso_date,
};
pub use enrich::{
    EnrichOptions, EnrichReport, compute_route_curviness, compute_route_elevation, enrich_routes,
    geometry_sha256,
};
pub use error::BuildError;
pub use export::{
    DEFAULT_OVERVIEW_TOLERANCE_M, MAX_GPX_ROUTE_POINTS, MAX_GPX_TRACK_SEGMENT_M, RoutePlaces,
    build_index, build_index_with_metrics, build_stage_links, build_summary,
    build_summary_with_metrics, compute_bounds, densify_track_coords, generate_gpx,
    generate_gpx_route, generate_gpx_track, generate_route_geojson, google_maps_links,
    route_places, select_route_shaping_points, simplify_overview,
};
pub use media::{MAX_INPUT_BYTES, MAX_PIXELS, ProcessedMedia, RenderedPreview, process_image};
pub use pipeline::{BuildConfig, StagingDirectory, build_site, validate_build_paths};
pub use render::pages::{
    NearbyPlaceLink, PlaceRouteLink, RootCatalogLink, SiteBranding, generate_robots_txt,
    generate_sitemap, generate_sitemap_with_posts, generate_sitemap_with_sections, is_safe_link,
    nearby_places_for_place, related_routes_for_route, render_about_page,
    render_about_page_with_branding, render_alerts_page, render_alerts_page_with_branding,
    render_blog_index, render_home_page, render_home_page_with_branding, render_markdown,
    render_not_found_page, render_not_found_page_with_branding, render_place_page,
    render_place_page_with_context, render_place_page_with_routes, render_places_index,
    render_privacy_page, render_road_page, render_route_page, render_route_page_with_branding,
    render_route_page_with_related, render_routes_index, render_routes_index_with_branding,
    render_sources_page, render_sources_page_with_branding,
};
