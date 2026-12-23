use leptos::prelude::*;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FuelDirectoryItem {
    pub name: String,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub routes_summary: Option<String>,
    pub maps_url: String,
    #[serde(default)]
    pub place_url: Option<String>,
    #[serde(default)]
    pub osm_url: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub updated_on: String,
    pub coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct FuelGeoJson {
    #[serde(default)]
    features: Vec<FuelGeoFeature>,
}

#[derive(Deserialize)]
struct FuelGeoFeature {
    geometry: FuelGeoPoint,
    properties: FuelGeoProps,
}

#[derive(Deserialize)]
struct FuelGeoPoint {
    coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct FuelGeoProps {
    name: String,
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    routes_summary: Option<String>,
    maps_url: String,
    #[serde(default)]
    place_url: Option<String>,
    #[serde(default)]
    osm_url: Option<String>,
    #[serde(default)]
    source: String,
    #[serde(default)]
    updated_on: String,
}

pub fn parse_fuel_geojson(raw: &str) -> Result<Vec<FuelDirectoryItem>, String> {
    let parsed: FuelGeoJson = serde_json::from_str(raw)
        .map_err(|e| format!("Failed to parse fuel-stops.geojson: {e}"))?;
    let mut items: Vec<FuelDirectoryItem> = parsed
        .features
        .into_iter()
        .map(|f| FuelDirectoryItem {
            name: f.properties.name,
            brand: f.properties.brand,
            address: f.properties.address,
            description: f.properties.description,
            note: f.properties.note,
            routes_summary: f.properties.routes_summary,
            maps_url: f.properties.maps_url,
            place_url: f.properties.place_url,
            osm_url: f.properties.osm_url,
            source: f.properties.source,
            updated_on: f.properties.updated_on,
            coordinates: f.geometry.coordinates,
        })
        .collect();
    items.sort_by(|a, b| {
        let a_fav = a.place_url.is_some() || a.source == "curated";
        let b_fav = b.place_url.is_some() || b.source == "curated";
        b_fav
            .cmp(&a_fav)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(items)
}

#[component]
pub fn FuelPanel(
    stops: Signal<Vec<FuelDirectoryItem>>,
    loading: Signal<bool>,
    error: Signal<Option<String>>,
    on_focus_fuel: Callback<(f64, f64)>,
    id_prefix: &'static str,
) -> impl IntoView {
    let (search, set_search) = signal(String::new());

    let filtered = Memo::new(move |_| {
        let q = search.get().trim().to_lowercase();
        let all = stops.get();
        if q.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|s| {
                s.name.to_lowercase().contains(&q)
                    || s.brand
                        .as_deref()
                        .is_some_and(|b| b.to_lowercase().contains(&q))
                    || s.address
                        .as_deref()
                        .is_some_and(|a| a.to_lowercase().contains(&q))
                    || s.routes_summary
                        .as_deref()
                        .is_some_and(|r| r.to_lowercase().contains(&q))
                    || s.description
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(&q))
            })
            .collect::<Vec<_>>()
    });

    let search_id = format!("{id_prefix}-fuel-search");

    view! {
        <section class="fuel-panel" aria-label="Fuel stops">
            <div class="fuel-panel-toolbar">
                <input
                    id=search_id
                    type="search"
                    class="search-input"
                    placeholder="Filter fuel stops by brand, town, or route..."
                    aria-label="Filter fuel stops"
                    prop:value=move || search.get()
                    on:input=move |ev| set_search.set(event_target_value(&ev))
                />
                <div class="fuel-panel-meta">
                    <span>
                        {move || {
                            let shown = filtered.get().len();
                            let total = stops.get().len();
                            if shown == total {
                                format!("{total} rider-filtered fuel stops")
                            } else {
                                format!("Showing {shown} of {total} fuel stops")
                            }
                        }}
                    </span>
                    <a href="/sources/" class="fuel-panel-sources-link">"Data sources"</a>
                </div>
            </div>

            {move || {
                if loading.get() {
                    view! { <div class="results-loading">"Loading fuel stops…"</div> }.into_any()
                } else if let Some(err) = error.get() {
                    view! { <div class="results-error">{err}</div> }.into_any()
                } else {
                    let list = filtered.get();
                    if list.is_empty() {
                        view! {
                            <div class="results-empty">
                                <p>"No fuel stops match your filter."</p>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <ul class="fuel-panel-list">
                                {list.into_iter().map(|s| {
                                    let lon = s.coordinates[0];
                                    let lat = s.coordinates[1];
                                    let is_curated = s.place_url.is_some() || s.source == "curated";
                                    let badge_label = if s.source == "curated" && s.place_url.is_none() {
                                        "★ Favorite"
                                    } else {
                                        "Featured stop"
                                    };
                                    view! {
                                        <li class="fuel-panel-card">
                                            <div class="fuel-panel-card-header">
                                                <h3 class="fuel-panel-card-title">
                                                    {format!("⛽ {}", s.name)}
                                                </h3>
                                                {is_curated.then(|| view! {
                                                    <span class="badge-curated-fuel">{badge_label}</span>
                                                })}
                                            </div>
                                            {s.address.map(|addr| view! {
                                                <p class="fuel-panel-card-sub">{addr}</p>
                                            })}
                                            {s.description.map(|desc| view! {
                                                <p class="fuel-panel-card-sub">{desc}</p>
                                            })}
                                            {s.note.map(|n| view! {
                                                <p class="fuel-panel-card-note">{n}</p>
                                            })}
                                            {s.routes_summary.map(|rt| view! {
                                                <p class="fuel-panel-card-routes">{format!("Along: {rt}")}</p>
                                            })}
                                            <div class="fuel-panel-card-actions">
                                                <button
                                                    type="button"
                                                    class="btn-fuel-locate"
                                                    on:click=move |_| on_focus_fuel.run((lat, lon))
                                                >
                                                    "Show on map"
                                                </button>
                                                <a href=s.maps_url target="_blank" rel="noopener noreferrer">
                                                    "Google Maps ↗"
                                                </a>
                                                {s.osm_url.map(|u| view! {
                                                    <a href=u target="_blank" rel="noopener noreferrer">"OSM ↗"</a>
                                                })}
                                                {s.place_url.map(|u| view! {
                                                    <a href=u>"Place details →"</a>
                                                })}
                                            </div>
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        }.into_any()
                    }
                }
            }}
        </section>
    }
}
