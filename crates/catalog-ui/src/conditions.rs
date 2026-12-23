//! Live road conditions (TxDOT DriveTexas) panel.
//!
//! Data is fetched by the Leaflet adapter from the public TxDOT ArcGIS
//! service and pushed into the app through the `onConditionsUpdate` map
//! config callback. This module owns the shared types and the panel UI.

use std::collections::{HashMap, HashSet};

use catalog_model::{Bounds, CatalogIndex, ObjectKind};
use serde::Deserialize;

use crate::state::ConditionsFilter;

const ROUTE_ALERT_BOUNDS_PAD_DEG: f64 = 0.03;

/// One road-condition segment, normalized by the map adapter.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConditionAlert {
    #[serde(default)]
    pub id: Option<String>,
    /// Prettified route name, e.g. "RM 336".
    pub road: String,
    /// TxDOT condition code: C (construction), Z (closed), D (damage),
    /// F (flooding), A (accident), O (other).
    #[serde(rename = "type")]
    pub kind: String,
    /// True when the description mentions seal coat / chip seal / loose
    /// aggregate — the case riders care about most.
    pub seal: bool,
    pub from: String,
    pub to: String,
    pub desc: String,
    pub detour: bool,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    #[serde(default)]
    pub route_ids: Vec<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub verified_on: Option<String>,
    #[serde(default)]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub source_label: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
}

pub const TXDOT_SOURCE_LABEL: &str = "TxDOT DriveTexas";
pub const TXDOT_SOURCE_URL: &str = "https://drivetexas.org";

pub struct ConditionSourceLink {
    pub label: &'static str,
    pub url: &'static str,
}

pub struct ConditionSource {
    pub name: &'static str,
    pub note: &'static str,
    pub links: &'static [ConditionSourceLink],
}

pub const STATE_CONDITION_SOURCES: &[ConditionSource] = &[
    ConditionSource {
        name: "DriveTexas — TxDOT",
        note: "All state roads (US, TX/SH, FM, RM, RR) · Phone: 800-452-9292",
        links: &[ConditionSourceLink {
            label: "Open ↗",
            url: "https://drivetexas.org",
        }],
    },
    ConditionSource {
        name: "TxDOT Project Tracker",
        note: "Planned & active state road projects",
        links: &[ConditionSourceLink {
            label: "Open ↗",
            url: "https://www.txdot.gov/projects/project-tracker.html",
        }],
    },
    ConditionSource {
        name: "ATXFloods",
        note: "Central Texas low-water crossings & flood closures",
        links: &[ConditionSourceLink {
            label: "Open ↗",
            url: "https://www.atxfloods.com",
        }],
    },
    ConditionSource {
        name: "Austin Mobility",
        note: "City of Austin street closures",
        links: &[ConditionSourceLink {
            label: "Open ↗",
            url: "https://www.austintexas.gov/mobility",
        }],
    },
];

pub const COUNTY_CONDITION_SOURCES: &[ConditionSource] = &[
    ConditionSource {
        name: "Williamson County",
        note: "Standing closure & detour page · R&B 512-943-3330",
        links: &[
            ConditionSourceLink {
                label: "Closures ↗",
                url: "https://www.wilcotx.gov/657/Road-Closures-Detours",
            },
            ConditionSourceLink {
                label: "Projects ↗",
                url: "https://www.wilcotx.gov/2063/Projects-Construction",
            },
        ],
    },
    ConditionSource {
        name: "Kerr County",
        note: "Standing R&B closure table · 830-257-2993",
        links: &[
            ConditionSourceLink {
                label: "Closures ↗",
                url: "https://kerrcountytx.gov/kerr-county-all-departments/kerr-county-road-and-bridge",
            },
            ConditionSourceLink {
                label: "Facebook ↗",
                url: "https://www.facebook.com/kerrcountytexas",
            },
        ],
    },
    ConditionSource {
        name: "Gillespie County",
        note: "Emergency Management road & flood updates · 830-997-7521",
        links: &[
            ConditionSourceLink {
                label: "EM Page ↗",
                url: "https://www.gillespiecounty.gov/1196/Emergency-Management-Fire-Rescue-EMS",
            },
            ConditionSourceLink {
                label: "Facebook ↗",
                url: "https://www.facebook.com/people/FredericksburgGillespie-County-TX-Emergency-Management/61584893912658/",
            },
        ],
    },
    ConditionSource {
        name: "Llano County",
        note: "OEM Facebook posts R&B & TxDOT closures",
        links: &[
            ConditionSourceLink {
                label: "OEM FB ↗",
                url: "https://www.facebook.com/LlanoCountyOEM",
            },
            ConditionSourceLink {
                label: "County ↗",
                url: "https://www.llanocounty.gov/",
            },
        ],
    },
    ConditionSource {
        name: "Burnet County",
        note: "Event-driven flood/closure lists · 512-756-5420",
        links: &[
            ConditionSourceLink {
                label: "Sheriff FB ↗",
                url: "https://www.facebook.com/burnetsheriff",
            },
            ConditionSourceLink {
                label: "County ↗",
                url: "https://www.burnetcountytexas.org/",
            },
        ],
    },
    ConditionSource {
        name: "Blanco County",
        note: "No county closure feed · Judge 830-868-4266",
        links: &[
            ConditionSourceLink {
                label: "Roads Desk ↗",
                url: "https://blanco.report/topics/roads-and-traffic",
            },
            ConditionSourceLink {
                label: "Notices ↗",
                url: "https://www.co.blanco.tx.us/page/blanco.Public.Notices",
            },
        ],
    },
    ConditionSource {
        name: "Bandera County",
        note: "Event-driven flood lists · R&B 830-796-4524",
        links: &[
            ConditionSourceLink {
                label: "Sheriff FB ↗",
                url: "https://www.facebook.com/banderacountysheriff",
            },
            ConditionSourceLink {
                label: "R&B ↗",
                url: "https://www.banderacounty.gov/page/road.bridge",
            },
        ],
    },
    ConditionSource {
        name: "Medina County",
        note: "Event-driven flood closure lists",
        links: &[
            ConditionSourceLink {
                label: "OEM FB ↗",
                url: "https://www.facebook.com/MedinaCountyOEM",
            },
            ConditionSourceLink {
                label: "County ↗",
                url: "https://www.medinacountytexas.org/",
            },
        ],
    },
    ConditionSource {
        name: "Kimble County",
        note: "Sheriff advisories & flood closures",
        links: &[
            ConditionSourceLink {
                label: "Sheriff FB ↗",
                url: "https://www.facebook.com/kimblecountysheriff",
            },
            ConditionSourceLink {
                label: "County ↗",
                url: "https://www.co.kimble.tx.us/",
            },
        ],
    },
    ConditionSource {
        name: "Real County",
        note: "No online county feed (use DriveTexas) · Sheriff 830-232-5201",
        links: &[
            ConditionSourceLink {
                label: "Sheriff ↗",
                url: "https://www.co.real.tx.us/page/real.Sheriff",
            },
            ConditionSourceLink {
                label: "County ↗",
                url: "https://www.co.real.tx.us/",
            },
        ],
    },
    ConditionSource {
        name: "Mason County",
        note: "No online county feed (use DriveTexas) · R&B 325-347-2302",
        links: &[ConditionSourceLink {
            label: "County ↗",
            url: "https://www.co.mason.tx.us/page/mason.Home",
        }],
    },
];

