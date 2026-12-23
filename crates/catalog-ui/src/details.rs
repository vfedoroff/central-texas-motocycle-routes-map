use catalog_model::{NavigationMode, ObjectDetail, ObjectKey, ObjectKind, RouteType};
use leptos::prelude::*;
use web_sys::wasm_bindgen::JsCast;

#[component]
pub fn DetailView(
    detail: Signal<Option<ObjectDetail>>,
    loading: Signal<bool>,
    error: Signal<Option<String>>,
    return_route_key: Signal<Option<ObjectKey>>,
    on_back_to_results: Callback<()>,
    on_back_to_route: Callback<()>,
    on_select_place: Callback<ObjectKey>,
    on_retry: Callback<()>,
    is_saved: Signal<bool>,
    on_toggle_save: Callback<()>,
    #[prop(default = Signal::derive(Vec::new))] conditions_alerts: Signal<
        Vec<crate::conditions::ConditionAlert>,
    >,
    #[prop(default = Signal::derive(Vec::new))] posts: Signal<Vec<catalog_model::BlogPostSummary>>,
    #[prop(default = Callback::new(|_| {}))] on_focus_alert: Callback<
        crate::conditions::FocusAlertRequest,
    >,
) -> impl IntoView {
    Effect::new(move |_| {
        // Move keyboard focus to primary back button when detail view opens
        gloo_timers::callback::Timeout::new(40, move || {
            if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                if let Ok(nodes) =
                    doc.query_selector_all(".btn-back-to-results, .btn-back-to-route")
                {
                    let mut fallback = None;
                    for i in 0..nodes.length() {
                        if let Some(node) = nodes.item(i) {
                            if let Ok(el) = node.dyn_into::<web_sys::HtmlElement>() {
                                if el.offset_parent().is_some() || el.client_width() > 0 {
                                    let _ = el.focus();
                                    return;
                                }
                                if fallback.is_none() {
                                    fallback = Some(el);
                                }
                            }
                        }
                    }
                    if let Some(el) = fallback {
                        let _ = el.focus();
                    }
                }
            }
        })
        .forget();
    });

    let (copy_status, set_copy_status) = signal(Option::<String>::None);
    let (show_manual_copy, set_show_manual_copy) = signal(false);
    let (manual_url, set_manual_url) = signal(String::new());

    // Reset share status when switching to a different route or place
    Effect::new(move |_| {
        let _ = detail.get().map(|d| d.key);
        set_copy_status.set(None);
        set_show_manual_copy.set(false);
    });

    let on_copy_route_link = move |route_id: String, title: String| {
        set_copy_status.set(None);
        let mut deep_url = String::new();
        if let Some(win) = web_sys::window() {
            if let Ok(origin) = win.location().origin() {
                deep_url = format!("{}/routes/{}/", origin.trim_end_matches('/'), route_id);
            }
        }
        if deep_url.is_empty() {
            deep_url = format!("/routes/{}/", route_id);
        }

        let url_to_copy = deep_url.clone();
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(win) = web_sys::window() {
                let nav = win.navigator();
                if let Ok(value) =
                    js_sys::Reflect::get(nav.as_ref(), &wasm_bindgen::JsValue::from_str("share"))
                {
                    if let Some(share) = value.dyn_ref::<js_sys::Function>() {
                        let data = js_sys::Object::new();
                        let _ = js_sys::Reflect::set(&data, &"title".into(), &title.into());
                        let _ =
                            js_sys::Reflect::set(&data, &"url".into(), &url_to_copy.clone().into());
                        if let Ok(result) = share.call1(nav.as_ref(), &data) {
                            let promise = js_sys::Promise::resolve(&result);
                            wasm_bindgen_futures::spawn_local(async move {
                                if let Err(err) =
                                    wasm_bindgen_futures::JsFuture::from(promise).await
                                {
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
                                                set_copy_status
                                                    .set(Some("Link copied".to_string()));
                                                set_show_manual_copy.set(false);
                                            }
                                            Err(_) => {
                                                set_show_manual_copy.set(true);
                                                set_manual_url.set(url_to_copy);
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
                            set_copy_status.set(Some("Link copied".to_string()));
                            set_show_manual_copy.set(false);
                        }
                        Err(_) => {
                            set_show_manual_copy.set(true);
                            set_manual_url.set(url_for_fallback);
                        }
                    }
                });
            } else {
                set_show_manual_copy.set(true);
                set_manual_url.set(url_to_copy);
            }
        }
    };

    view! {
        <article class="detail-view">
            <header class="detail-nav-header">
                {move || {
                    if return_route_key.get().is_some() {
                        view! {
                            <button
                                type="button"
                                class="btn-back-to-route"
                                on:click=move |_| on_back_to_route.run(())
                            >
                                "← Back to route"
                            </button>
                        }.into_any()
                    } else {
                        view! {
                            <button
                                type="button"
                                class="btn-back-to-results"
                                on:click=move |_| on_back_to_results.run(())
                            >
                                "← Back to results"
                            </button>
                        }.into_any()
                    }
                }}
                {move || {
                    let has_valid_object = detail.get().is_some();
                    let currently_saved = is_saved.get();
                    if has_valid_object || currently_saved {
                        let item_title = detail.get().map(|d| d.title.clone()).unwrap_or_else(|| "object".to_string());
                        view! {
                            <button
                                type="button"
                                class=move || if is_saved.get() { "btn-detail-save is-saved" } else { "btn-detail-save" }
                                aria-label={
                                    let title = item_title.clone();
                                    move || if is_saved.get() {
                                        format!("Remove {} from saved", title)
                                    } else {
                                        format!("Save {}", title)
                                    }
                                }
                                on:click=move |_| on_toggle_save.run(())
                            >
                                {move || if is_saved.get() { "★ Saved" } else { "☆ Save" }}
                            </button>
                        }.into_any()
                    } else {
                        view! { <span class="detail-header-spacer"></span> }.into_any()
                    }
                }}
            </header>

            {move || {
                if loading.get() {
                    view! {
                        <div class="detail-loading" role="status">
                            <span class="loading-spinner"></span>
                            <span>"Loading details..."</span>
                        </div>
                    }.into_any()
                } else if let Some(err_msg) = error.get() {
                    let is_not_found = err_msg == "Object not found";
                    view! {
                        <div class="detail-error" role="alert">
                            <p class="detail-error-message">{err_msg}</p>
                            {if !is_not_found {
                                view! {
                                    <button
                                        type="button"
                                        class="btn-retry-detail"
                                        on:click=move |_| on_retry.run(())
                                    >
                                        "Retry"
                                    </button>
                                }.into_any()
                            } else {
                                view! {
                                    <button
                                        type="button"
                                        class="btn-retry-detail"
                                        on:click=move |_| on_back_to_results.run(())
                                    >
                                        "Back to results"
                                    </button>
                                }.into_any()
                            }}
                        </div>
                    }.into_any()
                } else if let Some(d) = detail.get() {
                    let page_url = match d.key.kind {
                        ObjectKind::Route => format!("/routes/{}/", d.key.id),
                        ObjectKind::Road => format!("/roads/{}/", d.key.id),
                        ObjectKind::Place => format!("/places/{}/", d.key.id),
                    };

                    view! {
                        <div class="detail-content">
                            <div class="detail-header-info">
                                <h2 class="detail-title">{d.title.clone()}</h2>

                                {d.category.as_ref().map(|cat| {
                                    let col = d.color.clone().unwrap_or_else(|| "#3b82f6".to_string());
                                    let badge_col = match cat.as_str() {
                                        "Twisties & Canyons" => "#b91c1c",
                                        "Lakes & Rivers" => "#1d4ed8",
                                        "German Towns & Culture" => "#7e22ce",
                                        "Plains & Ranchlands" => "#15803d",
                                        _ => col.as_str(),
                                    };
                                    view! {
                                        <span class="detail-category-badge" style=format!("background-color: {};", badge_col)>
                                            {cat.clone()}
                                        </span>
                                    }
                                })}

                                {d.place_category.as_ref().map(|pcat| {
                                    view! {
                                        <span class="detail-place-category-badge">
                                            {format!("{:?}", pcat)}
                                        </span>
                                    }
                                })}

                                <p class="detail-summary">{d.summary.clone()}</p>
                                {d.address.as_ref().filter(|a| !a.trim().is_empty()).map(|addr| {
                                    view! {
                                        <p class="detail-address"><strong>"Address: "</strong>{addr.clone()}</p>
                                    }
                                })}
                                <div class="detail-share-actions">
                                {if d.key.kind == ObjectKind::Route {
                                    let rid = d.key.id.clone();
                                    let share_title = d.title.clone();
                                    let on_copy = on_copy_route_link.clone();
                                    let primary_maps = d.navigation_links.first().cloned();
                                    let gpx_opt = d.gpx_url.clone();
                                    let maps_rid = rid.clone();
                                    let gpx_rid = rid.clone();
                                    view! {
                                        <div class="detail-primary-actions">
                                            {primary_maps.map(|lnk| {
                                                let label = if lnk.mode == NavigationMode::Start {
                                                    "Directions to start ↗".to_string()
                                                } else {
                                                    "Open in Google Maps ↗".to_string()
                                                };
                                                view! {
                                                    <a
                                                        href=lnk.url
                                                        target="_blank"
                                                        rel="noopener"
                                                        class="detail-link detail-primary-maps"
                                                        on:click=move |_| {
                                                            #[cfg(target_arch = "wasm32")]
                                                            crate::analytics::track_maps_click("route", &maps_rid);
                                                        }
                                                    >
                                                        {label}
                                                    </a>
                                                }
                                            })}
                                            {gpx_opt.map(|gpx| {
                                                view! {
                                                    <a
                                                        href=gpx
                                                        download
                                                        class="detail-link detail-gpx-download detail-primary-gpx"
                                                        on:click=move |_| {
                                                            #[cfg(target_arch = "wasm32")]
                                                            crate::analytics::track_gpx_download(&gpx_rid);
                                                        }
                                                    >
                                                        "⬇ Download GPX"
                                                    </a>
                                                }
                                            })}
                                            <button
                                                type="button"
                                                class="detail-link btn-copy-route-link"
                                                on:click=move |_| on_copy(rid.clone(), share_title.clone())
                                            >
                                                "Share ride"
                                            </button>
                                        </div>
                                    }.into_any()
                                } else {
                                    ().into_any()
                                }}

                                <div class="share-status" role="status" aria-live="polite">
                                    {move || copy_status.get().unwrap_or_default()}
                                </div>

                                {move || if show_manual_copy.get() {
                                    view! {
                                        <div class="manual-copy-container">
                                            <label for="manual-copy-input" class="manual-copy-label">"Copy this link manually:"</label>
                                            <input
                                                id="manual-copy-input"
                                                type="text"
                                                readonly
                                                class="input-manual-copy"
                                                prop:value=move || manual_url.get()
                                                on:focus=move |ev| {
                                                    if let Ok(input) = event_target::<web_sys::HtmlInputElement>(&ev).dyn_into::<web_sys::HtmlInputElement>() {
                                                        input.select();
                                                    }
                                                }
                                            />
                                        </div>
                                    }.into_any()
                                } else {
                                    ().into_any()
                                }}
                                </div>
                            </div>

                            // Route stats grid
                            {(d.distance_mi.is_some() || d.route_type.is_some() || d.start_label.is_some()).then(|| {
                                view! {
                                    <div class="detail-stats-grid">
                                        {d.distance_mi.map(|dist| {
                                            view! {
                                                <div class="detail-stat detail-distance">
                                                    <strong>"Distance: "</strong>
                                                    <span>{format!("{:.1} mi", dist)}</span>
                                                </div>
                                            }
                                        })}

                                        {d.route_type.as_ref().map(|rtype| {
                                            let rtype_label = match rtype {
                                                RouteType::Loop => "Loop",
                                                RouteType::Corridor => "Corridor",
                                            };
                                            view! {
                                                <div class="detail-stat detail-route-type">
                                                    <strong>"Route type: "</strong>
                                                    <span>{rtype_label}</span>
                                                </div>
                                            }
                                        })}

                                        {d.start_label.as_ref().map(|start| {
                                            view! {
                                                <div class="detail-stat detail-start">
                                                    <strong>"Starts at: "</strong>
                                                    <span>{start.clone()}</span>
                                                </div>
                                            }
                                        })}
                                    </div>
                                }
                            })}

                            // Curviness / Ride Profile card
                            {d.curviness.as_ref().map(|c| {
                                let level_cls = format!("badge-curviness is-{}", c.level.slug());
                                let level_label = c.level.label();
                                let total = c.total_turns.max(1) as f64;
                                let swp_pct = (c.sweepers as f64 / total * 100.0).round();
                                let med_pct = (c.medium_turns as f64 / total * 100.0).round();
                                let tgt_pct = (100.0 - swp_pct - med_pct).max(0.0);
                                let hairpins = c.hairpins;
                                view! {
                                    <section class="detail-curviness-card" aria-label="Ride profile">
                                        <div class="detail-curviness-header">
                                            <span class="detail-curviness-title">"Ride Profile"</span>
                                            <span class=level_cls>{level_label}</span>
                                        </div>
                                        <div class="detail-curviness-grid">
                                            <div class="detail-curviness-metric">
                                                <strong>"Turns"</strong>
                                                <span>{format!("{} ({:.1}/mi)", c.total_turns, c.turns_per_mile)}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Peak 5 mi"</strong>
                                                <span>{format!("{:.1} turns/mi", c.peak_5mi_turns_per_mile)}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Twisty road"</strong>
                                                <span>{format!("{:.0}%", c.twisty_pct)}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Longest straight"</strong>
                                                <span>{format!("{:.1} mi", c.longest_straight_mi)}</span>
                                            </div>
                                        </div>
                                        {(c.total_turns > 0).then(|| {
                                            view! {
                                                <div class="curviness-bar" role="img" aria-label=format!(
                                                    "{} sweepers, {} medium turns, {} tight turns",
                                                    c.sweepers, c.medium_turns, c.tight_turns
                                                )>
                                                    {(c.sweepers > 0).then(|| view! {
                                                        <span class="curviness-seg is-sweeper" style=format!("width: {}%;", swp_pct)></span>
                                                    })}
                                                    {(c.medium_turns > 0).then(|| view! {
                                                        <span class="curviness-seg is-medium" style=format!("width: {}%;", med_pct)></span>
                                                    })}
                                                    {(c.tight_turns > 0).then(|| view! {
                                                        <span class="curviness-seg is-tight" style=format!("width: {}%;", tgt_pct)></span>
                                                    })}
                                                </div>
                                                <div class="curviness-legend">
                                                    <span class="curviness-legend-item">
                                                        <span class="curviness-dot is-sweeper" aria-hidden="true"></span>
                                                        {format!("{} sweepers", c.sweepers)}
                                                    </span>
                                                    <span class="curviness-legend-item">
                                                        <span class="curviness-dot is-medium" aria-hidden="true"></span>
                                                        {format!("{} medium", c.medium_turns)}
                                                    </span>
                                                    <span class="curviness-legend-item">
                                                        <span class="curviness-dot is-tight" aria-hidden="true"></span>
                                                        {format!("{} tight", c.tight_turns)}
                                                    </span>
                                                    {(hairpins > 0).then(|| view! {
                                                        <span class="curviness-legend-item is-hairpin">
                                                            {format!("· {} hairpins", hairpins)}
                                                        </span>
                                                    })}
                                                </div>
                                            }
                                        })}
                                    </section>
                                }
                            })}

                            // Elevation profile card
                            {d.elevation.as_ref().map(|elev| {
                                let width = 320.0_f64;
                                let height = 74.0_f64;
                                let pad_x = 4.0_f64;
                                let pad_y = 6.0_f64;
                                let usable_w = width - 2.0 * pad_x;
                                let usable_h = height - 2.0 * pad_y;

                                let max_dist = elev
                                    .profile
                                    .last()
                                    .map(|p| p.distance_mi)
                                    .unwrap_or(1.0)
                                    .max(0.1);
                                let min_e = elev.min_ft as f64;
                                let span_e = ((elev.max_ft - elev.min_ft) as f64).max(50.0);

                                let mut line_d = String::new();
                                let mut area_d = String::new();
                                if elev.profile.len() >= 2 {
                                    for (idx, pt) in elev.profile.iter().enumerate() {
                                        let x = pad_x + (pt.distance_mi / max_dist) * usable_w;
                                        let y = pad_y
                                            + usable_h
                                            - ((pt.elevation_ft as f64 - min_e) / span_e) * usable_h;
                                        if idx == 0 {
                                            line_d.push_str(&format!("M{x:.1},{y:.1}"));
                                            area_d.push_str(&format!(
                                                "M{x:.1},{:.1} L{x:.1},{y:.1}",
                                                height - pad_y
                                            ));
                                        } else {
                                            line_d.push_str(&format!(" L{x:.1},{y:.1}"));
                                            area_d.push_str(&format!(" L{x:.1},{y:.1}"));
                                        }
                                    }
                                    area_d.push_str(&format!(
                                        " L{:.1},{:.1} Z",
                                        pad_x + usable_w,
                                        height - pad_y
                                    ));
                                }

                                let has_chart = !line_d.is_empty();
                                let stroke_color = d.color.clone().unwrap_or_else(|| "#2563eb".to_string());
                                let gain_text = format!("+{} ft ({:.0} ft/mi)", elev.gain_ft, elev.gain_per_mile_ft);
                                let range_text = format!("{}–{} ft", elev.min_ft, elev.max_ft);
                                let grade_text = format!("{:.1}%", elev.max_grade_pct);
                                let relief_text = format!("{} ft", elev.relief_ft);
                                let max_label = format!("{} ft", elev.max_ft);
                                let min_label = format!("{} ft", elev.min_ft);
                                let end_mi_label = format!("{:.0} mi", max_dist);
                                let aria_label = format!(
                                    "Elevation profile: +{} ft gain, range {} to {} ft",
                                    elev.gain_ft, elev.min_ft, elev.max_ft
                                );

                                view! {
                                    <section class="detail-elevation-card" aria-label="Elevation profile">
                                        <div class="detail-curviness-header">
                                            <span class="detail-curviness-title">"Elevation"</span>
                                            <span class="elevation-range-pill">{range_text}</span>
                                        </div>
                                        <div class="detail-curviness-grid">
                                            <div class="detail-curviness-metric">
                                                <strong>"Total gain"</strong>
                                                <span>{gain_text}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Max grade"</strong>
                                                <span>{grade_text}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Net relief"</strong>
                                                <span>{relief_text}</span>
                                            </div>
                                            <div class="detail-curviness-metric">
                                                <strong>"Peak"</strong>
                                                <span>{max_label.clone()}</span>
                                            </div>
                                        </div>
                                        {has_chart.then(|| {
                                            view! {
                                                <div class="elevation-chart-wrap">
                                                    <svg
                                                        class="elevation-chart-svg"
                                                        viewBox="0 0 320 74"
                                                        preserveAspectRatio="none"
                                                        role="img"
                                                        aria-label=aria_label
                                                    >
                                                        <path
                                                            d=area_d
                                                            fill=stroke_color.clone()
                                                            fill-opacity="0.16"
                                                        />
                                                        <path
                                                            d=line_d
                                                            fill="none"
                                                            stroke=stroke_color
                                                            stroke-width="2"
                                                            stroke-linejoin="round"
                                                            stroke-linecap="round"
                                                        />
                                                    </svg>
                                                    <div class="elevation-chart-axis">
                                                        <span>"0 mi"</span>
                                                        <span>{format!("{min_label} – {max_label}")}</span>
                                                        <span>{end_mi_label}</span>
                                                    </div>
                                                </div>
                                            }
                                        })}
                                    </section>
                                }
                            })}

                            // Fuel, Surface & Low-Water Crossings safety card
                            {(d.fuel.is_some()
                                || d.surface.as_ref().is_some_and(|s| s.unpaved_mi >= 0.1)
                                || d.water_crossings.as_ref().is_some_and(|w| w.count > 0)
                                || d.coverage.as_ref().is_some_and(|c| c.no_service_mi >= 0.5 || c.weak_signal_mi >= 1.0))
                            .then(|| {
                                let total_mi = d.distance_mi.unwrap_or(1.0).max(0.1);
                                let fuel_opt = d.fuel.clone();
                                let surface_opt = d.surface.clone();
                                let water_opt = d.water_crossings.clone();
                                let coverage_opt = d.coverage.clone();
                                view! {
                                    <section class="detail-safety-card" aria-label="Fuel and road safety">
                                        {fuel_opt.map(|fuel| {
                                            let gap_cls = if fuel.max_gap_mi >= 90.0 {
                                                "badge-safety is-danger"
                                            } else if fuel.max_gap_mi >= 60.0 {
                                                "badge-safety is-warn"
                                            } else {
                                                "badge-safety is-ok"
                                            };
                                            let gap_label = format!("Max gap: {:.1} mi", fuel.max_gap_mi);
                                            let stops_count_label = if fuel.stop_count == 1 {
                                                "1 fuel stop along route".to_string()
                                            } else {
                                                format!("{} fuel stops along route", fuel.stop_count)
                                            };
                                            let is_wrap = fuel.max_gap_end_mi < fuel.max_gap_start_mi;
                                            let gap_left_pct = (fuel.max_gap_start_mi / total_mi * 100.0).clamp(0.0, 100.0);
                                            let gap_width_pct = if is_wrap {
                                                (100.0 - gap_left_pct).max(2.0)
                                            } else {
                                                ((fuel.max_gap_end_mi - fuel.max_gap_start_mi) / total_mi * 100.0).clamp(2.0, 100.0 - gap_left_pct)
                                            };
                                            let wrap_right_pct = if is_wrap {
                                                (fuel.max_gap_end_mi / total_mi * 100.0).clamp(0.0, 100.0)
                                            } else {
                                                0.0
                                            };
                                            let strip_cls = if fuel.max_gap_mi >= 90.0 {
                                                "fuel-strip-gap is-danger"
                                            } else if fuel.max_gap_mi >= 60.0 {
                                                "fuel-strip-gap is-warn"
                                            } else {
                                                "fuel-strip-gap"
                                            };
                                            let stop_pins: Vec<(f64, String)> = fuel
                                                .stops
                                                .iter()
                                                .map(|s| {
                                                    let pct = (s.mile / total_mi * 100.0).clamp(0.0, 100.0);
                                                    (pct, format!("{} (mi {:.1})", s.name, s.mile))
                                                })
                                                .collect();
                                            let stops_list = fuel.stops.clone();
                                            let updated_on = fuel.updated_on.clone();
                                            view! {
                                                <div class="safety-subsection">
                                                    <div class="detail-curviness-header">
                                                        <span class="detail-curviness-title">"⛽ Fuel"</span>
                                                        <span class=gap_cls>{gap_label}</span>
                                                    </div>
                                                    <div
                                                        class="fuel-strip"
                                                        role="img"
                                                        aria-label=format!(
                                                            "Fuel distribution along {:.0} mile route: {} stops, longest stretch without fuel {:.1} miles",
                                                            total_mi, fuel.stop_count, fuel.max_gap_mi
                                                        )
                                                    >
                                                        <span
                                                            class=strip_cls
                                                            style=format!("left: {gap_left_pct:.1}%; width: {gap_width_pct:.1}%;")
                                                        ></span>
                                                        {(is_wrap && wrap_right_pct > 0.5).then(|| view! {
                                                            <span
                                                                class=strip_cls
                                                                style=format!("left: 0%; width: {wrap_right_pct:.1}%;")
                                                            ></span>
                                                        })}
                                                        {stop_pins.into_iter().map(|(pct, title)| {
                                                            view! {
                                                                <span
                                                                    class="fuel-strip-pin"
                                                                    style=format!("left: {pct:.1}%;")
                                                                    title=title
                                                                ></span>
                                                            }
                                                        }).collect_view()}
                                                    </div>
                                                    <div class="elevation-chart-axis">
                                                        <span>"0 mi"</span>
                                                        <span>{stops_count_label.clone()}</span>
                                                        <span>{format!("{:.0} mi", total_mi)}</span>
                                                    </div>
                                                    {(!stops_list.is_empty()).then(|| {
                                                        view! {
                                                            <details class="fuel-stops-disclosure">
                                                                <summary class="fuel-stops-summary">{format!("View {stops_count_label}")}</summary>
                                                                <ul class="fuel-stops-list">
                                                                    {stops_list.into_iter().map(|s| {
                                                                        let off_txt = if s.off_route_mi >= 0.05 {
                                                                            format!(" · {:.2} mi off route", s.off_route_mi)
                                                                        } else {
                                                                            String::new()
                                                                        };
                                                                        view! {
                                                                            <li class="fuel-stop-item">
                                                                                <div class="fuel-stop-top">
                                                                                    <strong>{s.name}</strong>
                                                                                    <span class="fuel-stop-mile">{format!("mi {:.1}{off_txt}", s.mile)}</span>
                                                                                </div>
                                                                                {s.address.map(|addr| view! {
                                                                                    <div class="fuel-stop-desc">{addr}</div>
                                                                                })}
                                                                                {s.description.map(|desc| view! {
                                                                                    <div class="fuel-stop-desc">{desc}</div>
                                                                                })}
                                                                                {s.note.map(|n| view! {
                                                                                    <div class="fuel-stop-note">{n}</div>
                                                                                })}
                                                                                <div class="fuel-stop-links">
                                                                                    <a href=s.maps_url target="_blank" rel="noopener noreferrer">
                                                                                        "Hours & reviews in Google Maps ↗"
                                                                                    </a>
                                                                                    {s.osm_id.map(|oid| view! {
                                                                                        <span>" · "</span>
                                                                                        <a href=format!("https://www.openstreetmap.org/{oid}") target="_blank" rel="noopener noreferrer">
                                                                                            "OSM ↗"
                                                                                        </a>
                                                                                    })}
                                                                                    {s.place_url.map(|u| view! {
                                                                                        <a href=u>" · Place details"</a>
                                                                                    })}
                                                                                </div>
                                                                            </li>
                                                                        }
                                                                    }).collect_view()}
                                                                </ul>
                                                                <p class="safety-footnote">{format!("OpenStreetMap (ODbL) · checked {updated_on}. Verify hours before riding.")}</p>
                                                            </details>
                                                        }
                                                    })}
                                                </div>
                                            }
                                        })}

                                        {surface_opt.filter(|s| s.unpaved_mi >= 0.1).map(|surf| {
                                            let segs = surf.unpaved_segments.clone();
                                            view! {
                                                <div class="safety-subsection safety-divider">
                                                    <div class="detail-curviness-header">
                                                        <span class="detail-curviness-title">"⚠ Surface"</span>
                                                        <span class="badge-safety is-warn">
                                                            {format!("{:.1} mi unpaved ({:.0}%)", surf.unpaved_mi, surf.unpaved_pct)}
                                                        </span>
                                                    </div>
                                                    {(!segs.is_empty()).then(|| view! {
                                                        <ul class="safety-mini-list">
                                                            {segs.into_iter().map(|seg| {
                                                                let road = seg.road_name.unwrap_or_else(|| "Unpaved section".to_string());
                                                                view! {
                                                                    <li>
                                                                        {format!("mi {:.1}–{:.1} ({:.1} mi): {} — {}", seg.start_mi, seg.end_mi, seg.length_mi, road, seg.surface)}
                                                                    </li>
                                                                }
                                                            }).collect_view()}
                                                        </ul>
                                                    })}
                                                </div>
                                            }
                                        })}

                                        {water_opt.filter(|w| w.count > 0).map(|water| {
                                            let miles: String = water
                                                .crossings
                                                .iter()
                                                .take(8)
                                                .map(|c| format!("mi {:.1}", c.mile))
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            let extra = if water.crossings.len() > 8 {
                                                format!(" +{} more", water.crossings.len() - 8)
                                            } else {
                                                String::new()
                                            };
                                            view! {
                                                <div class="safety-subsection safety-divider">
                                                    <div class="detail-curviness-header">
                                                        <span class="detail-curviness-title">"💧 Low-Water Crossings"</span>
                                                        <span class="badge-safety is-water">
                                                            {format!("{} crossing{}", water.count, if water.count == 1 { "" } else { "s" })}
                                                        </span>
                                                    </div>
                                                    <p class="safety-water-note">
                                                        {format!("Mapped at {miles}{extra}. Use caution or check Conditions after heavy rain.")}
                                                    </p>
                                                </div>
                                            }
                                        })}

                                        {coverage_opt.filter(|c| c.no_service_mi >= 0.5 || c.weak_signal_mi >= 1.0).map(|cov| {
                                            let badge_cls = if cov.no_service_mi >= 5.0 {
                                                "badge-safety is-nocell"
                                            } else {
                                                "badge-safety is-ok"
                                            };
                                            let badge_text = if cov.no_service_mi >= 0.5 {
                                                format!("{:.1} mi no signal ({:.0}%)", cov.no_service_mi, cov.no_service_pct)
                                            } else {
                                                format!("{:.1} mi weak signal", cov.weak_signal_mi)
                                            };
                                            let summary_text = if cov.longest_dead_zone_mi >= 0.5 {
                                                format!(
                                                    "Longest stretch without 4G/5G: {:.1} mi. Weak/single-carrier: {:.1} mi.",
                                                    cov.longest_dead_zone_mi, cov.weak_signal_mi
                                                )
                                            } else {
                                                format!(
                                                    "Modeled outdoor-only or single-carrier signal: {:.1} mi. Canyon terrain may reduce signal further.",
                                                    cov.weak_signal_mi
                                                )
                                            };
                                            view! {
                                                <div class="safety-subsection safety-divider">
                                                    <div class="detail-curviness-header">
                                                        <span class="detail-curviness-title">"📵 Cell Coverage (FCC)"</span>
                                                        <span class=badge_cls>{badge_text}</span>
                                                    </div>
                                                    <p class="safety-water-note">{summary_text}</p>
                                                    <div class="fuel-stop-links">
                                                        <a href=cov.source_url target="_blank" rel="noopener noreferrer">
                                                            "Official FCC Broadband Map ↗"
                                                        </a>
                                                        <span>" · "</span>
                                                        <a href="/sources/">"All data sources"</a>
                                                    </div>
                                                </div>
                                            }
                                        })}
                                    </section>
                                }
                            })}

                            // Conditions along route (exact route_ids when available, else bounded road-name match)
                            {if d.key.kind == ObjectKind::Route {
                                let route_id_match = d.key.id.clone();
                                let via_opt = d.via.clone();
                                let title_str = d.title.clone();
                                let route_bounds = d.bounds;
                                view! {
                                    {move || {
                                        let alerts = conditions_alerts.get();
                                        let matching = crate::conditions::matching_alerts_for_route(
                                            &alerts,
                                            &route_id_match,
                                            via_opt.as_deref(),
                                            &title_str,
                                            Some(route_bounds),
                                        );
                                        if matching.is_empty() {
                                            ().into_any()
                                        } else {
                                            view! {
                                                <div class="detail-conditions-box" role="region" aria-label="Conditions along route">
                                                    <div class="detail-conditions-header">
                                                        <strong>{format!("⚠ {} road condition(s) near this route", matching.len())}</strong>
                                                    </div>
                                                    <ul class="detail-conditions-list">
                                                        {matching.into_iter().map(|a| {
                                                            let coords = a.lat.zip(a.lon);
                                                            let focus_id = a.focus_id();
                                                            let limits = if a.from.is_empty() && a.to.is_empty() {
                                                                String::new()
                                                            } else if a.to.is_empty() {
                                                                a.from.clone()
                                                            } else {
                                                                format!("{} → {}", a.from, a.to)
                                                            };
                                                            let source_label = a.display_source_label().to_string();
                                                            let safe_url = a.display_source_url().map(str::to_string);
                                                            let dates_text = a.display_dates_suffix();
                                                            view! {
                                                                <li class="detail-condition-item">
                                                                    <span class=a.badge_class()>{a.badge_label()}</span>
                                                                    <span class="detail-condition-road">{a.road.clone()}</span>
                                                                    {(!limits.is_empty()).then(|| view! {
                                                                        <span class="detail-condition-limits">{format!(" ({})", limits)}</span>
                                                                    })}
                                                                    {(!a.desc.is_empty()).then(|| view! {
                                                                        <span class="detail-condition-desc">{format!(" — {}", a.desc)}</span>
                                                                    })}
                                                                    {a.detour.then(|| view! {
                                                                        <span class="detail-condition-detour">" · Detour in place"</span>
                                                                    })}
                                                                    <span class="detail-condition-meta">
                                                                        "Source: "
                                                                        {match safe_url {
                                                                            Some(url) => view! {
                                                                                <a href=url target="_blank" rel="noopener noreferrer">
                                                                                    {source_label}
                                                                                </a>
                                                                            }.into_any(),
                                                                            None => view! { <span>{source_label}</span> }.into_any(),
                                                                        }}
                                                                        {(!dates_text.is_empty()).then(|| view! { <span>{dates_text}</span> })}
                                                                    </span>
                                                                    {coords.map(|(lat, lon)| {
                                                                        let fid = focus_id.clone();
                                                                        view! {
                                                                            <button
                                                                                type="button"
                                                                                class="btn-focus-condition"
                                                                                on:click=move |_| on_focus_alert.run(
                                                                                    crate::conditions::FocusAlertRequest {
                                                                                        id: Some(fid.clone()),
                                                                                        lat,
                                                                                        lon,
                                                                                    }
                                                                                )
                                                                            >
                                                                                "Map →"
                                                                            </button>
                                                                        }
                                                                    })}
                                                                </li>
                                                            }
                                                        }).collect_view()}
                                                    </ul>
                                                </div>
                                            }.into_any()
                                        }
                                    }}
                                }.into_any()
                            } else {
                                ().into_any()
                            }}

                            {(d.via.is_some() || d.waypoints.as_ref().map(|w| !w.is_empty()).unwrap_or(false)).then(|| {
                                view! {
                                    <div class="detail-itinerary">
                                        <h3 class="detail-section-title">"Route Itinerary"</h3>
                                        {d.via.as_ref().map(|via| {
                                            view! {
                                                <div class="detail-stat detail-via">
                                                    <strong>"Via: "</strong>
                                                    <span>{via.clone()}</span>
                                                </div>
                                            }
                                        })}
                                        {d.waypoints.as_ref().map(|wps| {
                                            view! {
                                                <div class="detail-stat detail-waypoints">
                                                    <strong>"Waypoints: "</strong>
                                                    <span>{wps.join(" → ")}</span>
                                                </div>
                                            }
                                        })}
                                    </div>
                                }
                            })}

                            // Google Maps Navigation Links (ahead of exports & secondary actions)
                            {if !d.navigation_links.is_empty() || (d.key.kind == ObjectKind::Place && d.coordinates.is_some()) {
                                let links = d.navigation_links.clone();
                                let maps_kind = match d.key.kind {
                                    ObjectKind::Route => "route",
                                    ObjectKind::Road => "road",
                                    ObjectKind::Place => "place",
                                };
                                let maps_id = d.key.id.clone();
                                let start_label_opt = d.start_label.clone();
                                view! {
                                    <div class=if d.key.kind == ObjectKind::Place { "detail-nav-links place-actions" } else { "detail-nav-links" }>
                                        <span class="nav-links-label"><strong>"Navigation:"</strong></span>
                                        {if d.key.kind == ObjectKind::Place {
                                            let maps_href = crate::place_google_maps_url(&d.title, d.address.as_deref(), None);
                                            let photos_link = d.photos_url.clone();
                                            view! {
                                                {d.coordinates.map(|_| view! {
                                                    <a
                                                        href=maps_href
                                                        target="_blank"
                                                        rel="noopener noreferrer"
                                                        class="detail-link detail-place-maps-link"
                                                        aria-label="Open in Google Maps"
                                                    >
                                                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M14 3h7v7M21 3l-9 9M10 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5"/></svg>
                                                        "Google Maps"
                                                    </a>
                                                })}
                                                {photos_link.map(|purl| view! {
                                                    <a
                                                        href=purl
                                                        target="_blank"
                                                        rel="noopener noreferrer"
                                                        class="detail-link detail-place-photos-link"
                                                        aria-label="View photos on Google Images"
                                                    >
                                                        "Photos ↗"
                                                    </a>
                                                })}
                                            }.into_any()
                                        } else {
                                            ().into_any()
                                        }}
                                        {links.into_iter().map(|lnk| {
                                            let maps_kind_item = maps_kind;
                                            let maps_id_item = maps_id.clone();
                                            let is_start = lnk.mode == NavigationMode::Start;
                                            let start_label_for_link = start_label_opt.clone();
                                            let link_label = if is_start {
                                                "Directions to start".to_string()
                                            } else {
                                                lnk.label.clone()
                                            };
                                            let is_place = d.key.kind == ObjectKind::Place;
                                            let accessible_label = link_label.clone();
                                            let link_label = if is_place { "Get directions".to_string() } else { link_label };
                                            view! {
                                                <div class=if is_start { "nav-start-block" } else { "nav-link-block" }>
                                                    <div class="nav-link-action-row">
                                                        <a
                                                            href=lnk.url
                                                            target="_blank"
                                                            rel="noopener"
                                                            class="detail-link detail-maps-link"
                                                            aria-label=accessible_label
                                                            on:click=move |_| {
                                                                #[cfg(target_arch = "wasm32")]
                                                                crate::analytics::track_maps_click(maps_kind_item, &maps_id_item);
                                                            }
                                                        >
                                                            {is_place.then(|| view! {
                                                                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="m12 3 9 18-9-4-9 4 9-18Z"/></svg>
                                                            })}
                                                            {link_label}
                                                        </a>
                                                        {if is_start {
                                                            if let Some(ref start_txt) = start_label_for_link {
                                                                view! {
                                                                    <span class="nav-start-place">{format!("Starts at: {}", start_txt)}</span>
                                                                }.into_any()
                                                            } else {
                                                                view! {
                                                                    <span class="nav-start-note">"Opens directions to the route's starting coordinate."</span>
                                                                }.into_any()
                                                            }
                                                        } else {
                                                            ().into_any()
                                                        }}
                                                    </div>
                                                    {if is_start {
                                                        view! {
                                                            <p class="nav-start-explainer">"This gets you to the start; it does not follow the full ride."</p>
                                                        }.into_any()
                                                    } else {
                                                        ().into_any()
                                                    }}
                                                </div>
                                            }
                                        }).collect_view()}
                                        {(d.key.kind == ObjectKind::Route).then(|| view! {
                                            <p class="nav-route-note">"Google Maps calculates the route, so it may differ from the ride shown here."</p>
                                        })}
                                    </div>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Secondary exports & full page links
                            <div class="detail-action-links">
                                {d.geometry_url.clone().map(|geom| {
                                    view! {
                                        <a
                                            href=geom
                                            download
                                            class="detail-link detail-geojson-download detail-link-secondary"
                                        >
                                            "Download GeoJSON"
                                        </a>
                                    }
                                })}

                                {(d.key.kind == ObjectKind::Road).then(|| view! {
                                    <a
                                        href=page_url
                                        target="_blank"
                                        rel="noopener"
                                        class="detail-link detail-page-link detail-link-secondary"
                                    >
                                        "View Full Page ↗"
                                    </a>
                                })}


                            </div>

                            // Body HTML
                            {if !d.body_html.trim().is_empty() {
                                let body = d.body_html.clone();
                                view! {
                                    <div class="detail-body" inner_html=body></div>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Author Note
                            {d.author_note.as_ref().map(|note| {
                                let status_str = format!("{:?}", note.visit_status);
                                let rec_str = note.recommendation.map(|r| format!("{:?}", r));
                                let vdate = note.visited_on.clone();
                                let note_text = note.text.clone();

                                view! {
                                    <section class="detail-notes">
                                        <h3 class="section-title">"Ride notes"</h3>
                                        <div class="note-meta">
                                            <p><strong>"Visit status: "</strong> {status_str}</p>
                                            {rec_str.map(|r| view! {
                                                <p><strong>"Recommendation: "</strong> {r}</p>
                                            })}
                                            {vdate.map(|vd| view! {
                                                <p><strong>"Visited on: "</strong> {vd}</p>
                                            })}
                                        </div>
                                        <p class="author-note-text">{note_text}</p>
                                    </section>
                                }
                            })}

                            // Photos
                            {if !d.photos.is_empty() {
                                let photos = d.photos.clone();
                                view! {
                                    <section class="detail-photos">
                                        <h3 class="section-title">"Photos"</h3>
                                        <div class="detail-photo-gallery">
                                            {photos.into_iter().map(|p| {
                                                let img_url = p.variants.last().map(|v| v.url.clone())
                                                    .or_else(|| p.variants.first().map(|v| v.url.clone()))
                                                    .unwrap_or_default();
                                                let alt_text = p.alt.clone();
                                                let credit = p.credit.clone();
                                                let rights = p.rights.clone();

                                                view! {
                                                    <figure class="detail-photo-card">
                                                        <img
                                                            src=img_url
                                                            alt=alt_text
                                                            loading="lazy"
                                                            class="detail-photo-img"
                                                        />
                                                        {if !credit.is_empty() || !rights.is_empty() {
                                                            let caption = format!("{} ({})", credit, rights);
                                                            view! {
                                                                <figcaption class="photo-caption">{caption}</figcaption>
                                                            }.into_any()
                                                        } else {
                                                            view! {}.into_any()
                                                        }}
                                                    </figure>
                                                }
                                            }).collect_view()}
                                        </div>
                                    </section>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Route stops
                            {if !d.stops.is_empty() {
                                let stops = d.stops.clone();
                                view! {
                                    <section class="detail-stops">
                                        <h3 class="section-title">"Route stops"</h3>
                                        <ul class="stops-list">
                                            {stops.into_iter().map(|stop| {
                                                let stop_key = stop.key.clone();
                                                let stop_title = stop.title.clone();
                                                let stop_note = stop.note.clone();

                                                view! {
                                                    <li class="stop-item">
                                                        <button
                                                            type="button"
                                                            class="stop-select-btn"
                                                            on:click=move |_| on_select_place.run(stop_key.clone())
                                                        >
                                                            <strong class="stop-title">{stop_title}</strong>
                                                            {stop_note.map(|n| view! {
                                                                <span class="stop-note">{n}</span>
                                                            })}
                                                        </button>
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>
                                    </section>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Nearby places
                            {if !d.nearby_places.is_empty() {
                                let nearby = d.nearby_places.clone();
                                view! {
                                    <section class="detail-nearby">
                                        <h3 class="section-title">"Near this route"</h3>
                                        <ul class="nearby-list">
                                            {nearby.into_iter().map(|place| {
                                                let place_key = place.key.clone();
                                                let place_title = place.title.clone();
                                                let dist_mi = place.distance_m / 1609.344;

                                                view! {
                                                    <li class="nearby-item">
                                                        <button
                                                            type="button"
                                                            class="nearby-select-btn"
                                                            on:click=move |_| on_select_place.run(place_key.clone())
                                                        >
                                                            <strong class="nearby-title">{place_title}</strong>
                                                            <span class="nearby-dist">{format!(" ({:.1} mi)", dist_mi)}</span>
                                                        </button>
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>
                                    </section>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Related objects
                            {if !d.related.is_empty() {
                                let related = d.related.clone();
                                view! {
                                    <section class="detail-related">
                                        <h3 class="section-title">"Related"</h3>
                                        <ul class="related-list">
                                            {related.into_iter().map(|rel| {
                                                let rel_key = rel.key.clone();
                                                let rel_title = rel.title.clone();

                                                view! {
                                                    <li class="related-item">
                                                        <button
                                                            type="button"
                                                            class="related-select-btn"
                                                            on:click=move |_| on_select_place.run(rel_key.clone())
                                                        >
                                                            {rel_title}
                                                        </button>
                                                    </li>
                                                }
                                            }).collect_view()}
                                        </ul>
                                    </section>
                                }.into_any()
                            } else {
                                view! {}.into_any()
                            }}

                            // Cross-linked Blog Posts (Announcements & Stories)
                            {
                                let current_id = d.key.id.clone();
                                let current_kind = d.key.kind;
                                view! {
                                    {move || {
                                        let matching_posts: Vec<_> = posts
                                            .get()
                                            .into_iter()
                                            .filter(|p| match current_kind {
                                                ObjectKind::Route => p.related_routes.iter().any(|id| id == &current_id),
                                                ObjectKind::Place => p.related_places.iter().any(|id| id == &current_id),
                                                ObjectKind::Road => false,
                                            })
                                            .collect();
                                        if matching_posts.is_empty() {
                                            ().into_any()
                                        } else {
                                            view! {
                                                <section class="detail-related-posts">
                                                    <h3 class="section-title">"Related Announcements & Stories"</h3>
                                                    <ul class="related-posts-list">
                                                        {matching_posts.into_iter().map(|p| {
                                                            let badge_cls = if p.kind == catalog_model::PostKind::Announcement {
                                                                "post-kind-badge is-announcement"
                                                            } else {
                                                                "post-kind-badge is-story"
                                                            };
                                                            view! {
                                                                <li class="related-post-item">
                                                                    <a href=p.url class="related-post-link">
                                                                        <span class=badge_cls>{p.kind.label()}</span>
                                                                        <span class="related-post-title">{p.title}</span>
                                                                        <span aria-hidden="true">"→"</span>
                                                                    </a>
                                                                </li>
                                                            }
                                                        }).collect_view()}
                                                    </ul>
                                                </section>
                                            }.into_any()
                                        }
                                    }}
                                }
                            }
                        </div>
                    }.into_any()
                } else {
                    view! {}.into_any()
                }
            }}
        </article>
    }
}
