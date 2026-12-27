pub mod curviness;
pub mod elevation;
pub mod fcc;
pub mod osm;

pub use curviness::compute_route_curviness;
pub use elevation::{
    EnrichOptions, EnrichReport, compute_route_elevation, enrich_routes, geometry_sha256,
    sample_along_track,
};