#[derive(Clone, Debug, PartialEq)]
pub struct FocusAlertRequest {
    pub id: Option<String>,
    pub lat: f64,
    pub lon: f64,
}

impl ConditionAlert {
    pub fn focus_id(&self) -> String {
        self.id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}|{}|{}|{}", self.road, self.kind, self.from, self.to))
    }

    pub fn is_curated(&self) -> bool {
        self.source.as_deref() == Some("curated")
    }

    pub fn display_source_label(&self) -> &str {
        self.source_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if self.is_curated() {
                    "Curated source"
                } else {
                    TXDOT_SOURCE_LABEL
                }
            })
    }

    pub fn display_source_url(&self) -> Option<&str> {
        self.source_url
            .as_deref()
            .map(str::trim)
            .filter(|u| u.starts_with("https://"))
            .or_else(|| (!self.is_curated()).then_some(TXDOT_SOURCE_URL))
    }

    pub fn display_dates_suffix(&self) -> String {
        match (&self.verified_on, &self.valid_until) {
            (Some(v), Some(u)) => format!(" · Verified {v} · valid thru {u}"),
            (Some(v), None) => format!(" · Verified {v}"),
            (None, Some(u)) => format!(" · Valid thru {u}"),
            (None, None) => String::new(),
        }
    }

    pub fn badge_label(&self) -> &'static str {
        if self.kind == "Z" {
            "CLOSED"
        } else if self.seal {
            "CHIP SEAL"
        } else if self.kind == "F" {
            "FLOODING"
        } else if self.kind == "D" {
            "DAMAGE"
        } else {
            "WORK"
        }
    }

    pub fn badge_class(&self) -> &'static str {
        if self.kind == "Z" {
            "cond-badge cond-badge-closed"
        } else if self.seal {
            "cond-badge cond-badge-seal"
        } else if self.kind == "F" {
            "cond-badge cond-badge-flood"
        } else {
            "cond-badge cond-badge-work"
        }
    }

    /// Sort priority: closures first, then chip seal, damage, flooding, work.
    pub fn priority(&self) -> u8 {
        if self.kind == "Z" {
            0
        } else if self.seal {
            1
        } else if self.kind == "D" {
            2
        } else if self.kind == "F" {
            3
        } else {
            4
        }
    }

    pub fn matches_filter(&self, filter: ConditionsFilter) -> bool {
        match filter {
            ConditionsFilter::All | ConditionsFilter::OnRoutes => true,
            ConditionsFilter::Closures => self.kind == "Z",
            ConditionsFilter::ChipSeal => self.seal,
        }
    }
}

fn road_name_variants(road: &str) -> Vec<String> {
    let trimmed = road.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "texas highway" {
        return Vec::new();
    }

    let tokens: Vec<String> = trimmed
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut variants = Vec::new();
    let mut push_unique = |candidate: String| {
        if candidate.len() >= 2
            && candidate.chars().any(|c| c.is_ascii_alphanumeric())
            && !variants.contains(&candidate)
        {
            variants.push(candidate);
        }
    };

    push_unique(trimmed.clone());
    push_unique(tokens.join(" "));
    push_unique(tokens.join("-"));
    push_unique(tokens.join(""));

    // Split joined prefix+number tokens like "fm1431" -> "fm 1431" and "fm-1431"
    if tokens.len() == 1 {
        let tok = &tokens[0];
        let alpha_end = tok
            .char_indices()
            .take_while(|(_, c)| c.is_ascii_alphabetic())
            .last()
            .map(|(idx, c)| idx + c.len_utf8())
            .unwrap_or(0);
        if alpha_end > 0 && alpha_end < tok.len() {
            let (prefix, rest) = tok.split_at(alpha_end);
            if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                push_unique(format!("{prefix} {rest}"));
                push_unique(format!("{prefix}-{rest}"));
            }
        }
    }

    variants
}

