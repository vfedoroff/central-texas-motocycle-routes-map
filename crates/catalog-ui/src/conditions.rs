//! Live road conditions (TxDOT DriveTexas) panel.
//!
//! Data is fetched by the Leaflet adapter from the public TxDOT ArcGIS
//! service and pushed into the app through the `onConditionsUpdate` map
//! config callback. This module owns the shared types and the panel UI.

use serde::Deserialize;

use crate::state::ConditionsFilter;

/// One road-condition segment, normalized by the map adapter.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConditionAlert {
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

impl ConditionAlert {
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
            ConditionsFilter::All => true,
            ConditionsFilter::Closures => self.kind == "Z",
            ConditionsFilter::ChipSeal => self.seal,
        }
    }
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
use leptos::prelude::*;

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
    #[prop(default = Callback::new(|_| {}))] on_focus_alert: Callback<(f64, f64)>,
    #[prop(default = "desktop")] id_prefix: &'static str,
) -> impl IntoView {
    let toggle_id = format!("{}-conditions-toggle", id_prefix);

    let visible_alerts = Signal::derive(move || {
        let mut list: Vec<ConditionAlert> = alerts
            .get()
            .into_iter()
            .filter(|a| a.matches_filter(filter.get()))
            .collect();
        list.sort_by_key(|a| a.priority());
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
            </div>

            <div class="conditions-filters" role="group" aria-label="Condition filters">
                {[
                    (ConditionsFilter::All, "All"),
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
                            {label}
                        </button>
                    }
                }).collect_view()}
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
                                    ConditionsFilter::Closures => "No road closures in Central Texas right now.",
                                    ConditionsFilter::ChipSeal => "No chip seal work reported in Central Texas right now.",
                                }}
                            </p>
                        }.into_any()
                    } else {
                        let total_matching = list.len();
                        let shown: Vec<ConditionAlert> = list.into_iter().take(MAX_LISTED_ALERTS).collect();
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
                                    let card_class = if coords.is_some() {
                                        "condition-card is-clickable"
                                    } else {
                                        "condition-card"
                                    };
                                    view! {
                                        <article
                                            class=card_class
                                            tabindex=if coords.is_some() { Some("0") } else { None }
                                            role=if coords.is_some() { Some("button") } else { None }
                                            on:click=move |_| {
                                                if let Some((lat, lon)) = coords {
                                                    on_focus_alert.run((lat, lon));
                                                }
                                            }
                                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                                if let Some((lat, lon)) = coords {
                                                    if ev.key() == "Enter" || ev.key() == " " {
                                                        ev.prevent_default();
                                                        on_focus_alert.run((lat, lon));
                                                    }
                                                }
                                            }
                                        >
                                            <header class="condition-card-head">
                                                <span class=alert.badge_class()>{alert.badge_label()}</span>
                                                <strong class="condition-road">{alert.road.clone()}</strong>
                                                {coords.map(|_| view! {
                                                    <span class="condition-view-cue">"View on map →"</span>
                                                })}
                                            </header>
                                            {(!limits.is_empty()).then(|| view! {
                                                <p class="condition-limits">{limits}</p>
                                            })}
                                            {(!alert.desc.is_empty()).then(|| view! {
                                                <p class="condition-desc">{alert.desc.clone()}</p>
                                            })}
                                            {alert.detour.then(|| view! {
                                                <p class="condition-detour">"Detour in place"</p>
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
                <ul class="conditions-sources-list">
                    <li>
                        <span>"DriveTexas — TxDOT"</span>
                        <a href="https://drivetexas.org" target="_blank" rel="noopener noreferrer">"Open ↗"</a>
                    </li>
                    <li>
                        <span>"TxDOT Project Tracker"</span>
                        <a href="https://www.txdot.gov/projects/project-tracker.html" target="_blank" rel="noopener noreferrer">"Open ↗"</a>
                    </li>
                    <li>
                        <span>"Williamson County"</span>
                        <a href="https://www.wilco.org" target="_blank" rel="noopener noreferrer">"Open ↗"</a>
                    </li>
                    <li>
                        <span>"Austin Mobility"</span>
                        <a href="https://www.austintexas.gov/mobility" target="_blank" rel="noopener noreferrer">"Open ↗"</a>
                    </li>
                </ul>
                <p class="conditions-attribution">
                    "Road condition data: TxDOT DriveTexas (drivetexas.org), updated every 15 minutes. Conditions cover TxDOT-maintained roads; county and city streets may not appear."
                </p>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_alert() -> ConditionAlert {
        ConditionAlert {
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
}
