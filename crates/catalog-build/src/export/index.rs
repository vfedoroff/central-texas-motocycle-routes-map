use catalog_model::{
    BlogPost, Bounds, Catalog, CatalogIndex, CatalogObject, CatalogPayload, CatalogSummary,
    Coordinate, CurvinessLevel, ObjectKind, ResolvedRoadAdvisory, RouteMetricsFile,
    RouteSurfaceKind,
};
use serde::Serialize;

pub fn compute_bounds(coords: &[Coordinate]) -> Bounds {
    if coords.is_empty() {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let mut min_lon = coords[0][0];
    let mut min_lat = coords[0][1];
    let mut max_lon = coords[0][0];
    let mut max_lat = coords[0][1];

    for p in &coords[1..] {
        if p[0] < min_lon {
            min_lon = p[0];
        }
        if p[0] > max_lon {
            max_lon = p[0];
        }
        if p[1] < min_lat {
            min_lat = p[1];
        }
        if p[1] > max_lat {
            max_lat = p[1];
        }
    }

    [min_lon, min_lat, max_lon, max_lat]
}

/// Normalize a place address into a concise town label generically.
pub fn normalize_place_town(address: Option<&str>) -> Option<String> {
    let raw = address?.trim();
    if raw.is_empty() {
        return None;
    }
    let stripped = raw
        .strip_prefix("Near ")
        .or_else(|| raw.strip_prefix("near "))
        .unwrap_or(raw);
    let parts: Vec<&str> = stripped
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() >= 2 {
        let candidate = if parts.len() >= 3 {
            parts[parts.len() - 2]
        } else {
            parts[0]
        };
        let clean = candidate
            .split_whitespace()
            .take_while(|tok| !(tok.len() == 5 && tok.chars().all(|c| c.is_ascii_digit())))
            .collect::<Vec<_>>()
            .join(" ");
        if !clean.is_empty()
            && !clean.chars().next().is_some_and(|c| c.is_ascii_digit())
            && !(clean.len() == 2 && clean.chars().all(|c| c.is_ascii_uppercase()))
        {
            return Some(clean);
        }
        if !parts[0].chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return Some(parts[0].to_string());
        }
    }
    let fallback = parts
        .first()
        .copied()
        .unwrap_or(stripped)
        .trim_end_matches(" TX")
        .trim();
    (!fallback.is_empty()).then(|| fallback.to_string())
}

/// Derive paved vs dirt surface generically from explicit metadata, category name, or metrics.
pub fn derive_surface_kind(
    explicit: Option<RouteSurfaceKind>,
    category: &str,
    distance_mi: f64,
    unpaved_mi: Option<f64>,
) -> RouteSurfaceKind {
    if let Some(s) = explicit {
        return s;
    }
    if category.to_ascii_lowercase().contains("dirt") {
        return RouteSurfaceKind::Dirt;
    }
    if let Some(unp) = unpaved_mi
        && distance_mi > 0.0
        && (unp / distance_mi) >= 0.25
    {
        return RouteSurfaceKind::Dirt;
    }
    RouteSurfaceKind::Paved
}

/// Estimate moving ride time in minutes (rounded to nearest 5 min, minimum 15 min).
pub fn estimate_ride_time_min(
    distance_mi: f64,
    level: Option<CurvinessLevel>,
    surface: RouteSurfaceKind,
) -> Option<u32> {
    if !distance_mi.is_finite() || distance_mi <= 0.0 {
        return None;
    }
    let avg_mph = if surface == RouteSurfaceKind::Dirt {
        28.0
    } else {
        match level {
            Some(CurvinessLevel::Technical) => 36.0,
            Some(CurvinessLevel::Twisty) => 40.0,
            Some(CurvinessLevel::Flowing) => 45.0,
            Some(CurvinessLevel::Cruising) => 50.0,
            None => 42.0,
        }
    };
    let raw_min = (distance_mi / avg_mph) * 60.0;
    let rounded = ((raw_min / 5.0).round() * 5.0) as u32;
    Some(rounded.max(15))
}

/// Expand road numbers (e.g. "FM 1431") into spaced, compact ("fm1431"), and bare ("1431") tokens.
pub fn expand_road_tokens(text: &str) -> String {
    let prefixes = ["fm", "rm", "rr", "sh", "tx", "us", "cr", "pr"];
    let raw_tokens: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let mut extras = Vec::new();
    let mut i = 0;
    while i < raw_tokens.len() {
        let low = raw_tokens[i].to_ascii_lowercase();
        if prefixes.contains(&low.as_str())
            && i + 1 < raw_tokens.len()
            && raw_tokens[i + 1]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        {
            let num = raw_tokens[i + 1].to_ascii_lowercase();
            extras.push(format!("{low}{num}"));
            extras.push(num);
            i += 2;
            continue;
        }
        // Handle already-compact forms like "FM1431"
        for p in prefixes {
            if let Some(rest) = low.strip_prefix(p)
                && !rest.is_empty()
                && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                extras.push(format!("{p} {rest}"));
                extras.push(rest.to_string());
                break;
            }
        }
        i += 1;
    }
    extras.join(" ")
}

