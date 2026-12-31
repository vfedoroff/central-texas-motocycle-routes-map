pub mod advisories;
pub mod metrics;
pub mod topology;
pub mod types;

pub use advisories::{
    ManualConditionsPayload, ResolvedRoadAdvisory, RoadAdvisoriesFile, RoadAdvisoryInput,
};
pub use metrics::{
    CuratedFuelStop, CuratedWaterCrossing, ROUTE_METRICS_REL_PATH, ROUTE_METRICS_SCHEMA_VERSION,
    ROUTE_OVERRIDES_REL_PATH, RouteMetricsEntry, RouteMetricsFile, RouteOverrideEntry,
    RouteOverridesFile, fuel_stop_slug_id,
};
pub use topology::{Spur, detect_spurs};
pub use types::*;

#[cfg(feature = "native")]
pub use advisories::{
    current_utc_yyyy_mm_dd, load_road_advisories, validate_road_advisories,
    validate_road_advisories_at,
};

#[cfg(feature = "native")]
pub mod load;
#[cfg(feature = "native")]
pub mod posts;
#[cfg(feature = "native")]
pub mod validation;

#[cfg(feature = "native")]
pub use load::load_catalog;
#[cfg(feature = "native")]
pub use metrics::{load_route_metrics, load_route_overrides, save_route_metrics};
#[cfg(feature = "native")]
pub use posts::{load_posts, validate_posts};
#[cfg(feature = "native")]
pub use validation::{validate_catalog, validate_catalog_with_options};