pub fn road_name_matches_text(road: &str, text: &str) -> bool {
    let variants = road_name_variants(road);
    if variants.is_empty() {
        return false;
    }
    let haystack = text.to_ascii_lowercase();
    if haystack.is_empty() {
        return false;
    }

    for needle in &variants {
        let mut search_from = 0usize;
        while let Some(rel_idx) = haystack[search_from..].find(needle) {
            let start = search_from + rel_idx;
            let end = start + needle.len();
            let prev_ok = haystack[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            let next_ok = haystack[end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            if prev_ok && next_ok {
                return true;
            }
            search_from = start + 1;
        }
    }

    false
}

fn alert_within_bounds(alert: &ConditionAlert, bounds: &Bounds) -> bool {
    match (alert.lat, alert.lon) {
        (Some(lat), Some(lon)) => {
            lon >= bounds[0] - ROUTE_ALERT_BOUNDS_PAD_DEG
                && lon <= bounds[2] + ROUTE_ALERT_BOUNDS_PAD_DEG
                && lat >= bounds[1] - ROUTE_ALERT_BOUNDS_PAD_DEG
                && lat <= bounds[3] + ROUTE_ALERT_BOUNDS_PAD_DEG
        }
        _ => true,
    }
}

pub fn alert_distance_to_user_mi(alert: &ConditionAlert, user_loc: &[f64; 2]) -> Option<f64> {
    let (Some(lat), Some(lon)) = (alert.lat, alert.lon) else {
        return None;
    };
    if !lat.is_finite() || !lon.is_finite() {
        return None;
    }
    Some(crate::search::haversine_distance_mi(
        user_loc[0],
        user_loc[1],
        lon,
        lat,
    ))
}

fn road_sort_key(road: &str) -> (String, u32, String) {
    let lower = road.trim().to_ascii_lowercase();
    let digit_start = lower.find(|c: char| c.is_ascii_digit());
    let (prefix, num) = match digit_start {
        Some(idx) => {
            let prefix = lower[..idx].trim().to_string();
            let digits: String = lower[idx..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            let num = digits.parse::<u32>().unwrap_or(u32::MAX);
            (prefix, num)
        }
        None => (lower.clone(), u32::MAX),
    };
    (prefix, num, lower)
}

fn cmp_alert_severity_and_road(a: &ConditionAlert, b: &ConditionAlert) -> std::cmp::Ordering {
    a.priority()
        .cmp(&b.priority())
        .then_with(|| road_sort_key(&a.road).cmp(&road_sort_key(&b.road)))
        .then_with(|| {
            a.from
                .to_ascii_lowercase()
                .cmp(&b.from.to_ascii_lowercase())
        })
        .then_with(|| a.focus_id().cmp(&b.focus_id()))
}

pub fn sort_alerts(
    alerts: &mut [ConditionAlert],
    user_location: Option<[f64; 2]>,
    prefer_severity: bool,
) {
    if let Some(loc) = user_location.filter(|_| !prefer_severity) {
        alerts.sort_by(|a, b| {
            let dist_ord = match (
                alert_distance_to_user_mi(a, &loc),
                alert_distance_to_user_mi(b, &loc),
            ) {
                (Some(da), Some(db)) => da.total_cmp(&db),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            dist_ord.then_with(|| cmp_alert_severity_and_road(a, b))
        });
    } else {
        alerts.sort_by(cmp_alert_severity_and_road);
    }
}

pub fn matched_route_ids_for_alert(alert: &ConditionAlert, catalog: &CatalogIndex) -> Vec<String> {
    if !alert.route_ids.is_empty() {
        let valid_routes: HashSet<&str> = catalog
            .objects
            .iter()
            .filter(|o| o.key.kind == ObjectKind::Route)
            .map(|o| o.key.id.as_str())
            .collect();
        let mut out = Vec::new();
        for id in &alert.route_ids {
            if valid_routes.contains(id.as_str()) && !out.contains(id) {
                out.push(id.clone());
            }
        }
        return out;
    }

    if alert.is_curated() {
        return Vec::new();
    }

    catalog
        .objects
        .iter()
        .filter(|o| {
            o.key.kind == ObjectKind::Route
                && alert_within_bounds(alert, &o.bounds)
                && road_name_matches_text(&alert.road, &o.search_text)
        })
        .map(|o| o.key.id.clone())
        .collect()
}

pub fn matching_alerts_for_route(
    alerts: &[ConditionAlert],
    route_id: &str,
    via: Option<&str>,
    title: &str,
    bounds: Option<Bounds>,
) -> Vec<ConditionAlert> {
    let mut matched: Vec<ConditionAlert> = alerts
        .iter()
        .filter(|a| {
            if !a.route_ids.is_empty() {
                a.route_ids.iter().any(|id| id == route_id)
            } else if a.is_curated() {
                false
            } else {
                let bounds_ok = bounds.is_none_or(|b| alert_within_bounds(a, &b));
                bounds_ok
                    && (via.is_some_and(|v| road_name_matches_text(&a.road, v))
                        || road_name_matches_text(&a.road, title))
            }
        })
        .cloned()
        .collect();
    matched.sort_by(|a, b| {
        a.priority()
            .cmp(&b.priority())
            .then_with(|| a.road.cmp(&b.road))
    });
    matched
}

pub fn route_alert_summary_map(
    alerts: &[ConditionAlert],
    catalog: &CatalogIndex,
) -> HashMap<String, (usize, bool)> {
    let mut summary: HashMap<String, (usize, bool)> = HashMap::new();
    for alert in alerts {
        let is_closure = alert.kind == "Z";
        for route_id in matched_route_ids_for_alert(alert, catalog) {
            let entry = summary.entry(route_id).or_insert((0, false));
            entry.0 += 1;
            entry.1 |= is_closure;
        }
    }
    summary
}

/// Load state of the conditions feed, as reported by the map adapter.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ConditionsStatus {
    #[default]
    Loading,
    Ready {
        updated: String,
        total: usize,
    },
    Error(String),
}

/// Payload of the adapter's `onConditionsUpdate` callback.
#[derive(Clone, Debug, Deserialize)]
pub struct ConditionsUpdate {
    pub alerts: Vec<ConditionAlert>,
    pub updated: String,
    pub total: usize,
    pub error: Option<String>,
}

#[cfg(target_arch = "wasm32")]
use catalog_model::ObjectKey;
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;
#[cfg(target_arch = "wasm32")]
use web_sys::wasm_bindgen::JsCast;

#[cfg(target_arch = "wasm32")]
const MAX_LISTED_ALERTS: usize = 25;

#[cfg(target_arch = "wasm32")]
#[component]
pub fn ConditionsPanel(
    alerts: Signal<Vec<ConditionAlert>>,
    status: Signal<ConditionsStatus>,
    overlay_visible: Signal<bool>,
    on_overlay_toggle: Callback<bool>,
    filter: Signal<ConditionsFilter>,
    on_filter_change: Callback<ConditionsFilter>,
    on_retry: Callback<()>,
    #[prop(default = Signal::derive(|| None))] catalog: Signal<Option<CatalogIndex>>,
    #[prop(default = Signal::derive(|| None))] active_alert_id: Signal<Option<String>>,
    #[prop(default = Signal::derive(|| None))] user_location: Signal<Option<[f64; 2]>>,
    #[prop(default = Callback::new(|_| {}))] on_locate_me: Callback<()>,
    #[prop(default = Callback::new(|_| {}))] on_select_route: Callback<ObjectKey>,
    #[prop(default = Callback::new(|_| {}))] on_focus_alert: Callback<FocusAlertRequest>,
    #[prop(default = "desktop")] id_prefix: &'static str,
) -> impl IntoView {
    let toggle_id = format!("{}-conditions-toggle", id_prefix);
    let manual_copy_id = format!("{}-alerts-manual-copy", id_prefix);
    let (share_status, set_share_status) = signal(Option::<String>::None);
    let (show_manual_share, set_show_manual_share) = signal(false);
    let (manual_share_url, set_manual_share_url) = signal(String::new());
    let (prefer_severity, set_prefer_severity) = signal(false);
    let sort_by_nearest =
        Signal::derive(move || user_location.get().is_some() && !prefer_severity.get());

    let on_share_alerts = move || {
        set_share_status.set(None);
        let mut share_url = String::new();
        if let Some(win) = web_sys::window() {
            if let Ok(origin) = win.location().origin() {
                share_url = format!("{}/alerts/", origin.trim_end_matches('/'));
            }
        }
        if share_url.is_empty() {
            share_url = "/alerts/".to_string();
        }
        let url_to_copy = share_url.clone();
        if let Some(win) = web_sys::window() {
            let nav = win.navigator();
            if let Ok(value) = js_sys::Reflect::get(
                nav.as_ref(),
                &web_sys::wasm_bindgen::JsValue::from_str("share"),
            ) {
                if let Some(share) = value.dyn_ref::<js_sys::Function>() {
                    let data = js_sys::Object::new();
                    let _ = js_sys::Reflect::set(
                        &data,
                        &"title".into(),
                        &"Central Texas Road Alerts — Ride Atlas".into(),
                    );
                    let _ = js_sys::Reflect::set(&data, &"url".into(), &url_to_copy.clone().into());
                    if let Ok(result) = share.call1(nav.as_ref(), &data) {
                        let promise = js_sys::Promise::resolve(&result);
                        wasm_bindgen_futures::spawn_local(async move {
                            if let Err(err) = wasm_bindgen_futures::JsFuture::from(promise).await {
                                let name = js_sys::Reflect::get(&err, &"name".into())
                                    .ok()
                                    .and_then(|v| v.as_string());
                                if name.as_deref() != Some("AbortError") {
                                    match wasm_bindgen_futures::JsFuture::from(
                                        nav.clipboard().write_text(&url_to_copy),
                                    )
                                    .await
                                    {
                                        Ok(_) => {
                                            set_share_status.set(Some("Link copied".to_string()));
                                            set_show_manual_share.set(false);
                                        }
                                        Err(_) => {
                                            set_show_manual_share.set(true);
                                            set_manual_share_url.set(url_to_copy);
                                        }
                                    }
                                }
                            }
                        });
                        return;
                    }
                }
            }
            let clipboard = nav.clipboard();
            let promise = clipboard.write_text(&url_to_copy);
            let url_for_fallback = url_to_copy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(promise).await {
                    Ok(_) => {
                        set_share_status.set(Some("Link copied".to_string()));
                        set_show_manual_share.set(false);
                    }
                    Err(_) => {
                        set_show_manual_share.set(true);
                        set_manual_share_url.set(url_for_fallback);
                    }
                }
            });
        } else {
            set_show_manual_share.set(true);
            set_manual_share_url.set(url_to_copy);
        }
    };

    let on_routes_count = Signal::derive(move || {
        let cat_opt = catalog.get();
        alerts
            .get()
            .iter()
            .filter(|a| match cat_opt.as_ref() {
                Some(cat) => !matched_route_ids_for_alert(a, cat).is_empty(),
                None => !a.route_ids.is_empty(),
            })
            .count()
    });

    let visible_alerts = Signal::derive(move || {
        let cur_filter = filter.get();
        let cat_opt = catalog.get();
        let mut list: Vec<ConditionAlert> = alerts
            .get()
            .into_iter()
            .filter(|a| {
                if cur_filter == ConditionsFilter::OnRoutes {
                    match cat_opt.as_ref() {
                        Some(cat) => !matched_route_ids_for_alert(a, cat).is_empty(),
                        None => !a.route_ids.is_empty(),
                    }
                } else {
                    a.matches_filter(cur_filter)
                }
            })
            .collect();
        sort_alerts(&mut list, user_location.get(), prefer_severity.get());
        list
    });

    view! {
        <div class="conditions-panel" role="tabpanel" aria-label="Road conditions">
            <div class="conditions-live-row">
                {move || match status.get() {
                    ConditionsStatus::Loading => view! {
                        <span class="conditions-live-dot is-loading" aria-hidden="true"></span>
                        <span>"Loading live conditions…"</span>
                    }.into_any(),
                    ConditionsStatus::Ready { updated, total } => view! {
                        <span class="conditions-live-dot" aria-hidden="true"></span>
                        <span>{format!("Live · updated {} · {} active in Central Texas", updated, total)}</span>
                    }.into_any(),
                    ConditionsStatus::Error(_) => view! {
                        <span class="conditions-live-dot is-error" aria-hidden="true"></span>
                        <span>"Live conditions unavailable"</span>
                    }.into_any(),
                }}
                <button
                    type="button"
                    class="btn-share-alerts"
                    on:click=move |_| on_share_alerts()
                >
                    "Share alerts"
                </button>
            </div>
            <div class="conditions-share-status" role="status" aria-live="polite">
                {move || share_status.get().unwrap_or_default()}
            </div>
            {move || show_manual_share.get().then(|| {
                let input_id = manual_copy_id.clone();
                view! {
                    <div class="manual-copy-container">
                        <label for=input_id.clone() class="manual-copy-label">"Copy this link manually:"</label>
                        <input
                            id=input_id
                            type="text"
                            readonly
                            class="input-manual-copy"
                            prop:value=move || manual_share_url.get()
                            on:focus=move |ev| {
                                if let Ok(input) = event_target::<web_sys::HtmlInputElement>(&ev).dyn_into::<web_sys::HtmlInputElement>() {
                                    input.select();
                                }
                            }
                        />
                    </div>
                }
            })}

            <div class="conditions-filters" role="group" aria-label="Condition filters">
                {[
                    (ConditionsFilter::All, "All"),
                    (ConditionsFilter::OnRoutes, "On routes"),
                    (ConditionsFilter::Closures, "Closures"),
                    (ConditionsFilter::ChipSeal, "Chip seal"),
                ].into_iter().map(|(value, label)| {
                    view! {
                        <button
                            type="button"
                            class=move || if filter.get() == value { "cond-chip cond-chip-active" } else { "cond-chip" }
                            aria-pressed=move || if filter.get() == value { "true" } else { "false" }
                            on:click=move |_| on_filter_change.run(value)
                        >
                            {move || if value == ConditionsFilter::OnRoutes {
                                let n = on_routes_count.get();
                                if n > 0 {
                                    format!("On routes ({n})")
                                } else {
                                    "On routes".to_string()
                                }
                            } else {
                                label.to_string()
                            }}
                        </button>
                    }
                }).collect_view()}
            </div>

            <div class="conditions-sort-row" role="group" aria-label="Alert sort order">
                <span class="conditions-sort-label">"Sorted by:"</span>
                <button
                    type="button"
                    class=move || if sort_by_nearest.get() { "cond-sort-btn is-active" } else { "cond-sort-btn" }
                    aria-pressed=move || if sort_by_nearest.get() { "true" } else { "false" }
                    title=move || if user_location.get().is_some() {
                        "Sort alerts closest to your location first"
                    } else {
                        "Use your location to sort alerts by proximity"
                    }
                    on:click=move |_| {
                        set_prefer_severity.set(false);
                        if user_location.get().is_none() {
                            on_locate_me.run(());
                        }
                    }
                >
                    <span aria-hidden="true">"📍 "</span>"Nearest"
                </button>
                <button
                    type="button"
                    class=move || if !sort_by_nearest.get() { "cond-sort-btn is-active" } else { "cond-sort-btn" }
                    aria-pressed=move || if !sort_by_nearest.get() { "true" } else { "false" }
                    on:click=move |_| set_prefer_severity.set(true)
                >
                    "Severity & road"
                </button>
            </div>

            {move || match status.get() {
                ConditionsStatus::Error(msg) => {
                    let msg = msg.clone();
                    view! {
                        <div class="conditions-error" role="alert">
                            <p>{format!("Could not load TxDOT conditions: {}", msg)}</p>
                            <button type="button" class="btn-action" on:click=move |_| on_retry.run(())>
                                "Retry"
                            </button>
                        </div>
                    }.into_any()
                }
                _ => {
                    let list = visible_alerts.get();
                    if list.is_empty() {
                        view! {
                            <p class="conditions-empty">
                                {move || match filter.get() {
                                    ConditionsFilter::All => "No active road work or closures in Central Texas right now.",
                                    ConditionsFilter::OnRoutes => "No active road alerts intersect catalog routes right now.",
                                    ConditionsFilter::Closures => "No road closures in Central Texas right now.",
                                    ConditionsFilter::ChipSeal => "No chip seal work reported in Central Texas right now.",
                                }}
                            </p>
                        }.into_any()
                    } else {
                        let total_matching = list.len();
                        let shown: Vec<ConditionAlert> = list.into_iter().take(MAX_LISTED_ALERTS).collect();
                        let cat_opt = catalog.get();
                        view! {
                            <div class="conditions-list">
                                {shown.into_iter().map(|alert| {
                                    let limits = if alert.from.is_empty() && alert.to.is_empty() {
                                        String::new()
                                    } else if alert.to.is_empty() {
                                        alert.from.clone()
                                    } else {
                                        format!("{} → {}", alert.from, alert.to)
                                    };
                                    let coords = alert.lat.zip(alert.lon);
                                    let focus_id = alert.focus_id();
                                    let focus_id_class = focus_id.clone();
                                    let focus_id_aria = focus_id.clone();
                                    let is_clickable = coords.is_some();
                                    let matched_routes: Vec<catalog_model::CatalogSummary> = cat_opt
                                        .as_ref()
                                        .map(|cat| {
                                            matched_route_ids_for_alert(&alert, cat)
                                                .into_iter()
                                                .filter_map(|rid| {
                                                    cat.objects
                                                        .iter()
                                                        .find(|o| o.key.kind == ObjectKind::Route && o.key.id == rid)
                                                        .cloned()
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    view! {
                                        <article
                                            class=move || {
                                                let active = active_alert_id.get().as_deref() == Some(focus_id_class.as_str());
                                                match (is_clickable, active) {
                                                    (true, true) => "condition-card is-clickable is-active",
                                                    (true, false) => "condition-card is-clickable",
                                                    (false, true) => "condition-card is-active",
                                                    (false, false) => "condition-card",
                                                }
                                            }
                                            aria-current=move || {
                                                if active_alert_id.get().as_deref() == Some(focus_id_aria.as_str()) {
                                                    Some("true")
                                                } else {
                                                    None
                                                }
                                            }
                                        >
                                            <header class="condition-card-head">
                                                <span class=alert.badge_class()>{alert.badge_label()}</span>
                                                <strong class="condition-road">{alert.road.clone()}</strong>
                                                {coords.map(|(lat, lon)| {
                                                    let fid = focus_id.clone();
                                                    let aria_label = format!("View {} on map", alert.road);
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="condition-view-cue"
                                                            aria-label=aria_label
                                                            on:click=move |_| {
                                                                on_focus_alert.run(FocusAlertRequest {
                                                                    id: Some(fid.clone()),
                                                                    lat,
                                                                    lon,
                                                                });
                                                            }
                                                        >
                                                            "View on map →"
                                                        </button>
                                                    }
                                                })}
                                            </header>
                                            {user_location
                                                .get()
                                                .and_then(|loc| alert_distance_to_user_mi(&alert, &loc))
                                                .map(|dist| {
                                                    view! {
                                                        <div class="condition-distance-row">
                                                            <span
                                                                class="badge-proximity condition-distance-badge"
                                                                title="Distance from your location"
                                                            >
                                                                {format!("📍 {:.1} mi away", dist)}
                                                            </span>
                                                        </div>
                                                    }
                                                })}
                                            {(!limits.is_empty()).then(|| view! {
                                                <p class="condition-limits">{limits}</p>
                                            })}
                                            {(!alert.desc.is_empty()).then(|| view! {
                                                <p class="condition-desc">{alert.desc.clone()}</p>
                                            })}
                                            {alert.detour.then(|| view! {
                                                <p class="condition-detour">"Detour in place"</p>
                                            })}
                                            {(!matched_routes.is_empty()).then(|| view! {
                                                <div class="condition-routes">
                                                    <span class="condition-routes-label">"Affects routes:"</span>
                                                    {matched_routes.into_iter().map(|route| {
                                                        let route_key = route.key.clone();
                                                        let color = route.color.clone().unwrap_or_else(|| "#2563eb".to_string());
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="condition-route-chip"
                                                                on:click=move |ev: web_sys::MouseEvent| {
                                                                    ev.stop_propagation();
                                                                    on_select_route.run(route_key.clone());
                                                                }
                                                            >
                                                                <span
                                                                    class="condition-route-dot"
                                                                    style=format!("background-color: {color};")
                                                                    aria-hidden="true"
                                                                ></span>
                                                                <span>{route.title.clone()}</span>
                                                            </button>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            })}
                                            {
                                                let source_label = alert.display_source_label().to_string();
                                                let safe_url = alert.display_source_url().map(str::to_string);
                                                let dates_text = alert.display_dates_suffix();
                                                view! {
                                                    <p class="condition-meta">
                                                        "Source: "
                                                        {match safe_url {
                                                            Some(url) => view! {
                                                                <a
                                                                    href=url
                                                                    target="_blank"
                                                                    rel="noopener noreferrer"
                                                                    on:click=move |ev: web_sys::MouseEvent| ev.stop_propagation()
                                                                    on:keydown=move |ev: web_sys::KeyboardEvent| ev.stop_propagation()
                                                                >
                                                                    {source_label}
                                                                </a>
                                                            }.into_any(),
                                                            None => view! { <span>{source_label}</span> }.into_any(),
                                                        }}
                                                        {(!dates_text.is_empty()).then(|| view! {
                                                            <span>{dates_text}</span>
                                                        })}
                                                    </p>
                                                }
                                            }
                                        </article>
                                    }
                                }).collect_view()}
                                {(total_matching > MAX_LISTED_ALERTS).then(|| view! {
                                    <p class="conditions-more">
                                        {format!("…and {} more on the map.", total_matching - MAX_LISTED_ALERTS)}
                                    </p>
                                })}
                            </div>
                        }.into_any()
                    }
                }
            }}

            <label class="checkbox-label conditions-toggle-row" for=toggle_id.clone()>
                <input
                    id=toggle_id.clone()
                    type="checkbox"
                    class="checkbox-conditions"
                    prop:checked=move || overlay_visible.get()
                    on:change=move |ev| {
                        let target: web_sys::HtmlInputElement = event_target(&ev);
                        on_overlay_toggle.run(target.checked());
                    }
                />
                <span>"Show on map"</span>
            </label>

            <div class="conditions-sources">
                <h3 class="conditions-sources-heading">"Sources"</h3>
                {[
                    ("State & Regional", STATE_CONDITION_SOURCES),
                    ("Hill Country Counties", COUNTY_CONDITION_SOURCES),
                ].into_iter().map(|(group_title, entries)| {
                    view! {
                        <h4 class="conditions-sources-subheading">{group_title}</h4>
                        <ul class="conditions-sources-list">
                            {entries.iter().map(|src| {
                                view! {
                                    <li>
                                        <div class="conditions-source-info">
                                            <span class="conditions-source-name">{src.name}</span>
                                            <span class="conditions-source-note">{src.note}</span>
                                        </div>
                                        <div class="conditions-source-links">
                                            {src.links.iter().map(|link| {
                                                view! {
                                                    <a href=link.url target="_blank" rel="noopener noreferrer">{link.label}</a>
                                                }
                                            }).collect_view()}
                                        </div>
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    }
                }).collect_view()}
                <p class="conditions-attribution">
                    "State roads (US, TX/SH, FM, RM, RR) update live from TxDOT DriveTexas every 15 minutes. County road closures are curated from verified county Road & Bridge and Emergency Management channels; several rural counties publish closures only during storms or by phone."
                </p>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog_model::ObjectKey;

    fn base_alert() -> ConditionAlert {
        ConditionAlert {
            id: None,
            road: "RM 336".to_string(),
            kind: "C".to_string(),
            seal: true,
            from: "Leakey".to_string(),
            to: "PR 41".to_string(),
            desc: "Chip seal".to_string(),
            detour: false,
            lat: Some(29.73),
            lon: Some(-99.75),
            route_ids: vec![],
            source: None,
            verified_on: None,
            valid_until: None,
            source_label: None,
            source_url: None,
        }
    }

    fn route_summary(
        id: &str,
        title: &str,
        bounds: Bounds,
        search_text: &str,
    ) -> catalog_model::CatalogSummary {
        catalog_model::CatalogSummary {
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: id.to_string(),
            },
            title: title.to_string(),
            summary: String::new(),
            tags: Vec::new(),
            search_text: search_text.to_string(),
            bounds,
            point: None,
            category: Some("Twisties & Canyons".to_string()),
            color: Some("#ef4444".to_string()),
            distance_mi: Some(50.0),
            curviness: None,
            elevation: None,
            safety: None,
            place_category: None,
            address: None,
            route_type: None,
            start_label: None,
            page_url: format!("/routes/{id}/"),
            detail_url: format!("/data/routes/{id}.json"),
            overview_url: None,
            geometry_url: None,
        }
    }

    #[test]
    fn focus_id_uses_id_or_deterministic_fallback() {
        let mut alert = base_alert();
        assert_eq!(alert.focus_id(), "RM 336|C|Leakey|PR 41");
        alert.id = Some("  alert-123  ".to_string());
        assert_eq!(alert.focus_id(), "alert-123");
    }

    #[test]
    fn road_name_matches_text_respects_boundaries_and_spacing() {
        assert!(road_name_matches_text(
            "RM 336",
            "TX-39 -> RM 336 -> RM 337"
        ));
        assert!(road_name_matches_text("RM 336", "RM-336 north switchbacks"));
        assert!(road_name_matches_text("FM1431", "FM 1431 via Jonestown"));
        assert!(road_name_matches_text("FM 1431", "FM1431 closure"));
        assert!(!road_name_matches_text("FM 14", "FM 1431 via Jonestown"));
        assert!(!road_name_matches_text(
            "Texas highway",
            "Texas highway loop"
        ));
        assert!(!road_name_matches_text("", "FM 1431"));
    }

    #[test]
    fn matched_route_ids_and_summary_respect_bounds_and_curated_isolation() {
        let catalog = CatalogIndex {
            schema_version: 1,
            objects: vec![
                route_summary(
                    "twisted-sisters",
                    "The Three Twisted Sisters",
                    [-99.9, 29.6, -99.5, 29.9],
                    "the three twisted sisters rm 335 rm 336 rm 337",
                ),
                route_summary(
                    "far-away-fm1431",
                    "Lime Creek Loop",
                    [-98.1, 30.4, -97.8, 30.6],
                    "lime creek loop fm 1431",
                ),
            ],
        };

        let explicit = ConditionAlert {
            route_ids: vec![
                "twisted-sisters".to_string(),
                "twisted-sisters".to_string(),
                "missing-route".to_string(),
            ],
            ..base_alert()
        };
        assert_eq!(
            matched_route_ids_for_alert(&explicit, &catalog),
            vec!["twisted-sisters".to_string()]
        );

        // Fallback road+bounds match
        let fallback_txdot = base_alert();
        assert_eq!(
            matched_route_ids_for_alert(&fallback_txdot, &catalog),
            vec!["twisted-sisters".to_string()]
        );

        // Same road name outside route bounds does not match
        let out_of_bounds = ConditionAlert {
            lat: Some(31.5),
            lon: Some(-97.0),
            ..base_alert()
        };
        assert!(matched_route_ids_for_alert(&out_of_bounds, &catalog).is_empty());

        // Curated advisory with empty route_ids stays off-route
        let curated_off_route = ConditionAlert {
            source: Some("curated".to_string()),
            ..base_alert()
        };
        assert!(matched_route_ids_for_alert(&curated_off_route, &catalog).is_empty());

        let closure = ConditionAlert {
            road: "FM1431".to_string(),
            kind: "Z".to_string(),
            seal: false,
            lat: Some(30.48),
            lon: Some(-97.92),
            ..base_alert()
        };
        let summary = route_alert_summary_map(&[explicit, fallback_txdot, closure], &catalog);
        assert_eq!(summary.get("twisted-sisters"), Some(&(2, false)));
        assert_eq!(summary.get("far-away-fm1431"), Some(&(1, true)));
    }

    #[test]
    fn matching_alerts_for_route_sorts_by_priority_and_filters_on_routes() {
        let a_work = ConditionAlert {
            road: "RM 336".to_string(),
            kind: "C".to_string(),
            seal: false,
            lat: Some(29.73),
            lon: Some(-99.75),
            ..base_alert()
        };
        let a_closed = ConditionAlert {
            road: "RM 335".to_string(),
            kind: "Z".to_string(),
            seal: false,
            route_ids: vec!["twisted-sisters".to_string()],
            ..base_alert()
        };
        let a_curated_off = ConditionAlert {
            road: "RM 336".to_string(),
            source: Some("curated".to_string()),
            ..base_alert()
        };
        let matched = matching_alerts_for_route(
            &[a_work, a_closed, a_curated_off],
            "twisted-sisters",
            Some("RM 335 -> RM 336"),
            "Twisted Sisters",
            Some([-99.9, 29.6, -99.5, 29.9]),
        );
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].kind, "Z");
        assert_eq!(matched[1].road, "RM 336");
        assert!(matched[0].matches_filter(ConditionsFilter::OnRoutes));
        assert_eq!(ConditionsFilter::OnRoutes.as_str(), "routes");
    }

    #[test]
    fn txdot_alert_defaults_to_drivetexas_source() {
        let alert = base_alert();
        assert!(!alert.is_curated());
        assert_eq!(alert.display_source_label(), TXDOT_SOURCE_LABEL);
        assert_eq!(alert.display_source_url(), Some(TXDOT_SOURCE_URL));
        assert_eq!(alert.display_dates_suffix(), "");
    }

    #[test]
    fn curated_alert_uses_label_https_url_and_verified_dates() {
        let mut alert = base_alert();
        alert.source = Some("curated".to_string());
        alert.source_label = Some("Gillespie County Road Dept".to_string());
        alert.source_url = Some("https://www.gillespiecounty.org/".to_string());
        alert.verified_on = Some("2026-12-16".to_string());
        alert.valid_until = Some("2099-12-31".to_string());

        assert!(alert.is_curated());
        assert_eq!(alert.display_source_label(), "Gillespie County Road Dept");
        assert_eq!(
            alert.display_source_url(),
            Some("https://www.gillespiecounty.org/")
        );
        assert_eq!(
            alert.display_dates_suffix(),
            " · Verified 2026-12-16 · valid thru 2099-12-31"
        );
    }

    #[test]
    fn curated_alert_drops_non_https_urls() {
        let mut alert = base_alert();
        alert.source = Some("curated".to_string());
        alert.source_label = Some("County Notice".to_string());
        alert.verified_on = Some("2026-12-16".to_string());

        for bad in [
            "http://example.com",
            "javascript:alert(1)",
            "data:text/html",
        ] {
            alert.source_url = Some(bad.to_string());
            assert_eq!(alert.display_source_url(), None);
        }
        assert_eq!(alert.display_dates_suffix(), " · Verified 2026-12-16");
    }

    #[test]
    fn condition_sources_cover_state_and_all_eleven_counties_with_https_links() {
        assert!(!STATE_CONDITION_SOURCES.is_empty());
        assert_eq!(COUNTY_CONDITION_SOURCES.len(), 11);

        for src in STATE_CONDITION_SOURCES
            .iter()
            .chain(COUNTY_CONDITION_SOURCES.iter())
        {
            assert!(!src.name.trim().is_empty());
            assert!(!src.note.trim().is_empty());
            assert!(
                !src.links.is_empty(),
                "source {} should have at least one link",
                src.name
            );
            for link in src.links {
                assert!(!link.label.trim().is_empty());
                assert!(
                    link.url.starts_with("https://"),
                    "source {} link {} must use https://",
                    src.name,
                    link.url
                );
            }
        }

        let county_names: Vec<&str> = COUNTY_CONDITION_SOURCES.iter().map(|c| c.name).collect();
        for expected in [
            "Williamson County",
            "Kerr County",
            "Gillespie County",
            "Llano County",
            "Burnet County",
            "Blanco County",
            "Bandera County",
            "Medina County",
            "Kimble County",
            "Real County",
            "Mason County",
        ] {
            assert!(
                county_names.contains(&expected),
                "missing county source {expected}"
            );
        }
    }

    #[test]
    fn alert_distance_to_user_mi_computes_haversine_or_none() {
        let mut alert = base_alert();
        alert.lat = Some(30.62271);
        alert.lon = Some(-97.84015);
        // Same point -> ~0 mi
        let same = alert_distance_to_user_mi(&alert, &[-97.84015, 30.62271]).unwrap();
        assert!(same < 0.01);

        // Central Austin (~25 mi away)
        let austin = alert_distance_to_user_mi(&alert, &[-97.7431, 30.2672]).unwrap();
        assert!(austin > 20.0 && austin < 30.0);

        // Missing coordinates -> None
        alert.lat = None;
        assert_eq!(
            alert_distance_to_user_mi(&alert, &[-97.84015, 30.62271]),
            None
        );
    }

    #[test]
    fn sort_alerts_uses_severity_and_natural_road_order_without_location() {
        let mut work_fm1431 = base_alert();
        work_fm1431.road = "FM 1431".to_string();
        work_fm1431.seal = false;

        let mut work_fm969 = base_alert();
        work_fm969.road = "FM 969".to_string();
        work_fm969.seal = false;

        let mut work_cr267 = base_alert();
        work_cr267.road = "CR 267".to_string();
        work_cr267.seal = false;

        let mut closed_ehlers = base_alert();
        closed_ehlers.road = "Ehlers Bridge".to_string();
        closed_ehlers.kind = "Z".to_string();
        closed_ehlers.seal = false;

        let mut list = vec![work_fm1431, work_cr267, work_fm969, closed_ehlers];
        sort_alerts(&mut list, None, false);

        let ordered: Vec<&str> = list.iter().map(|a| a.road.as_str()).collect();
        assert_eq!(
            ordered,
            vec!["Ehlers Bridge", "CR 267", "FM 969", "FM 1431"]
        );
    }

    #[test]
    fn sort_alerts_sorts_nearest_first_and_can_switch_back_to_severity() {
        let mut closed_far = base_alert();
        closed_far.id = Some("kerr-cade".to_string());
        closed_far.road = "Cade Loop Bridge".to_string();
        closed_far.kind = "Z".to_string();
        closed_far.seal = false;
        closed_far.lat = Some(30.0703);
        closed_far.lon = Some(-99.25431);

        let mut work_mid = base_alert();
        work_mid.id = Some("austin-work".to_string());
        work_mid.road = "I-35".to_string();
        work_mid.kind = "C".to_string();
        work_mid.seal = false;
        work_mid.lat = Some(30.2672);
        work_mid.lon = Some(-97.7431);

        let mut work_near = base_alert();
        work_near.id = Some("leander-cr267".to_string());
        work_near.road = "CR 267".to_string();
        work_near.kind = "C".to_string();
        work_near.seal = false;
        work_near.lat = Some(30.62271);
        work_near.lon = Some(-97.84015);

        let mut no_coords = base_alert();
        no_coords.id = Some("no-coords".to_string());
        no_coords.road = "RM 12".to_string();
        no_coords.kind = "Z".to_string();
        no_coords.seal = false;
        no_coords.lat = None;
        no_coords.lon = None;

        let user_loc = Some([-97.84015, 30.62271]);
        let mut list = vec![no_coords, closed_far, work_mid, work_near];

        sort_alerts(&mut list, user_loc, false);
        let nearest_order: Vec<&str> = list.iter().map(|a| a.road.as_str()).collect();
        assert_eq!(
            nearest_order,
            vec!["CR 267", "I-35", "Cade Loop Bridge", "RM 12"]
        );

        sort_alerts(&mut list, user_loc, true);
        let severity_order: Vec<&str> = list.iter().map(|a| a.road.as_str()).collect();
        assert_eq!(
            severity_order,
            vec!["Cade Loop Bridge", "RM 12", "CR 267", "I-35"]
        );
    }
}
