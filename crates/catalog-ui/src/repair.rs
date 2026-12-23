use leptos::prelude::*;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RepairDirectoryItem {
    pub name: String,
    #[serde(default)]
    pub town: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub hours: String,
    #[serde(default)]
    pub shop_type: String,
    #[serde(default)]
    pub tire_service: String,
    #[serde(default)]
    pub website: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub maps_url: String,
    pub coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct RepairGeoJson {
    #[serde(default)]
    features: Vec<RepairGeoFeature>,
}

#[derive(Deserialize)]
struct RepairGeoFeature {
    geometry: RepairGeoPoint,
    properties: RepairGeoProps,
}

#[derive(Deserialize)]
struct RepairGeoPoint {
    coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct RepairGeoProps {
    name: String,
    #[serde(default)]
    town: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    hours: String,
    #[serde(default, rename = "type")]
    shop_type: String,
    #[serde(default)]
    tire_service: String,
    #[serde(default)]
    website: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    maps_url: String,
}

fn tire_rank(tire_service: &str) -> u8 {
    if tire_service == "confirmed" {
        0
    } else if tire_service.starts_with("confirmed") {
        1
    } else {
        2
    }
}

pub fn parse_repair_geojson(raw: &str) -> Result<Vec<RepairDirectoryItem>, String> {
    let parsed: RepairGeoJson = serde_json::from_str(raw)
        .map_err(|e| format!("Failed to parse repair-shops.geojson: {e}"))?;
    let mut items: Vec<RepairDirectoryItem> = parsed
        .features
        .into_iter()
        .map(|f| RepairDirectoryItem {
            name: f.properties.name,
            town: f.properties.town,
            address: f.properties.address,
            phone: f.properties.phone,
            hours: f.properties.hours,
            shop_type: f.properties.shop_type,
            tire_service: f.properties.tire_service,
            website: f.properties.website,
            note: f.properties.note,
            maps_url: f.properties.maps_url,
            coordinates: f.geometry.coordinates,
        })
        .collect();
    items.sort_by(|a, b| {
        tire_rank(&a.tire_service)
            .cmp(&tire_rank(&b.tire_service))
            .then_with(|| a.town.to_lowercase().cmp(&b.town.to_lowercase()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(items)
}

#[component]
pub fn RepairPanel(
    shops: Signal<Vec<RepairDirectoryItem>>,
    loading: Signal<bool>,
    error: Signal<Option<String>>,
    on_focus_repair: Callback<(f64, f64)>,
    id_prefix: &'static str,
) -> impl IntoView {
    let (search, set_search) = signal(String::new());
    let (tires_only, set_tires_only) = signal(false);

    let filtered = Memo::new(move |_| {
        let q = search.get().trim().to_lowercase();
        let only_tires = tires_only.get();
        let all = shops.get();
        all.into_iter()
            .filter(|s| {
                if only_tires && !s.tire_service.starts_with("confirmed") {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                s.name.to_lowercase().contains(&q)
                    || s.town.to_lowercase().contains(&q)
                    || s.address.to_lowercase().contains(&q)
                    || s.shop_type.to_lowercase().contains(&q)
                    || s.note.to_lowercase().contains(&q)
            })
            .collect::<Vec<_>>()
    });

    let search_id = format!("{id_prefix}-repair-search");

    view! {
        <section class="fuel-panel repair-panel" aria-label="Motorcycle repair shops">
            <div class="fuel-panel-toolbar">
                <input
                    id=search_id
                    type="search"
                    class="search-input"
                    placeholder="Filter repair shops by town, name, or type..."
                    aria-label="Filter repair shops"
                    prop:value=move || search.get()
                    on:input=move |ev| set_search.set(event_target_value(&ev))
                />
                <div class="fuel-panel-meta">
                    <span>
                        {move || {
                            let shown = filtered.get().len();
                            let total = shops.get().len();
                            if shown == total {
                                format!("{total} validated repair shops")
                            } else {
                                format!("Showing {shown} of {total} shops")
                            }
                        }}
                    </span>
                    <button
                        type="button"
                        class=move || if tires_only.get() { "repair-filter-chip is-active" } else { "repair-filter-chip" }
                        aria-pressed=move || if tires_only.get() { "true" } else { "false" }
                        on:click=move |_| set_tires_only.update(|v| *v = !*v)
                    >
                        "Tires confirmed"
                    </button>
                </div>
            </div>

            {move || {
                if loading.get() {
                    view! { <div class="results-loading">"Loading repair shops…"</div> }.into_any()
                } else if let Some(err) = error.get() {
                    view! { <div class="results-error">{err}</div> }.into_any()
                } else {
                    let list = filtered.get();
                    if list.is_empty() {
                        view! {
                            <div class="results-empty">
                                <p>"No repair shops match your filter."</p>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <ul class="fuel-panel-list">
                                {list.into_iter().map(|s| {
                                    let lon = s.coordinates[0];
                                    let lat = s.coordinates[1];
                                    let title = if s.town.is_empty() {
                                        format!("🔧 {}", s.name)
                                    } else {
                                        format!("🔧 {} — {}", s.name, s.town)
                                    };
                                    let tire_badge = if s.tire_service == "confirmed" {
                                        Some(("badge-tire-confirmed", "Tires confirmed"))
                                    } else if s.tire_service.starts_with("confirmed") {
                                        Some(("badge-tire-loose", "Loose wheels"))
                                    } else {
                                        None
                                    };
                                    let tel_href = if s.phone.is_empty() {
                                        None
                                    } else {
                                        let digits: String = s
                                            .phone
                                            .chars()
                                            .filter(|c| c.is_ascii_digit() || *c == '+')
                                            .collect();
                                        Some(format!("tel:{digits}"))
                                    };
                                    let phone_label = s.phone.clone();
                                    let website = if s.website.trim().is_empty() {
                                        None
                                    } else {
                                        Some(s.website.clone())
                                    };
                                    let maps_url = if s.maps_url.trim().is_empty() {
                                        None
                                    } else {
                                        Some(s.maps_url.clone())
                                    };
                                    view! {
                                        <li class="fuel-panel-card">
                                            <div class="fuel-panel-card-header">
                                                <h3 class="fuel-panel-card-title">{title}</h3>
                                                {tire_badge.map(|(cls, lbl)| view! {
                                                    <span class=cls>{lbl}</span>
                                                })}
                                            </div>
                                            {(!s.shop_type.is_empty()).then(|| view! {
                                                <p class="fuel-panel-card-routes">{s.shop_type}</p>
                                            })}
                                            {(!s.address.is_empty()).then(|| view! {
                                                <p class="fuel-panel-card-sub">{s.address}</p>
                                            })}
                                            {(!s.hours.is_empty()).then(|| view! {
                                                <p class="fuel-panel-card-sub">{format!("🕒 {}", s.hours)}</p>
                                            })}
                                            {(!s.note.is_empty()).then(|| view! {
                                                <p class="fuel-panel-card-note">{s.note}</p>
                                            })}
                                            <div class="fuel-panel-card-actions">
                                                <button
                                                    type="button"
                                                    class="btn-fuel-locate"
                                                    on:click=move |_| on_focus_repair.run((lat, lon))
                                                >
                                                    "Show on map"
                                                </button>
                                                {tel_href.map(|href| view! {
                                                    <a href=href>{format!("📞 {phone_label}")}</a>
                                                })}
                                                {website.map(|u| view! {
                                                    <a href=u target="_blank" rel="noopener noreferrer">"Website ↗"</a>
                                                })}
                                                {maps_url.map(|u| view! {
                                                    <a href=u target="_blank" rel="noopener noreferrer">"Google Maps ↗"</a>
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
