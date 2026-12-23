#[cfg(target_arch = "wasm32")]
use catalog_model::ObjectKind;
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;
#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use web_sys::HtmlInputElement;

#[cfg(target_arch = "wasm32")]
use crate::search::validate_mileage;

#[cfg(target_arch = "wasm32")]
pub const ROUTE_CATEGORIES: &[(&str, &str)] = &[
    ("Twisties & Canyons", "#e74c3c"),
    ("Lakes & Rivers", "#2980b9"),
    ("German Towns & Culture", "#8e44ad"),
    ("Plains & Ranchlands", "#27ae60"),
];

#[cfg(target_arch = "wasm32")]
fn route_category_short_label(cat: &str) -> &str {
    match cat {
        "Twisties & Canyons" => "Twisties",
        "Lakes & Rivers" => "Lakes",
        "German Towns & Culture" => "Towns",
        "Plains & Ranchlands" => "Plains",
        _ => cat,
    }
}

#[cfg(target_arch = "wasm32")]
pub const PLACE_CATEGORIES: &[(&str, &str, &str)] = &[
    ("viewpoint", "Viewpoint", "#0284c7"),
    ("nature", "Nature", "#16a34a"),
    ("food", "Food", "#ea580c"),
    ("stop", "Stop", "#d97706"),
    ("history", "History", "#7c3aed"),
    ("landmark", "Landmark", "#db2777"),
    ("film", "Film", "#dc2626"),
];

#[cfg(target_arch = "wasm32")]
fn category_display_label(cat: &str) -> &str {
    PLACE_CATEGORIES
        .iter()
        .find(|&&(key, _, _)| key.eq_ignore_ascii_case(cat))
        .map(|&(_, label, _)| label)
        .unwrap_or(cat)
}

