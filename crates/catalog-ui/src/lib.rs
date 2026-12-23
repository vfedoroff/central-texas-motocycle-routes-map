pub mod analytics;
#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod conditions;
#[cfg(target_arch = "wasm32")]
pub mod controls;
#[cfg(target_arch = "wasm32")]
pub mod details;
#[cfg(target_arch = "wasm32")]
pub mod fuel;
pub mod loader;
pub mod map;
pub mod offline;
#[cfg(target_arch = "wasm32")]
pub mod repair;
#[cfg(target_arch = "wasm32")]
pub mod results;
pub mod saved;
pub mod search;
pub mod state;

#[cfg(target_arch = "wasm32")]
pub use app::App;
#[cfg(target_arch = "wasm32")]
pub use details::DetailView;
pub use search::{
    CatalogFilter, CatalogSort, MileageFilterError, bounds_intersect, filter_places_overlay,
    filter_summaries, filter_summaries_for_overview, filter_summaries_with_saved, sort_result_keys,
    validate_mileage,
};
pub use state::{CatalogState, ConditionsFilter, PAGE_SIZE, PanelSection, PriorResultsContext};

/// Build a Google Maps Search URL targeting the named place rather than a raw coordinate pin.
#[cfg(target_arch = "wasm32")]
pub fn place_google_maps_url(
    title: &str,
    address: Option<&str>,
    google_place_id: Option<&str>,
) -> String {
    let clean_title = title.replace('"', "");
    let clean_title = clean_title
        .split(" (")
        .next()
        .unwrap_or(&clean_title)
        .trim();
    let trimmed_addr = address.map(str::trim).filter(|a| !a.is_empty());
    let has_street_number = trimmed_addr
        .and_then(|a| a.chars().next())
        .is_some_and(|c| c.is_ascii_digit());
    let is_unlisted_spot =
        title.contains('"') || title.contains("Mural") || title.contains("Film Sites");

    let query_text = if google_place_id.is_some() {
        title.to_string()
    } else if let Some(addr) = trimmed_addr {
        if has_street_number && is_unlisted_spot {
            addr.to_string()
        } else {
            format!("{clean_title}, {addr}")
        }
    } else {
        format!("{clean_title}, Texas")
    };
    let encoded_query: String = js_sys::encode_uri_component(&query_text).into();
    let mut url = format!("https://www.google.com/maps/search/?api=1&query={encoded_query}");
    if let Some(pid) = google_place_id.map(str::trim).filter(|p| !p.is_empty()) {
        let encoded_pid: String = js_sys::encode_uri_component(pid).into();
        url.push_str(&format!("&query_place_id={encoded_pid}"));
    }
    url
}