pub fn build_index(catalog: &Catalog) -> CatalogIndex {
    build_index_with_metrics(catalog, &RouteMetricsFile::default())
}

pub fn build_index_with_metrics(catalog: &Catalog, metrics: &RouteMetricsFile) -> CatalogIndex {
    let mut summaries = Vec::with_capacity(catalog.objects.len());

    for obj in &catalog.objects {
        let summary = build_summary_with_metrics(obj, metrics);
        summaries.push(summary);
    }

    // Sort deterministically by kind, then ID
    summaries.sort_by(|a, b| {
        a.key
            .kind
            .cmp(&b.key.kind)
            .then_with(|| a.key.id.cmp(&b.key.id))
    });

    CatalogIndex {
        schema_version: 1,
        objects: summaries,
    }
}

pub fn build_summary(obj: &CatalogObject) -> CatalogSummary {
    build_summary_with_metrics(obj, &RouteMetricsFile::default())
}

pub fn build_summary_with_metrics(
    obj: &CatalogObject,
    metrics: &RouteMetricsFile,
) -> CatalogSummary {
    let kind_str = match obj.key.kind {
        ObjectKind::Route => "routes",
        ObjectKind::Road => "roads",
        ObjectKind::Place => "places",
    };

    let page_url = format!("/{}/{}/", kind_str, obj.key.id);
    let detail_url = format!("/data/{}/{}.json", kind_str, obj.key.id);

    let (
        bounds,
        point,
        overview_url,
        geometry_url,
        category,
        color,
        distance_mi,
        curviness,
        elevation,
        safety,
        place_cat,
        place_address,
        place_town,
        surface_kind,
        estimated_ride_time_min,
        route_type,
        start_label,
        extra_search,
    ) = match &obj.payload {
        CatalogPayload::Route {
            category,
            color,
            distance_mi,
            waypoints,
            via,
            route_type,
            surface,
            navigation_junctions,
            ..
        } => {
            let coords = obj.geometry.as_deref().unwrap_or(&[]);
            let b = compute_bounds(coords);
            let curv = crate::curviness::compute_route_curviness(coords);
            let metrics_entry = metrics.routes.get(&obj.key.id);
            let elev = metrics_entry
                .and_then(|e| e.elevation.as_ref())
                .map(|e| e.summary());
            let safety = metrics_entry.and_then(|e| e.safety_summary());
            let sk = derive_surface_kind(
                *surface,
                category,
                *distance_mi,
                safety.and_then(|s| s.unpaved_mi),
            );
            let ride_time =
                estimate_ride_time_min(*distance_mi, curv.as_ref().map(|c| c.level), sk);
            let mut search_parts = vec![via.clone(), expand_road_tokens(via)];
            search_parts.push(expand_road_tokens(&obj.title));
            for wp in waypoints {
                search_parts.push(wp.clone());
                search_parts.push(expand_road_tokens(wp));
            }
            let start = navigation_junctions
                .first()
                .filter(|j| j.coordinates.is_some() && !j.label.trim().is_empty())
                .map(|j| j.label.clone())
                .or_else(|| waypoints.first().filter(|w| !w.trim().is_empty()).cloned());
            (
                b,
                None,
                Some(format!("/data/overview/routes/{}.geojson", obj.key.id)),
                Some(format!("/data/geometry/routes/{}.geojson", obj.key.id)),
                Some(category.clone()),
                Some(color.clone()),
                Some(*distance_mi),
                curv,
                elev,
                safety,
                None,
                None,
                None,
                Some(sk),
                ride_time,
                Some(*route_type),
                start,
                search_parts.join(" "),
            )
        }
        CatalogPayload::Road { .. } => {
            let coords = obj.geometry.as_deref().unwrap_or(&[]);
            let b = compute_bounds(coords);
            (
                b,
                None,
                Some(format!("/data/overview/roads/{}.geojson", obj.key.id)),
                Some(format!("/data/geometry/roads/{}.geojson", obj.key.id)),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                expand_road_tokens(&obj.title),
            )
        }
        CatalogPayload::Place {
            place_category,
            coordinates,
            address,
            ..
        } => {
            let b = [
                coordinates[0],
                coordinates[1],
                coordinates[0],
                coordinates[1],
            ];
            let town = normalize_place_town(address.as_deref());
            let mut extra = Vec::new();
            if let Some(a) = address {
                extra.push(a.clone());
                extra.push(expand_road_tokens(a));
            }
            if let Some(ref t) = town {
                extra.push(t.clone());
            }
            (
                b,
                Some(*coordinates),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(*place_category),
                address.clone(),
                town,
                None,
                None,
                None,
                None,
                extra.join(" "),
            )
        }
    };

    let mut search_tokens = Vec::new();
    search_tokens.push(obj.title.to_lowercase());
    search_tokens.push(obj.summary.to_lowercase());
    for t in &obj.tags {
        search_tokens.push(t.to_lowercase());
    }
    if !extra_search.is_empty() {
        search_tokens.push(extra_search.to_lowercase());
    }
    let search_text = search_tokens
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    CatalogSummary {
        key: obj.key.clone(),
        title: obj.title.clone(),
        summary: obj.summary.clone(),
        tags: obj.tags.clone(),
        search_text,
        bounds,
        point,
        category,
        color,
        distance_mi,
        curviness,
        elevation,
        safety,
        place_category: place_cat,
        address: place_address,
        town: place_town,
        surface_kind,
        estimated_ride_time_min,
        route_type,
        start_label,
        page_url,
        detail_url,
        overview_url,
        geometry_url,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchIndexItem {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub search_text: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchIndexPayload {
    pub schema_version: u32,
    pub items: Vec<SearchIndexItem>,
}

/// Build the unified site-wide search index covering routes, places, curated alerts, and blog posts.
pub fn build_search_index(
    catalog_index: &CatalogIndex,
    advisories: &[ResolvedRoadAdvisory],
    posts: &[BlogPost],
) -> SearchIndexPayload {
    let mut items =
        Vec::with_capacity(catalog_index.objects.len() + advisories.len() + posts.len());

    for summary in &catalog_index.objects {
        match summary.key.kind {
            ObjectKind::Route => {
                let mut sub_parts = Vec::new();
                if let Some(d) = summary.distance_mi {
                    sub_parts.push(format!("{d:.1} mi"));
                }
                if let Some(ref cat) = summary.category {
                    sub_parts.push(cat.clone());
                }
                items.push(SearchIndexItem {
                    kind: "route",
                    id: summary.key.id.clone(),
                    title: crate::pages::strip_markdown_inline(&summary.title),
                    subtitle: sub_parts.join(" · "),
                    search_text: summary.search_text.clone(),
                    url: format!("/map/?kind=route&id={}", summary.key.id),
                    page_url: Some(summary.page_url.clone()),
                });
            }
            ObjectKind::Place => {
                let cat_label = summary
                    .place_category
                    .map(crate::pages::place_category_label)
                    .unwrap_or("Stop");
                let subtitle = match &summary.town {
                    Some(t) => format!("{t} · {cat_label}"),
                    None => cat_label.to_string(),
                };
                items.push(SearchIndexItem {
                    kind: "place",
                    id: summary.key.id.clone(),
                    title: crate::pages::strip_markdown_inline(&summary.title),
                    subtitle,
                    search_text: summary.search_text.clone(),
                    url: format!("/map/?kind=place&id={}", summary.key.id),
                    page_url: Some(summary.page_url.clone()),
                });
            }
            ObjectKind::Road => {}
        }
    }

    for (idx, adv) in advisories.iter().enumerate() {
        let status = if adv.kind == "Z" {
            "Closed"
        } else if adv.seal {
            "Chip seal"
        } else {
            "Road work"
        };
        let subtitle = if !adv.from.is_empty() && !adv.to.is_empty() {
            format!("{status} · {} → {}", adv.from, adv.to)
        } else if !adv.from.is_empty() {
            format!("{status} · {}", adv.from)
        } else {
            status.to_string()
        };
        let raw_text = format!(
            "{} {} {} {} {}",
            adv.road, adv.from, adv.to, adv.desc, adv.source_label
        );
        let search_text = format!(
            "{} {}",
            raw_text.to_lowercase(),
            expand_road_tokens(&raw_text)
        );
        let url = match (adv.lat, adv.lon) {
            (Some(lat), Some(lon)) => {
                format!("/map/?tab=alerts&lat={lat:.4}&lng={lon:.4}&z=12")
            }
            _ => "/map/?tab=alerts".to_string(),
        };
        items.push(SearchIndexItem {
            kind: "alert",
            id: format!("advisory-{idx}"),
            title: adv.road.clone(),
            subtitle,
            search_text,
            url,
            page_url: Some("/alerts/".to_string()),
        });
    }

    for post in posts {
        let kind_word = if post.kind == catalog_model::PostKind::Announcement {
            "Announcement"
        } else {
            "Story"
        };
        let subtitle = format!(
            "{kind_word} · {}",
            crate::pages::format_human_date(&post.published_on)
        );
        let search_text = format!(
            "{} {} {}",
            post.title.to_lowercase(),
            post.summary.to_lowercase(),
            post.tags.join(" ").to_lowercase()
        );
        items.push(SearchIndexItem {
            kind: "post",
            id: post.id.clone(),
            title: post.title.clone(),
            subtitle,
            search_text,
            url: format!("/blog/{}/", post.id),
            page_url: Some(format!("/blog/{}/", post.id)),
        });
    }

    SearchIndexPayload {
        schema_version: 1,
        items,
    }
}