#[cfg(target_arch = "wasm32")]
#[component]
pub fn Controls(
    kind: Signal<ObjectKind>,
    on_kind_change: Callback<ObjectKind>,
    query: Signal<String>,
    on_query_change: Callback<String>,
    categories: Signal<Vec<String>>,
    on_category_toggle: Callback<String>,
    min_distance: Signal<Option<f64>>,
    max_distance: Signal<Option<f64>>,
    on_mileage_change: Callback<(Option<f64>, Option<f64>)>,
    places_overlay: Signal<bool>,
    nearby_routes: Signal<bool>,
    on_nearby_routes_toggle: Callback<bool>,
    on_places_overlay_toggle: Callback<bool>,
    saved_only: Signal<bool>,
    on_saved_toggle: Callback<bool>,
    has_pending_bounds: Signal<bool>,
    #[prop(default = Signal::derive(move || false))] has_applied_bounds: Signal<bool>,
    on_apply_bounds: Callback<()>,
    #[prop(default = Callback::new(move |_| ()))] on_clear_bounds: Callback<()>,
    on_clear_filters: Callback<()>,
    is_near_me: Signal<bool>,
    has_user_location: Signal<bool>,
    on_locate_me: Callback<()>,
    on_toggle_near_me: Callback<()>,
    sort: Signal<crate::search::CatalogSort>,
    on_sort_change: Callback<crate::search::CatalogSort>,
    conditions_active: Signal<bool>,
    on_conditions_change: Callback<bool>,
    fuel_active: Signal<bool>,
    on_fuel_change: Callback<bool>,
    repair_active: Signal<bool>,
    on_repair_change: Callback<bool>,
    #[prop(default = false)] compact: bool,
    #[prop(optional)] on_expand: Option<Callback<()>>,
    #[prop(default = Signal::derive(|| true))] has_places: Signal<bool>,
    #[prop(default = "desktop")] id_prefix: &'static str,
) -> impl IntoView {
    let _ = compact;
    let _ = places_overlay;
    let _ = on_places_overlay_toggle;
    let _ = has_places;
    let (mileage_error, set_mileage_error) = signal(Option::<String>::None);
    let (filters_open, set_filters_open) = signal(false);
    let debounce_timer = Rc::new(RefCell::new(Option::<gloo_timers::callback::Timeout>::None));

    let search_input_id = format!("{}-search-input", id_prefix);
    let tab_routes_id = format!("{}-tab-routes", id_prefix);
    let tab_places_id = format!("{}-tab-places", id_prefix);
    let tab_fuel_id = format!("{}-tab-fuel", id_prefix);
    let tab_repair_id = format!("{}-tab-repair", id_prefix);
    let tab_conditions_id = format!("{}-tab-conditions", id_prefix);
    let results_panel_id = format!("{}-catalog-results-panel", id_prefix);
    let filters_btn_id = format!("{}-filters-btn", id_prefix);
    let filters_disclosure_id = format!("{}-filters-disclosure", id_prefix);
    let sort_select_id = format!("{}-sort-select", id_prefix);
    let sort_select_ref = NodeRef::<leptos::html::Select>::new();

    Effect::new(move |_| {
        let current_kind = kind.get();
        let current_sort = sort.get();
        let near = is_near_me.get();
        if let Some(el) = sort_select_ref.get() {
            if near {
                el.set_value("near_me");
            } else if current_kind == ObjectKind::Place {
                el.set_value("name");
            } else {
                match current_sort {
                    crate::search::CatalogSort::Title => el.set_value("name"),
                    crate::search::CatalogSort::DistanceAscending => el.set_value("distance_asc"),
                    crate::search::CatalogSort::DistanceDescending => el.set_value("distance_desc"),
                }
            }
        }
    });

    let active_filters_count = Signal::derive(move || {
        let mut count = 0;
        count += categories.get().len();
        if min_distance.get().is_some() || max_distance.get().is_some() {
            count += 1;
        }
        if saved_only.get() {
            count += 1;
        }
        if has_applied_bounds.get() {
            count += 1;
        }
        count
    });

    let tab_routes_id_focus = tab_routes_id.clone();
    let tab_places_id_focus = tab_places_id.clone();
    let tab_fuel_id_focus = tab_fuel_id.clone();
    let tab_repair_id_focus = tab_repair_id.clone();
    let tab_conditions_id_focus = tab_conditions_id.clone();
    let on_tabs_keydown = {
        let on_kind_change = on_kind_change.clone();
        let on_conditions_change = on_conditions_change.clone();
        let on_fuel_change = on_fuel_change.clone();
        let on_repair_change = on_repair_change.clone();
        move |ev: web_sys::KeyboardEvent| {
            let k = ev.key();
            if k == "ArrowRight" || k == "ArrowLeft" {
                ev.prevent_default();
                // Tab order: Routes (0), Places (1), Fuel (2), Repair (3), Alerts (4)
                let current: i32 = if conditions_active.get() {
                    4
                } else if repair_active.get() {
                    3
                } else if fuel_active.get() {
                    2
                } else if kind.get() == ObjectKind::Route {
                    0
                } else {
                    1
                };
                let next = if k == "ArrowRight" {
                    (current + 1) % 5
                } else {
                    (current + 4) % 5
                };
                let focus_id = match next {
                    0 => {
                        on_conditions_change.run(false);
                        on_fuel_change.run(false);
                        on_repair_change.run(false);
                        on_kind_change.run(ObjectKind::Route);
                        tab_routes_id_focus.as_str()
                    }
                    1 => {
                        on_conditions_change.run(false);
                        on_fuel_change.run(false);
                        on_repair_change.run(false);
                        on_kind_change.run(ObjectKind::Place);
                        tab_places_id_focus.as_str()
                    }
                    2 => {
                        on_fuel_change.run(true);
                        tab_fuel_id_focus.as_str()
                    }
                    3 => {
                        on_repair_change.run(true);
                        tab_repair_id_focus.as_str()
                    }
                    _ => {
                        on_conditions_change.run(true);
                        tab_conditions_id_focus.as_str()
                    }
                };
                if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                    if let Some(el) = doc
                        .get_element_by_id(focus_id)
                        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
                    {
                        let _ = el.focus();
                    }
                }
            }
        }
    };

    let handle_input = {
        let debounce_timer = debounce_timer.clone();
        move |ev: web_sys::Event| {
            let target: HtmlInputElement = event_target(&ev);
            let val = target.value();

            // Cancel any pending timer
            if let Some(timer) = debounce_timer.borrow_mut().take() {
                drop(timer);
            }

            let debounce_timer_clone = debounce_timer.clone();
            let timeout = gloo_timers::callback::Timeout::new(150, move || {
                debounce_timer_clone.borrow_mut().take();
                on_query_change.run(val);
            });
            *debounce_timer.borrow_mut() = Some(timeout);
        }
    };

    let handle_min_dist = move |ev: web_sys::Event| {
        let target: HtmlInputElement = event_target(&ev);
        let val_str = target.value();
        let min_val = if val_str.trim().is_empty() {
            None
        } else {
            match val_str.trim().parse::<f64>() {
                Ok(v) => Some(v),
                Err(_) => {
                    set_mileage_error.set(Some("Invalid number format".to_string()));
                    return;
                }
            }
        };

        match validate_mileage(min_val, max_distance.get()) {
            Ok(()) => {
                set_mileage_error.set(None);
                on_mileage_change.run((min_val, max_distance.get()));
            }
            Err(err) => {
                set_mileage_error.set(Some(err.to_string()));
            }
        }
    };

    let handle_max_dist = move |ev: web_sys::Event| {
        let target: HtmlInputElement = event_target(&ev);
        let val_str = target.value();
        let max_val = if val_str.trim().is_empty() {
            None
        } else {
            match val_str.trim().parse::<f64>() {
                Ok(v) => Some(v),
                Err(_) => {
                    set_mileage_error.set(Some("Invalid number format".to_string()));
                    return;
                }
            }
        };

        match validate_mileage(min_distance.get(), max_val) {
            Ok(()) => {
                set_mileage_error.set(None);
                on_mileage_change.run((min_distance.get(), max_val));
            }
            Err(err) => {
                set_mileage_error.set(Some(err.to_string()));
            }
        }
    };

    let handle_search_clear = {
        let debounce_timer = debounce_timer.clone();
        move |ev: web_sys::Event| {
            let target: HtmlInputElement = event_target(&ev);
            let val = target.value();
            if val.is_empty() {
                if let Some(timer) = debounce_timer.borrow_mut().take() {
                    drop(timer);
                }
                on_query_change.run(String::new());
            }
        }
    };

    view! {
        <div class="controls-container">
            <div class="search-and-tabs">
                // Search input + Filters toggle (catalog only; hidden in Fuel/Alerts modes)
                <div
                    class="search-bar search-bar-row"
                    style=move || if conditions_active.get() || fuel_active.get() || repair_active.get() { "display: none;" } else { "display: flex;" }
                >
                    <label for=search_input_id.clone() class="sr-only">"Search catalog"</label>
                    <input
                        id=search_input_id
                        type="search"
                        class="input-search"
                        placeholder="Search routes, roads, places..."
                        prop:value=move || query.get()
                        on:input=handle_input
                        on:search=handle_search_clear
                    />
                    {
                        let filters_btn_id_for_btn = filters_btn_id.clone();
                        let filters_btn_id_for_close = filters_btn_id.clone();
                        let disclosure_id = filters_disclosure_id.clone();
                        let on_expand_trigger = on_expand.clone();
                        view! {
                            <button
                                type="button"
                                class=move || if filters_open.get() { "btn-toggle-filters is-open" } else { "btn-toggle-filters" }
                                id=filters_btn_id_for_btn
                                aria-expanded=move || if filters_open.get() { "true" } else { "false" }
                                aria-controls=disclosure_id
                                on:click=move |_| {
                                    let next = !filters_open.get();
                                    set_filters_open.set(next);
                                    if next {
                                        if let Some(ref cb) = on_expand_trigger {
                                            cb.run(());
                                        }
                                    } else if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                                        if let Some(el) = doc.get_element_by_id(&filters_btn_id_for_close) {
                                            if let Ok(html) = el.dyn_into::<web_sys::HtmlElement>() {
                                                let _ = html.focus();
                                            }
                                        }
                                    }
                                }
                            >
                                {move || {
                                    let cnt = active_filters_count.get();
                                    if cnt == 0 {
                                        "Filters".to_string()
                                    } else {
                                        format!("Filters ({})", cnt)
                                    }
                                }}
                            </button>
                        }
                    }
                </div>

                // Search tabs
                <div class="tabs-and-toggle">
                    <nav class="tabs-nav" aria-label="Catalog sections" role="tablist" on:keydown=on_tabs_keydown>
                        <button
                            type="button"
                            role="tab"
                            id=tab_routes_id
                            aria-selected=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Route { "true" } else { "false" }
                            aria-controls=results_panel_id.clone()
                            tabindex=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Route { "0" } else { "-1" }
                            class=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Route { "tab-btn tab-active" } else { "tab-btn" }
                            on:click=move |_| {
                                on_conditions_change.run(false);
                                on_fuel_change.run(false);
                                on_repair_change.run(false);
                                on_kind_change.run(ObjectKind::Route);
                            }
                        >
                            "Routes"
                        </button>
                        <button
                            type="button"
                            role="tab"
                            id=tab_places_id
                            aria-selected=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Place { "true" } else { "false" }
                            aria-controls=results_panel_id.clone()
                            tabindex=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Place { "0" } else { "-1" }
                            class=move || if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Place { "tab-btn tab-active" } else { "tab-btn" }
                            on:click=move |_| {
                                on_conditions_change.run(false);
                                on_fuel_change.run(false);
                                on_repair_change.run(false);
                                on_kind_change.run(ObjectKind::Place);
                            }
                        >
                            "Places"
                        </button>
                        <button
                            type="button"
                            role="tab"
                            id=tab_fuel_id
                            aria-selected=move || if fuel_active.get() { "true" } else { "false" }
                            aria-controls=results_panel_id.clone()
                            tabindex=move || if fuel_active.get() { "0" } else { "-1" }
                            class=move || if fuel_active.get() { "tab-btn tab-active" } else { "tab-btn" }
                            on:click=move |_| on_fuel_change.run(true)
                        >
                            "Fuel"
                        </button>
                        <button
                            type="button"
                            role="tab"
                            id=tab_repair_id
                            aria-selected=move || if repair_active.get() { "true" } else { "false" }
                            aria-controls=results_panel_id.clone()
                            tabindex=move || if repair_active.get() { "0" } else { "-1" }
                            class=move || if repair_active.get() { "tab-btn tab-active" } else { "tab-btn" }
                            on:click=move |_| on_repair_change.run(true)
                        >
                            "Repair"
                        </button>
                        <button
                            type="button"
                            role="tab"
                            id=tab_conditions_id
                            aria-selected=move || if conditions_active.get() { "true" } else { "false" }
                            aria-controls=results_panel_id
                            tabindex=move || if conditions_active.get() { "0" } else { "-1" }
                            class=move || if conditions_active.get() { "tab-btn tab-active" } else { "tab-btn" }
                            on:click=move |_| on_conditions_change.run(true)
                        >
                            "Alerts"
                        </button>
                    </nav>
                </div>

                // Inline Quick Category Pills for Routes (always accessible without hiding results)
                {
                    let on_clear_quick = on_clear_filters.clone();
                    view! {
                        <div
                            class="inline-category-pills"
                            style=move || {
                                if !conditions_active.get() && !fuel_active.get() && !repair_active.get() && kind.get() == ObjectKind::Route && !filters_open.get() {
                                    "display: flex;"
                                } else {
                                    "display: none;"
                                }
                            }
                            role="group"
                            aria-label="Quick route categories"
                        >
                            <button
                                type="button"
                                class=move || if categories.get().is_empty() { "cat-pill cat-active" } else { "cat-pill" }
                                on:click=move |_| on_clear_quick.run(())
                            >
                                "All"
                            </button>
                            {ROUTE_CATEGORIES.iter().map(|&(cat_name, cat_color)| {
                                let name_str = cat_name.to_string();
                                let short = route_category_short_label(cat_name);
                                let is_sel = {
                                    let n = name_str.clone();
                                    move || categories.get().contains(&n)
                                };
                                let on_tog = {
                                    let n = name_str.clone();
                                    move |_| on_category_toggle.run(n.clone())
                                };
                                view! {
                                    <button
                                        type="button"
                                        class=move || if is_sel() { "cat-pill cat-active" } else { "cat-pill" }
                                        style=move || format!("--cat-color: {};", cat_color)
                                        on:click=on_tog
                                    >
                                        <span class="cat-dot" style=format!("background-color: {};", cat_color)></span>
                                        {short}
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    }
                }
            </div>

            // Search this area button if pending bounds
            {
                let on_apply = on_apply_bounds.clone();
                view! {
                    {move || if has_pending_bounds.get() && !conditions_active.get() && !fuel_active.get() && !repair_active.get() {
                        let on_apply_click = on_apply.clone();
                        view! {
                            <div class="compact-search-area-row">
                                <button
                                    type="button"
                                    class="btn-action btn-search-area"
                                    on:click=move |_| on_apply_click.run(())
                                >
                                    "Search this area"
                                </button>
                            </div>
                        }.into_any()
                    } else {
                        ().into_any()
                    }}
                }
            }

            // Active-filter indicators
            {
                let on_category_toggle_indicators = on_category_toggle.clone();
                view! {
                    <div
                        class="active-filter-indicators"
                        style=move || {
                            if conditions_active.get() || fuel_active.get() || repair_active.get() {
                                "display: none;"
                            } else if !filters_open.get() && active_filters_count.get() > 0 {
                                "display: flex;"
                            } else {
                                "display: none;"
                            }
                        }
                    >
                        {move || categories.get().into_iter().map(|cat| {
                            let cat_clone = cat.clone();
                            let cat_label = category_display_label(&cat).to_string();
                            let aria_label = format!("Remove category {}", cat_label);
                            let on_cat = on_category_toggle_indicators.clone();
                            view! {
                                <button
                                    type="button"
                                    class="chip-active-category"
                                    on:click=move |_| on_cat.run(cat_clone.clone())
                                    aria-label=aria_label
                                >
                                    <span>{cat_label}</span>
                                    <span class="chip-remove" aria-hidden="true">" ✕"</span>
                                </button>
                            }
                        }).collect_view()}
                        {move || {
                            let min = min_distance.get();
                            let max = max_distance.get();
                            if min.is_some() || max.is_some() {
                                let text = match (min, max) {
                                    (Some(mn), Some(mx)) => format!("{}-{} mi", mn, mx),
                                    (Some(mn), None) => format!("{}+ mi", mn),
                                    (None, Some(mx)) => format!("≤{} mi", mx),
                                    (None, None) => String::new(),
                                };
                                view! { <span class="indicator-badge">{text}</span> }.into_any()
                            } else {
                                ().into_any()
                            }
                        }}
                        {move || if saved_only.get() {
                            view! { <span class="indicator-badge">"Saved"</span> }.into_any()
                        } else {
                            ().into_any()
                        }}
                        {move || if has_applied_bounds.get() {
                            let on_clear_b = on_clear_bounds.clone();
                            view! {
                                <button
                                    type="button"
                                    class="chip-active-category"
                                    on:click=move |_| on_clear_b.run(())
                                    aria-label="Remove area filter"
                                >
                                    <span>"Area"</span>
                                    <span class="chip-remove" aria-hidden="true">" ✕"</span>
                                </button>
                            }.into_any()
                        } else {
                            ().into_any()
                        }}
                    </div>
                }
            }

            <div
                id=filters_disclosure_id.clone()
                class=move || {
                    if filters_open.get() { "filters-disclosure is-open" } else { "filters-disclosure is-collapsed" }
                }
                style=move || {
                    if conditions_active.get() || fuel_active.get() || repair_active.get() || !filters_open.get() {
                        "display: none;"
                    } else {
                        "display: block;"
                    }
                }
            >
                // Sort selection
                <div class="filter-section sort-section">
                    <label for=sort_select_id.clone() class="filter-heading">"Sort by"</label>
                    <select
                        id=sort_select_id
                        node_ref=sort_select_ref
                        class="select-sort"
                        prop:value=move || {
                            if is_near_me.get() {
                                "near_me"
                            } else {
                                match sort.get() {
                                    crate::search::CatalogSort::Title => "name",
                                    crate::search::CatalogSort::DistanceAscending => "distance_asc",
                                    crate::search::CatalogSort::DistanceDescending => "distance_desc",
                                }
                            }
                        }
                        on:change={
                            let on_sort_change = on_sort_change.clone();
                            move |ev| {
                                let target: web_sys::HtmlSelectElement = event_target(&ev);
                                let val = target.value();
                                match val.as_str() {
                                    "name" => on_sort_change.run(crate::search::CatalogSort::Title),
                                    "distance_asc" => on_sort_change.run(crate::search::CatalogSort::DistanceAscending),
                                    "distance_desc" => on_sort_change.run(crate::search::CatalogSort::DistanceDescending),
                                    _ => {}
                                }
                            }
                        }
                    >
                        {move || if is_near_me.get() {
                            view! {
                                <option value="near_me" selected=true>"Distance to you (near me)"</option>
                            }.into_any()
                        } else {
                            ().into_any()
                        }}
                        <option value="name" selected=move || sort.get() == crate::search::CatalogSort::Title && !is_near_me.get()>"Name"</option>
                        {move || if kind.get() == ObjectKind::Route {
                            view! {
                                <option value="distance_asc" selected=move || sort.get() == crate::search::CatalogSort::DistanceAscending && !is_near_me.get()>"Distance: shortest first"</option>
                                <option value="distance_desc" selected=move || sort.get() == crate::search::CatalogSort::DistanceDescending && !is_near_me.get()>"Distance: longest first"</option>
                            }.into_any()
                        } else {
                            ().into_any()
                        }}
                    </select>
                </div>

                // Route-specific filters (Category & Mileage)
                <div
                    class="route-filters"
                    style=move || if kind.get() == ObjectKind::Route { "display: block;" } else { "display: none;" }
                >
                    <div class="filter-section">
                        <span class="filter-heading">"Categories"</span>
                        <div class="category-pills">
                            {ROUTE_CATEGORIES.iter().map(|&(cat_name, cat_color)| {
                                let name_str = cat_name.to_string();
                                let is_selected_class = {
                                    let name = name_str.clone();
                                    move || categories.get().contains(&name)
                                };
                                let is_selected_aria = {
                                    let name = name_str.clone();
                                    move || categories.get().contains(&name)
                                };
                                let cat_toggle = {
                                    let name = name_str.clone();
                                    move |_| on_category_toggle.run(name.clone())
                                };

                                view! {
                                    <button
                                        type="button"
                                        class=move || if is_selected_class() { "cat-pill cat-active" } else { "cat-pill" }
                                        aria-pressed=move || if is_selected_aria() { "true" } else { "false" }
                                        style=move || format!("--cat-color: {};", cat_color)
                                        on:click=cat_toggle
                                    >
                                        <span class="cat-dot" style=format!("background-color: {};", cat_color)></span>
                                        {cat_name}
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    </div>

                    <div class="filter-section mileage-section">
                        <span class="filter-heading">"Distance (miles)"</span>
                        <div class="mileage-inputs">
                            <label class="mileage-label">
                                <span class="sr-only">"Min miles"</span>
                                <input
                                    type="number"
                                    class="input-mileage"
                                    placeholder="Min mi"
                                    min="0"
                                    prop:value=move || min_distance.get().map(|v| v.to_string()).unwrap_or_default()
                                    on:change=handle_min_dist
                                />
                            </label>
                            <span class="mileage-sep">"–"</span>
                            <label class="mileage-label">
                                <span class="sr-only">"Max miles"</span>
                                <input
                                    type="number"
                                    class="input-mileage"
                                    placeholder="Max mi"
                                    min="0"
                                    prop:value=move || max_distance.get().map(|v| v.to_string()).unwrap_or_default()
                                    on:change=handle_max_dist
                                />
                            </label>
                        </div>
                        {move || mileage_error.get().map(|err| {
                            view! {
                                <div class="inline-error" role="alert">{err}</div>
                            }
                        })}
                    </div>
                </div>

                // Place-specific filters (Category)
                <div
                    class="place-filters"
                    style=move || if kind.get() == ObjectKind::Place { "display: block;" } else { "display: none;" }
                >
                    <div class="filter-section">
                        <span class="filter-heading">"Categories"</span>
                        <div class="category-pills">
                            {PLACE_CATEGORIES.iter().map(|&(cat_key, cat_label, cat_color)| {
                                let key_str = cat_key.to_string();
                                let is_selected_class = {
                                    let name = key_str.clone();
                                    move || categories.get().contains(&name)
                                };
                                let is_selected_aria = {
                                    let name = key_str.clone();
                                    move || categories.get().contains(&name)
                                };
                                let cat_toggle = {
                                    let name = key_str.clone();
                                    move |_| on_category_toggle.run(name.clone())
                                };

                                view! {
                                    <button
                                        type="button"
                                        class=move || if is_selected_class() { "cat-pill cat-active" } else { "cat-pill" }
                                        aria-pressed=move || if is_selected_aria() { "true" } else { "false" }
                                        style=move || format!("--cat-color: {};", cat_color)
                                        on:click=cat_toggle
                                    >
                                        <span class="cat-dot" style=format!("background-color: {};", cat_color)></span>
                                        {cat_label}
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    </div>
                </div>

                // Overlay & saved toggles (Places overlay moved to Floating Map Layer Bar)
                <div class="overlay-and-actions">
                    {move || (kind.get() == ObjectKind::Place).then(|| view! {
                        <label class="checkbox-label" title="Routes passing within one mile of the selected place, or places in the results">
                            <input type="checkbox" prop:checked=move || nearby_routes.get()
                                on:change=move |ev| { let target: HtmlInputElement = event_target(&ev); on_nearby_routes_toggle.run(target.checked()); } />
                            <span>"Show nearby routes"</span>
                        </label>
                    })}
                    <label class="checkbox-label">
                        <input
                            type="checkbox"
                            class="checkbox-saved"
                            prop:checked=move || saved_only.get()
                            on:change=move |ev| {
                                let target: HtmlInputElement = event_target(&ev);
                                on_saved_toggle.run(target.checked());
                            }
                        />
                        <span>"Saved only"</span>
                    </label>

                    <div class="filter-actions">
                        <button
                            type="button"
                            class=move || if is_near_me.get() {
                                "btn-action btn-near-me is-active"
                            } else {
                                "btn-action btn-near-me"
                            }
                            aria-pressed=move || if is_near_me.get() { "true" } else { "false" }
                            title=move || if is_near_me.get() {
                                "Proximity sorting active. Click to toggle."
                            } else if has_user_location.get() {
                                if kind.get() == ObjectKind::Place { "Sort places by proximity to your location" } else { "Sort routes by proximity to your location" }
                            } else {
                                if kind.get() == ObjectKind::Place { "Request GPS location to find places near you" } else { "Request GPS location to find routes near you" }
                            }
                            on:click=move |_| {
                                if has_user_location.get() {
                                    on_toggle_near_me.run(());
                                } else {
                                    on_locate_me.run(());
                                }
                            }
                        >
                            {move || if is_near_me.get() {
                                view! {
                                    <span>
                                        <span class="near-me-dot" aria-hidden="true"></span>
                                        "Near me (Active)"
                                    </span>
                                }.into_any()
                            } else {
                                view! {
                                    <span>
                                        <span aria-hidden="true">"📍 "</span>
                                        {move || if kind.get() == ObjectKind::Place { "Find places near me" } else { "Find routes near me" }}
                                    </span>
                                }.into_any()
                            }}
                        </button>

                        <button
                            type="button"
                            class="btn-action btn-clear-filters"
                            on:click=move |_| on_clear_filters.run(())
                        >
                            "Clear filters"
                        </button>
                    </div>
                </div>

                {
                    let filters_btn_id_for_done = filters_btn_id.clone();
                    view! {
                        <div class="filters-disclosure-footer">
                            <button
                                type="button"
                                class="btn-done-filters"
                                on:click=move |_| {
                                    set_filters_open.set(false);
                                    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                                        if let Some(el) = doc.get_element_by_id(&filters_btn_id_for_done) {
                                            if let Ok(html) = el.dyn_into::<web_sys::HtmlElement>() {
                                                let _ = html.focus();
                                            }
                                        }
                                    }
                                }
                            >
                                "Done"
                            </button>
                        </div>
                    }
                }
            </div>
        </div>
    }
}
