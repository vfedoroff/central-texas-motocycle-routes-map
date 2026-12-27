pub mod builder;
pub mod curviness;
pub mod downloads;
pub mod enrich;
pub mod enrich_fcc;
pub mod enrich_osm;
pub mod geometry;
pub mod index;
pub mod maps_links;
pub mod media;
pub mod pages;
pub mod places_along_route;
pub mod pwa;
pub mod social;
mod social_places;
pub mod staging;

pub use builder::{BuildConfig, build_site};
pub use catalog_model::{NearbyPlace, StopDetail};
pub use curviness::compute_route_curviness;
pub use downloads::{generate_gpx, generate_route_geojson};
pub use enrich::{
    EnrichOptions, EnrichReport, compute_route_elevation, enrich_routes, geometry_sha256,
};
pub use geometry::{DEFAULT_OVERVIEW_TOLERANCE_M, simplify_overview};
pub use index::{
    build_index, build_index_with_metrics, build_summary, build_summary_with_metrics,
    compute_bounds,
};
pub use maps_links::{build_stage_links, google_maps_links};
pub use media::{MAX_INPUT_BYTES, MAX_PIXELS, ProcessedMedia, process_image};
pub use pages::{
    NearbyPlaceLink, PlaceRouteLink, RootCatalogLink, generate_robots_txt, generate_sitemap,
    generate_sitemap_with_posts, is_safe_link, nearby_places_for_place, related_routes_for_route,
    render_about_page, render_alerts_page, render_blog_index, render_home_page, render_markdown,
    render_place_page, render_place_page_with_context, render_place_page_with_routes,
    render_places_index, render_privacy_page, render_road_page, render_route_page,
    render_route_page_with_related, render_routes_index, render_sources_page,
};
pub use places_along_route::{RoutePlaces, route_places};
pub use staging::{StagingDirectory, validate_build_paths};
