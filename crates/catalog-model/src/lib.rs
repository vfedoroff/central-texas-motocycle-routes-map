pub mod advisories;
pub mod topology;
pub mod types;

pub use advisories::{
    ManualConditionsPayload, ResolvedRoadAdvisory, RoadAdvisoriesFile, RoadAdvisoryInput,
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
pub use posts::{load_posts, validate_posts};
#[cfg(feature = "native")]
pub use validation::{validate_catalog, validate_catalog_with_options};
