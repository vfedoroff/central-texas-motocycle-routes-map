use askama::Template;
use catalog_model::{
    BlogPost, CatalogObject, CatalogPayload, NavigationMode, ObjectDetail, ObjectKind, OutputPhoto,
    PostKind, ResolvedRoadAdvisory, RouteType, VisitStatus,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, html};
use serde_json::{Value, json};
use url::Url;

pub use crate::render::css::{SITE_CSS, inline_site_css};
pub const NOT_FOUND_IMAGE_AVIF: &[u8] = include_bytes!("../../assets/404-road-glide.avif");
pub const NOT_FOUND_IMAGE_JPG: &[u8] = include_bytes!("../../assets/404-road-glide.jpg");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteBranding {
    pub site_title: String,
    pub region_short: String,
    pub region_description: String,
    pub repository_url: String,
}

impl Default for SiteBranding {
    fn default() -> Self {
        Self {
            site_title: "Ride Atlas".to_string(),
            region_short: "Central Texas".to_string(),
            region_description: "Central Texas and the Hill Country".to_string(),
            repository_url: "https://github.com/vfedoroff/central-texas-motocycle-routes-map"
                .to_string(),
        }
    }
}

fn serialize_json_ld(value: &Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/")
}

fn breadcrumb_list_json_ld(
    base_url: &str,
    section_label: &str,
    section_path: &str,
    item_title: &str,
    item_url: &str,
) -> Value {
    let trimmed_base = base_url.trim_end_matches('/');
    json!({
        "@type": "BreadcrumbList",
        "itemListElement": [
            {
                "@type": "ListItem",
                "position": 1,
                "name": "Ride Atlas",
                "item": format!("{trimmed_base}/")
            },
            {
                "@type": "ListItem",
                "position": 2,
                "name": section_label,
                "item": format!("{trimmed_base}{section_path}")
            },
            {
                "@type": "ListItem",
                "position": 3,
                "name": item_title,
                "item": item_url
            }
        ]
    })
}

fn section_breadcrumb_json_ld(base_url: &str, label: &str, url: &str) -> Value {
    let trimmed_base = base_url.trim_end_matches('/');
    json!({
        "@type": "BreadcrumbList",
        "itemListElement": [
            {
                "@type": "ListItem",
                "position": 1,
                "name": "Ride Atlas",
                "item": format!("{trimmed_base}/")
            },
            {
                "@type": "ListItem",
                "position": 2,
                "name": label,
                "item": url
            }
        ]
    })
}

fn slugify_category(label: &str) -> String {
    let mut slug = String::with_capacity(label.len());
    let mut prev_dash = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Strip inline Markdown emphasis markers (* and **) for plain-text titles/labels.
pub fn strip_markdown_inline(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        if ch == '*' {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

/// Format an estimated ride time in minutes into a human label like "~1 hr 15 min".
pub fn format_ride_time(minutes: Option<u32>) -> Option<String> {
    let mins = minutes?;
    let hrs = mins / 60;
    let rem = mins % 60;
    Some(match (hrs, rem) {
        (0, m) => format!("~{m} min"),
        (h, 0) => format!("~{h} hr"),
        (h, m) => format!("~{h} hr {m} min"),
    })
}

/// Format an ISO date (YYYY-MM-DD) into a human-readable date like "December 23, 2026".
pub fn format_human_date(iso: &str) -> String {
    let mut parts = iso.trim().split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return iso.to_string();
    };
    let month_idx: usize = match m.parse() {
        Ok(v) if (1..=12).contains(&v) => v,
        _ => return iso.to_string(),
    };
    let day_num: u32 = match d.get(..2).unwrap_or(d).parse() {
        Ok(v) if (1..=31).contains(&v) => v,
        _ => return iso.to_string(),
    };
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!("{} {day_num}, {y}", MONTHS[month_idx - 1])
}

/// Estimate blog post reading time in minutes at ~200 words per minute.
pub fn compute_reading_time_min(markdown: &str) -> u32 {
    let words = markdown.split_whitespace().count();
    words.max(1).div_ceil(200) as u32
}

/// Shorten a long `via` road list for compact route cards.
pub fn shorten_via(via: &str) -> String {
    let trimmed = via.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let sep = if trimmed.contains("->") { "->" } else { "→" };
    let parts: Vec<&str> = trimmed
        .split(sep)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let truncated_parts = parts.len() > 3;
    let mut joined = if truncated_parts {
        parts[..3].join(" → ")
    } else {
        parts.join(" → ")
    };
    if joined.chars().count() > 65 {
        joined = joined.chars().take(62).collect::<String>();
        if let Some(pos) = joined.rfind(' ')
            && pos > 25
        {
            joined.truncate(pos);
        }
        format!("{joined}…")
    } else if truncated_parts {
        format!("{joined}…")
    } else {
        joined
    }
}

pub const PLACES_PER_PAGE: usize = 24;

#[derive(Clone, Debug)]
pub struct PaginationLink {
    pub number: usize,
    pub url: String,
    pub is_current: bool,
}

pub fn place_category_label(cat: catalog_model::PlaceCategory) -> &'static str {
    match cat {
        catalog_model::PlaceCategory::Viewpoint => "Viewpoint",
        catalog_model::PlaceCategory::Food => "Food & Drink",
        catalog_model::PlaceCategory::Landmark => "Landmark",
        catalog_model::PlaceCategory::Stop => "Stop",
        catalog_model::PlaceCategory::Nature => "Nature",
        catalog_model::PlaceCategory::History => "History",
        catalog_model::PlaceCategory::Film => "Film Locations",
        catalog_model::PlaceCategory::Other => "Other",
    }
}

/// Check if a link destination is safe.
///
/// Allows:
/// - credential-free http:// and https:// URLs
/// - validated root-relative paths starting with '/' (excluding protocol-relative '//')
///
/// Rejects:
/// - javascript:, data:, vbscript: schemes
/// - protocol-relative '//' URLs
/// - credentials in authority (e.g. http://user:pass@host)
pub fn is_safe_link(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();

    if lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("vbscript:")
    {
        return false;
    }

    if trimmed.starts_with("//") {
        return false;
    }

    if trimmed.starts_with('/') {
        return true;
    }

    if let Ok(parsed) = Url::parse(trimmed)
        && (parsed.scheme() == "http" || parsed.scheme() == "https")
        && parsed.username().is_empty()
        && parsed.password().is_none()
    {
        return true;
    }

    false
}

/// Render Markdown to safe HTML.
/// - Drops raw HTML events completely.
/// - Drops Markdown image events (photos use the typed photo pipeline).
/// - Allows only safe HTTP/HTTPS links and root-relative URLs; replaces unsafe link destinations with '#'.
/// - Escapes fenced code blocks as text.
pub fn render_markdown(input: &str) -> String {
    let parser = Parser::new(input);
    let mut safe_events = Vec::new();
    let mut drop_image_depth = 0;

    for event in parser {
        match event {
            Event::Html(_) | Event::InlineHtml(_) => {
                // Drop raw HTML
            }
            Event::Start(Tag::Image { .. }) => {
                drop_image_depth += 1;
            }
            Event::End(TagEnd::Image) => {
                if drop_image_depth > 0 {
                    drop_image_depth -= 1;
                }
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                if drop_image_depth > 0 {
                    continue;
                }
                if is_safe_link(&dest_url) {
                    safe_events.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }));
                } else {
                    safe_events.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: "#".into(),
                        title,
                        id,
                    }));
                }
            }
            other => {
                if drop_image_depth == 0 {
                    safe_events.push(other);
                }
            }
        }
    }

    let mut html_output = String::new();
    html::push_html(&mut html_output, safe_events.into_iter());
    html_output
}

#[derive(Clone, Debug)]
pub struct RootCatalogLink {
    pub title: String,
    pub summary: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct ElevationChartView {
    pub line_path: String,
    pub area_path: String,
    pub stroke_color: String,
    pub end_mi_label: String,
}

fn build_elevation_chart(detail: &ObjectDetail) -> Option<ElevationChartView> {
    let elev = detail.elevation.as_ref()?;
    if elev.profile.len() < 2 {
        return None;
    }
    let width = 480.0_f64;
    let height = 96.0_f64;
    let pad_x = 4.0_f64;
    let pad_y = 8.0_f64;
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

    let mut line_path = String::new();
    let mut area_path = String::new();
    for (idx, pt) in elev.profile.iter().enumerate() {
        let x = pad_x + (pt.distance_mi / max_dist) * usable_w;
        let y = pad_y + usable_h - ((pt.elevation_ft as f64 - min_e) / span_e) * usable_h;
        if idx == 0 {
            line_path.push_str(&format!("M{x:.1},{y:.1}"));
            area_path.push_str(&format!("M{x:.1},{:.1} L{x:.1},{y:.1}", height - pad_y));
        } else {
            line_path.push_str(&format!(" L{x:.1},{y:.1}"));
            area_path.push_str(&format!(" L{x:.1},{y:.1}"));
        }
    }
    area_path.push_str(&format!(
        " L{:.1},{:.1} Z",
        pad_x + usable_w,
        height - pad_y
    ));

    Some(ElevationChartView {
        line_path,
        area_path,
        stroke_color: detail
            .color
            .clone()
            .unwrap_or_else(|| "#2563eb".to_string()),
        end_mi_label: format!("{:.0} mi", max_dist),
    })
}

#[derive(Template)]
#[template(path = "route.html")]
pub struct RoutePageTemplate<'a> {
    pub branding: SiteBranding,
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub social_image_url: String,
    pub preview_image_url: String,
    pub json_ld: String,
    pub detail: &'a ObjectDetail,
    pub elevation_chart: Option<ElevationChartView>,
    pub note_html: String,
    pub more_routes: Vec<FeaturedRouteCard>,
    pub development_preview: bool,
}

#[derive(Template)]
#[template(path = "road.html")]
pub struct RoadPageTemplate<'a> {
    pub branding: SiteBranding,
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub json_ld: String,
    pub detail: &'a ObjectDetail,
    pub development_preview: bool,
}

#[derive(Template)]
#[template(path = "place.html")]
pub struct PlacePageTemplate<'a> {
    pub branding: SiteBranding,
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub social_image_url: Option<String>,
    pub preview_image_url: Option<String>,
    pub json_ld: String,
    pub detail: &'a ObjectDetail,
    pub note_html: String,
    pub nearby_routes: Vec<PlaceRouteLink>,
    pub nearby_places: Vec<NearbyPlaceLink>,
    pub development_preview: bool,
}

pub fn render_route_page(detail: &ObjectDetail, base_url: &str) -> Result<String, askama::Error> {
    render_route_page_with_preview(detail, base_url, false)
}

pub fn render_route_page_with_preview(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
) -> Result<String, askama::Error> {
    render_route_page_with_related(detail, base_url, development_preview, Vec::new())
}

pub fn render_route_page_with_related(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
    more_routes: Vec<FeaturedRouteCard>,
) -> Result<String, askama::Error> {
    render_route_page_with_branding(
        detail,
        base_url,
        development_preview,
        more_routes,
        &format!("/social/routes/{}.jpg", detail.key.id),
        &SiteBranding::default(),
    )
}

pub fn render_route_page_with_branding(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
    more_routes: Vec<FeaturedRouteCard>,
    preview_image_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let note_html = if let Some(note) = &detail.author_note {
        render_markdown(&note.text)
    } else {
        String::new()
    };

    let trimmed_base = base_url.trim_end_matches('/');
    let canonical_url = format!("{}/routes/{}/", trimmed_base, detail.key.id);
    let social_image_url = format!("{trimmed_base}/social/routes/{}.png", detail.key.id);

    let mut attraction = serde_json::Map::new();
    attraction.insert("@type".into(), json!("TouristAttraction"));
    attraction.insert("name".into(), json!(&detail.title));
    attraction.insert("description".into(), json!(&detail.summary));
    attraction.insert("url".into(), json!(&canonical_url));
    attraction.insert("image".into(), json!(&social_image_url));
    attraction.insert("touristType".into(), json!("Motorcyclists"));
    attraction.insert("isAccessibleForFree".into(), json!(true));
    attraction.insert("areaServed".into(), json!(branding.region_short));
    attraction.insert(
        "provider".into(),
        json!({
            "@type": "Organization",
            "name": "Ride Atlas",
            "url": format!("{trimmed_base}/")
        }),
    );
    if let Some(cat) = &detail.category {
        attraction.insert("additionalType".into(), json!(cat));
    }
    if let Some(dist) = detail.distance_mi {
        attraction.insert(
            "additionalProperty".into(),
            json!({
                "@type": "PropertyValue",
                "name": "Distance",
                "value": dist,
                "unitText": "miles"
            }),
        );
    }

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            Value::Object(attraction),
            breadcrumb_list_json_ld(trimmed_base, "Routes", "/routes/", &detail.title, &canonical_url)
        ]
    }));

    let elevation_chart = build_elevation_chart(detail);
    let template = RoutePageTemplate {
        branding: branding.clone(),
        title: &detail.title,
        description: &detail.summary,
        canonical_url: &canonical_url,
        social_image_url,
        preview_image_url: preview_image_url.to_string(),
        json_ld,
        detail,
        elevation_chart,
        note_html,
        more_routes,
        development_preview,
    };

    template.render()
}

pub fn render_road_page(detail: &ObjectDetail, base_url: &str) -> Result<String, askama::Error> {
    render_road_page_with_preview(detail, base_url, false)
}

pub fn render_road_page_with_preview(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
) -> Result<String, askama::Error> {
    let trimmed_base = base_url.trim_end_matches('/');
    let canonical_url = format!("{}/roads/{}/", trimmed_base, detail.key.id);

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "Place",
                "name": &detail.title,
                "description": &detail.summary,
                "url": &canonical_url
            },
            breadcrumb_list_json_ld(trimmed_base, "Roads", "/map/", &detail.title, &canonical_url)
        ]
    }));

    let template = RoadPageTemplate {
        branding: SiteBranding::default(),
        title: &detail.title,
        description: &detail.summary,
        canonical_url: &canonical_url,
        json_ld,
        detail,
        development_preview,
    };

    template.render()
}

pub fn render_place_page(detail: &ObjectDetail, base_url: &str) -> Result<String, askama::Error> {
    render_place_page_with_preview(detail, base_url, false)
}

pub fn render_place_page_with_preview(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
) -> Result<String, askama::Error> {
    render_place_page_with_routes(detail, base_url, development_preview, Vec::new())
}

pub fn render_place_page_with_routes(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
    nearby_routes: Vec<PlaceRouteLink>,
) -> Result<String, askama::Error> {
    render_place_page_with_context(
        detail,
        base_url,
        development_preview,
        nearby_routes,
        Vec::new(),
    )
}

pub fn render_place_page_with_context(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
    nearby_routes: Vec<PlaceRouteLink>,
    nearby_places: Vec<NearbyPlaceLink>,
) -> Result<String, askama::Error> {
    render_place_page_with_media(
        detail,
        base_url,
        development_preview,
        nearby_routes,
        nearby_places,
        None,
        None,
        &SiteBranding::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_place_page_with_media(
    detail: &ObjectDetail,
    base_url: &str,
    development_preview: bool,
    nearby_routes: Vec<PlaceRouteLink>,
    nearby_places: Vec<NearbyPlaceLink>,
    preview_image_url: Option<String>,
    social_image_url: Option<String>,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let note_html = if let Some(note) = &detail.author_note {
        render_markdown(&note.text)
    } else {
        String::new()
    };

    let trimmed_base = base_url.trim_end_matches('/');
    let canonical_url = format!("{}/places/{}/", trimmed_base, detail.key.id);
    let clean_title = strip_markdown_inline(&detail.title);

    let mut place = serde_json::Map::new();
    place.insert("@type".into(), json!("TouristAttraction"));
    place.insert("name".into(), json!(&clean_title));
    place.insert("description".into(), json!(&detail.summary));
    place.insert("url".into(), json!(&canonical_url));
    if let Some(ref img) = social_image_url {
        place.insert("image".into(), json!(img));
    }
    if let Some([lon, lat]) = detail.coordinates {
        place.insert(
            "geo".into(),
            json!({
                "@type": "GeoCoordinates",
                "latitude": lat,
                "longitude": lon
            }),
        );
    }
    if let Some(addr) = &detail.address {
        place.insert(
            "address".into(),
            json!({
                "@type": "PostalAddress",
                "streetAddress": addr,
                "addressRegion": "TX",
                "addressCountry": "US"
            }),
        );
    }

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            Value::Object(place),
            breadcrumb_list_json_ld(trimmed_base, "Stops", "/places/", &clean_title, &canonical_url)
        ]
    }));

    let template = PlacePageTemplate {
        branding: branding.clone(),
        title: &clean_title,
        description: &detail.summary,
        canonical_url: &canonical_url,
        social_image_url,
        preview_image_url,
        json_ld,
        detail,
        note_html,
        nearby_routes,
        nearby_places,
        development_preview,
    };

    template.render()
}

#[derive(Template)]
#[template(path = "root_map.html")]
pub struct RootMapTemplate<'a> {
    pub branding: SiteBranding,
    pub head_assets: &'a str,
    pub development_preview: bool,
    pub config_json: &'a str,
    pub canonical_url: String,
    pub json_ld: String,
    pub routes: Vec<RootCatalogLink>,
    pub roads: Vec<RootCatalogLink>,
    pub places: Vec<RootCatalogLink>,
}

pub fn render_root_map(
    head_assets: &str,
    development_preview: bool,
    config_json: &str,
    production_url: &str,
    objects: &[CatalogObject],
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/map/");

    let mut routes = Vec::new();
    let mut roads = Vec::new();
    let mut places = Vec::new();

    for obj in objects {
        let kind_dir = match obj.key.kind {
            ObjectKind::Route => "routes",
            ObjectKind::Road => "roads",
            ObjectKind::Place => "places",
        };
        let link = RootCatalogLink {
            title: obj.title.clone(),
            summary: obj.summary.clone(),
            url: format!("/{}/{}/", kind_dir, obj.key.id),
        };
        match obj.key.kind {
            ObjectKind::Route => routes.push(link),
            ObjectKind::Road => roads.push(link),
            ObjectKind::Place => places.push(link),
        }
    }

    let root_url = format!("{trimmed_base}/");
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebApplication",
                "name": "Interactive Motorcycle Route Map — Ride Atlas",
                "url": &canonical_url,
                "applicationCategory": "MapsApplication",
                "operatingSystem": "All",
                "description": "Explore Central Texas and Hill Country motorcycle routes, scenic stops, fuel gaps, cell dead zones, repair shops, and live TxDOT road alerts on an interactive map.",
                "isPartOf": {
                    "@type": "WebSite",
                    "name": "Ride Atlas",
                    "url": &root_url
                }
            },
            section_breadcrumb_json_ld(trimmed_base, "Interactive Map", &canonical_url)
        ]
    }));

    let template = RootMapTemplate {
        branding: SiteBranding::default(),
        head_assets,
        development_preview,
        config_json,
        canonical_url,
        json_ld,
        routes,
        roads,
        places,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "privacy.html")]
pub struct PrivacyPageTemplate<'a> {
    pub branding: SiteBranding,
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub production_url: &'a str,
    pub json_ld: String,
    pub development_preview: bool,
}

pub fn render_privacy_page(
    production_url: &str,
    development_preview: bool,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{}/privacy/", trimmed_base);
    let title = "Privacy Policy";
    let description = "Privacy policy and analytics disclosure for Ride Atlas.";
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebPage",
                "name": title,
                "description": description,
                "url": &canonical_url,
                "isPartOf": {
                    "@type": "WebSite",
                    "name": "Ride Atlas",
                    "url": format!("{trimmed_base}/")
                }
            },
            section_breadcrumb_json_ld(trimmed_base, title, &canonical_url)
        ]
    }));
    let template = PrivacyPageTemplate {
        branding: SiteBranding::default(),
        title,
        description,
        canonical_url: &canonical_url,
        production_url: trimmed_base,
        json_ld,
        development_preview,
    };
    template.render()
}

#[derive(Clone, Debug)]
pub struct FeaturedRouteCard {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category: String,
    pub category_slug: String,
    pub via: String,
    pub via_short: String,
    pub start_label: String,
    pub estimated_ride_time: Option<String>,
    pub surface_slug: String,
    pub color: String,
    pub distance_label: String,
    pub route_type_label: String,
    pub curviness_label: Option<String>,
    pub curviness_slug: Option<String>,
    pub turns_label: Option<String>,
    pub page_url: String,
    pub map_url: String,
    pub gpx_url: String,
    pub image_url: String,
    pub card_image_url: String,
    pub jpg_image_url: String,
    pub lazy_image: bool,
    pub eager_high_priority: bool,
}

#[derive(Clone, Debug)]
pub struct PlaceCategoryHighlight {
    pub slug: String,
    pub label: String,
    pub description: Option<String>,
    pub count: usize,
    pub map_url: String,
    pub thumb_url: Option<String>,
}

impl FeaturedRouteCard {
    pub fn apply_preview(&mut self, preview: &crate::social::RenderedPreview) {
        self.jpg_image_url = format!("/social/routes/{}", preview.jpg_filename);
        self.card_image_url = format!("/social/routes/{}", preview.card_jpg_filename);
    }
}

#[derive(Clone, Debug)]
pub struct PlaceRouteLink {
    pub title: String,
    pub page_url: String,
    pub category: String,
    pub color: String,
    pub distance_label: String,
    pub route_type_label: String,
    pub relation_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NearbyPlaceLink {
    pub title: String,
    pub page_url: String,
    pub category_label: String,
    pub distance_label: String,
}

pub fn nearby_places_for_place(
    place_id: &str,
    coords: catalog_model::Coordinate,
    objects: &[CatalogObject],
    max_distance_m: f64,
    limit: usize,
) -> Vec<NearbyPlaceLink> {
    let mut candidates: Vec<(f64, String, &str, catalog_model::PlaceCategory)> = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place && o.key.id != place_id)
        .filter_map(|o| match &o.payload {
            CatalogPayload::Place {
                coordinates,
                place_category,
                ..
            } => {
                let dist_m = crate::places_along_route::haversine_distance_m(coords, *coordinates);
                if dist_m <= max_distance_m {
                    Some((dist_m, o.title.clone(), o.key.id.as_str(), *place_category))
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();

    candidates.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
            .then_with(|| a.2.cmp(b.2))
    });

    candidates
        .into_iter()
        .take(limit)
        .map(|(dist_m, title, id, place_category)| NearbyPlaceLink {
            title,
            page_url: format!("/places/{id}/"),
            category_label: place_category_label(place_category).to_string(),
            distance_label: format!("{:.1} mi away", dist_m / 1609.344),
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct CategoryFilterOption {
    pub slug: String,
    pub label: String,
    pub count: usize,
}

#[derive(Clone, Debug)]
pub struct PlaceDirectoryCard {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category_slug: String,
    pub category_label: String,
    pub town: Option<String>,
    pub thumb_url: Option<String>,
    pub page_url: String,
    pub map_url: String,
}

#[derive(Clone, Debug)]
pub struct PostCardView {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub author: String,
    pub reading_time_min: u32,
    pub published_on: String,
    pub published_human: String,
    pub kind_slug: String,
    pub kind_label: String,
    pub is_announcement: bool,
    pub pinned: bool,
    pub draft: bool,
    pub url: String,
    pub related_count: usize,
}

#[derive(Clone, Debug)]
pub struct RelatedPlaceCard {
    pub title: String,
    pub page_url: String,
    pub map_url: String,
}

#[derive(Clone, Debug)]
pub struct CoverPhotoView {
    pub src: String,
    pub alt: String,
    pub caption: String,
}

fn post_to_card(post: &BlogPost) -> PostCardView {
    post_to_card_with_author(post, "Ride Atlas")
}

fn post_to_card_with_author(post: &BlogPost, default_author: &str) -> PostCardView {
    PostCardView {
        id: post.id.clone(),
        title: strip_markdown_inline(&post.title),
        summary: post.summary.clone(),
        author: post
            .author
            .clone()
            .filter(|a| !a.trim().is_empty())
            .unwrap_or_else(|| default_author.to_string()),
        reading_time_min: compute_reading_time_min(&post.body_markdown),
        published_on: post.published_on.clone(),
        published_human: format_human_date(&post.published_on),
        kind_slug: post.kind.to_string(),
        kind_label: post.kind.label().to_string(),
        is_announcement: post.kind == PostKind::Announcement,
        pinned: post.pinned,
        draft: post.draft,
        url: format!("/blog/{}/", post.id),
        related_count: post.related_routes.len(),
    }
}

fn route_to_featured_card(
    obj: &CatalogObject,
    lazy_image: bool,
    eager_high_priority: bool,
) -> Option<FeaturedRouteCard> {
    if let CatalogPayload::Route {
        category,
        color,
        distance_mi,
        waypoints,
        via,
        route_type,
        surface,
        navigation_junctions,
        ..
    } = &obj.payload
    {
        let route_type_label = match route_type {
            RouteType::Loop => "Loop".to_string(),
            RouteType::Corridor => "Corridor".to_string(),
        };
        let curviness = obj
            .geometry
            .as_deref()
            .and_then(crate::curviness::compute_route_curviness);
        let curviness_label = curviness.as_ref().map(|c| c.level.label().to_string());
        let curviness_slug = curviness.as_ref().map(|c| c.level.slug().to_string());
        let turns_label = curviness
            .as_ref()
            .map(|c| format!("{} turns ({:.1}/mi)", c.total_turns, c.turns_per_mile));
        let start_label = navigation_junctions
            .first()
            .filter(|j| j.coordinates.is_some() && !j.label.trim().is_empty())
            .map(|j| j.label.clone())
            .or_else(|| waypoints.first().cloned())
            .unwrap_or_default();
        let sk = crate::index::derive_surface_kind(*surface, category, *distance_mi, None);
        let est_min = crate::index::estimate_ride_time_min(
            *distance_mi,
            curviness.as_ref().map(|c| c.level),
            sk,
        );
        Some(FeaturedRouteCard {
            id: obj.key.id.clone(),
            title: strip_markdown_inline(&obj.title),
            summary: obj.summary.clone(),
            category: category.clone(),
            category_slug: slugify_category(category),
            via: via.clone(),
            via_short: shorten_via(via),
            start_label,
            estimated_ride_time: format_ride_time(est_min),
            surface_slug: match sk {
                catalog_model::RouteSurfaceKind::Dirt => "dirt".to_string(),
                catalog_model::RouteSurfaceKind::Paved => "paved".to_string(),
            },
            color: color.clone(),
            distance_label: format!("{:.1} mi", distance_mi),
            route_type_label,
            curviness_label,
            curviness_slug,
            turns_label,
            page_url: format!("/routes/{}/", obj.key.id),
            map_url: format!("/map/?kind=route&id={}", obj.key.id),
            gpx_url: format!("/downloads/routes/{}.gpx", obj.key.id),
            image_url: format!("/social/routes/{}.png", obj.key.id),
            card_image_url: format!("/social/routes/{}-card.jpg", obj.key.id),
            jpg_image_url: format!("/social/routes/{}.jpg", obj.key.id),
            lazy_image,
            eager_high_priority,
        })
    } else {
        None
    }
}

pub fn related_routes_for_route(
    route_id: &str,
    category: Option<&str>,
    objects: &[CatalogObject],
    limit: usize,
) -> Vec<FeaturedRouteCard> {
    let mut candidates: Vec<(bool, String, &CatalogObject)> = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route && o.key.id != route_id)
        .map(|o| {
            let same_category = match (&o.payload, category) {
                (CatalogPayload::Route { category: c, .. }, Some(target)) => c == target,
                _ => false,
            };
            (same_category, o.title.to_ascii_lowercase(), o)
        })
        .collect();

    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.key.id.cmp(&b.2.key.id))
    });

    candidates
        .into_iter()
        .take(limit)
        .filter_map(|(_, _, obj)| route_to_featured_card(obj, true, false))
        .collect()
}

#[derive(Template)]
#[template(path = "home.html")]
pub struct HomePageTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub og_image_url: Option<String>,
    pub overview_image_url: String,
    pub map_head_assets: String,
    pub config_json: String,
    pub widgets_script_url: String,
    pub json_ld: String,
    pub route_count: usize,
    pub place_count: usize,
    pub active_advisory_count: usize,
    pub featured_routes: Vec<FeaturedRouteCard>,
    pub place_highlights: Vec<PlaceCategoryHighlight>,
    pub recent_posts: Vec<PostCardView>,
}

pub fn render_home_page(
    production_url: &str,
    objects: &[CatalogObject],
    featured_ids: &[String],
    visible_posts: &[BlogPost],
) -> Result<String, askama::Error> {
    render_home_page_with_branding(
        production_url,
        objects,
        featured_ids,
        visible_posts,
        &std::collections::BTreeMap::new(),
        &SiteBranding::default(),
    )
}

pub fn render_home_page_with_branding(
    production_url: &str,
    objects: &[CatalogObject],
    featured_ids: &[String],
    visible_posts: &[BlogPost],
    previews: &std::collections::BTreeMap<String, crate::social::RenderedPreview>,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    render_home_page_full(
        production_url,
        objects,
        featured_ids,
        visible_posts,
        previews,
        &std::collections::BTreeMap::new(),
        "/social/overview.jpg",
        Some(format!(
            "{}/social/overview.png",
            production_url.trim_end_matches('/')
        )),
        0,
        "",
        "{}",
        "",
        "Ride Atlas",
        branding,
    )
}

pub fn render_home_page_with_overview(
    production_url: &str,
    objects: &[CatalogObject],
    visible_posts: &[BlogPost],
    overview_image_url: &str,
    og_image_url: Option<String>,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    render_home_page_full(
        production_url,
        objects,
        &[],
        visible_posts,
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
        overview_image_url,
        og_image_url,
        0,
        "",
        "{}",
        "",
        "Ride Atlas",
        branding,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_home_page_full(
    production_url: &str,
    objects: &[CatalogObject],
    featured_ids: &[String],
    visible_posts: &[BlogPost],
    route_previews: &std::collections::BTreeMap<String, crate::social::RenderedPreview>,
    place_thumbs: &std::collections::BTreeMap<String, String>,
    overview_image_url: &str,
    og_image_url: Option<String>,
    active_advisory_count: usize,
    map_head_assets: &str,
    config_json: &str,
    widgets_script_url: &str,
    default_author: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/");

    let route_count = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .count();
    let place_count = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .count();

    let mut featured_routes: Vec<FeaturedRouteCard> = Vec::new();
    for fid in featured_ids {
        if let Some(obj) = objects
            .iter()
            .find(|o| o.key.kind == ObjectKind::Route && o.key.id == *fid)
            && let Some(mut card) = route_to_featured_card(obj, true, false)
        {
            if let Some(prev) = route_previews.get(&card.id) {
                card.apply_preview(prev);
            }
            featured_routes.push(card);
        }
    }

    let mut cat_buckets: std::collections::BTreeMap<
        String,
        (String, Option<String>, usize, Option<String>),
    > = std::collections::BTreeMap::new();
    for obj in objects {
        if let CatalogPayload::Place { place_category, .. } = &obj.payload {
            let label = place_category_label(*place_category).to_string();
            let slug = match place_category {
                catalog_model::PlaceCategory::Viewpoint => "viewpoint",
                catalog_model::PlaceCategory::Food => "food",
                catalog_model::PlaceCategory::Landmark => "landmark",
                catalog_model::PlaceCategory::Stop => "stop",
                catalog_model::PlaceCategory::Nature => "nature",
                catalog_model::PlaceCategory::History => "history",
                catalog_model::PlaceCategory::Film => "film",
                catalog_model::PlaceCategory::Other => "other",
            }
            .to_string();
            let desc = (*place_category == catalog_model::PlaceCategory::Film)
                .then(|| "Movie & TV filming sites".to_string());
            let thumb = place_thumbs.get(&obj.key.id).cloned();
            let entry = cat_buckets
                .entry(label)
                .or_insert_with(|| (slug, desc, 0, thumb.clone()));
            entry.2 += 1;
            if entry.3.is_none() {
                entry.3 = thumb;
            }
        }
    }
    let place_highlights: Vec<PlaceCategoryHighlight> = cat_buckets
        .into_iter()
        .map(
            |(label, (slug, description, count, thumb_url))| PlaceCategoryHighlight {
                map_url: format!("/map/?tab=places&pcat={slug}"),
                slug,
                label,
                description,
                count,
                thumb_url,
            },
        )
        .collect();

    let recent_posts: Vec<PostCardView> = visible_posts
        .iter()
        .take(3)
        .map(|p| post_to_card_with_author(p, default_author))
        .collect();

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebSite",
                "name": &branding.site_title,
                "url": &canonical_url,
                "inLanguage": "en-US",
                "description": format!("An atlas of motorcycle roads and scenic stops across {}, with free GPX downloads and live road alerts.", branding.region_description)
            },
            {
                "@type": "Organization",
                "name": &branding.site_title,
                "url": &canonical_url,
                "logo": format!("{trimmed_base}/icons/icon-512.png")
            }
        ]
    }));

    let template = HomePageTemplate {
        branding: branding.clone(),
        canonical_url,
        og_image_url,
        overview_image_url: overview_image_url.to_string(),
        map_head_assets: map_head_assets.to_string(),
        config_json: config_json.to_string(),
        widgets_script_url: widgets_script_url.to_string(),
        json_ld,
        route_count,
        place_count,
        active_advisory_count,
        featured_routes,
        place_highlights,
        recent_posts,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "routes_index.html")]
pub struct RoutesIndexTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub og_image_url: Option<String>,
    pub json_ld: String,
    pub route_count: usize,
    pub categories: Vec<CategoryFilterOption>,
    pub routes: Vec<FeaturedRouteCard>,
    pub directory_json: String,
}

pub fn render_routes_index(
    production_url: &str,
    objects: &[CatalogObject],
) -> Result<String, askama::Error> {
    render_routes_index_with_branding(
        production_url,
        objects,
        &std::collections::BTreeMap::new(),
        &SiteBranding::default(),
    )
}

pub fn render_routes_index_with_branding(
    production_url: &str,
    objects: &[CatalogObject],
    previews: &std::collections::BTreeMap<String, crate::social::RenderedPreview>,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/routes/");

    let mut route_objs: Vec<&CatalogObject> = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .collect();
    route_objs.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
            .then_with(|| a.key.id.cmp(&b.key.id))
    });

    let mut category_counts: std::collections::BTreeMap<String, (String, usize)> =
        std::collections::BTreeMap::new();
    let mut routes = Vec::with_capacity(route_objs.len());
    let mut dir_entries = Vec::with_capacity(route_objs.len());
    for (idx, obj) in route_objs.iter().enumerate() {
        if let Some(mut card) = route_to_featured_card(obj, idx >= 2, idx == 0) {
            if let Some(preview) = previews.get(&card.id) {
                card.apply_preview(preview);
            }
            category_counts
                .entry(card.category.clone())
                .and_modify(|(_, count)| *count += 1)
                .or_insert_with(|| (card.category_slug.clone(), 1));
            if let CatalogPayload::Route {
                distance_mi,
                waypoints,
                via,
                ..
            } = &obj.payload
            {
                let coords = obj.geometry.as_deref().unwrap_or(&[]);
                let bounds = crate::index::compute_bounds(coords);
                let curv = crate::curviness::compute_route_curviness(coords);
                let search_text = format!(
                    "{} {} {} {} {} {} {}",
                    obj.title.to_lowercase(),
                    obj.summary.to_lowercase(),
                    via.to_lowercase(),
                    waypoints.join(" ").to_lowercase(),
                    crate::index::expand_road_tokens(via),
                    crate::index::expand_road_tokens(&obj.title),
                    obj.tags.join(" ").to_lowercase()
                );
                let est_min = crate::index::estimate_ride_time_min(
                    *distance_mi,
                    curv.as_ref().map(|c| c.level),
                    if card.surface_slug == "dirt" {
                        catalog_model::RouteSurfaceKind::Dirt
                    } else {
                        catalog_model::RouteSurfaceKind::Paved
                    },
                );
                dir_entries.push(json!({
                    "key": { "kind": "route", "id": obj.key.id },
                    "title": card.title,
                    "summary": obj.summary,
                    "search_text": search_text,
                    "bounds": bounds,
                    "category": card.category,
                    "color": card.color,
                    "distance_mi": distance_mi,
                    "surface_kind": card.surface_slug,
                    "estimated_ride_time_min": est_min,
                    "curviness": curv,
                    "start_label": card.start_label,
                    "via_short": card.via_short,
                    "page_url": card.page_url,
                    "gpx_url": card.gpx_url,
                    "card_image_url": card.card_image_url,
                    "jpg_image_url": card.jpg_image_url,
                }));
            }
            routes.push(card);
        }
    }

    let directory_json = serde_json::to_string(&dir_entries)
        .unwrap_or_else(|_| "[]".to_string())
        .replace("</", "<\\/");

    let og_image_url = routes
        .first()
        .map(|r| format!("{trimmed_base}{}", r.image_url));

    let categories = category_counts
        .into_iter()
        .map(|(label, (slug, count))| CategoryFilterOption { slug, label, count })
        .collect();

    let list_items: Vec<Value> = routes
        .iter()
        .enumerate()
        .map(|(idx, route)| {
            json!({
                "@type": "ListItem",
                "position": idx + 1,
                "name": route.title,
                "url": format!("{trimmed_base}{}", route.page_url)
            })
        })
        .collect();

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "CollectionPage",
                "name": format!("{} Motorcycle Routes", branding.region_short),
                "description": format!("Browse curated motorcycle loops and scenic corridors across {}, with maps and free GPX downloads.", branding.region_description),
                "url": &canonical_url,
                "mainEntity": {
                    "@type": "ItemList",
                    "numberOfItems": routes.len(),
                    "itemListElement": list_items
                }
            },
            section_breadcrumb_json_ld(trimmed_base, "Rides", &canonical_url)
        ]
    }));

    let template = RoutesIndexTemplate {
        branding: branding.clone(),
        canonical_url,
        og_image_url,
        json_ld,
        route_count: routes.len(),
        categories,
        routes,
        directory_json,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "places_index.html")]
pub struct PlacesIndexTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub canonical_path: String,
    pub prev_url: Option<String>,
    pub next_url: Option<String>,
    pub current_page: usize,
    pub total_pages: usize,
    pub page_size: usize,
    pub page_links: Vec<PaginationLink>,
    pub json_ld: String,
    pub place_count: usize,
    pub categories: Vec<CategoryFilterOption>,
    pub places: Vec<PlaceDirectoryCard>,
    pub directory_json: String,
}

fn places_page_path(page: usize) -> String {
    if page <= 1 {
        "/places/".to_string()
    } else {
        format!("/places/page/{page}/")
    }
}

pub fn render_places_index(
    production_url: &str,
    objects: &[CatalogObject],
) -> Result<String, askama::Error> {
    let pages = render_places_index_pages(
        production_url,
        objects,
        &std::collections::BTreeMap::new(),
        &SiteBranding::default(),
    )?;
    Ok(pages
        .into_iter()
        .next()
        .map(|(_, html)| html)
        .unwrap_or_default())
}

pub fn render_places_index_pages(
    production_url: &str,
    objects: &[CatalogObject],
    place_thumbs: &std::collections::BTreeMap<String, String>,
    branding: &SiteBranding,
) -> Result<Vec<(usize, String)>, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');

    let mut place_objs: Vec<&CatalogObject> = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .collect();
    place_objs.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
            .then_with(|| a.key.id.cmp(&b.key.id))
    });

    let mut category_counts: std::collections::BTreeMap<String, (String, usize)> =
        std::collections::BTreeMap::new();
    let mut all_cards = Vec::with_capacity(place_objs.len());
    let mut search_entries = Vec::with_capacity(place_objs.len());

    for obj in place_objs {
        if let CatalogPayload::Place {
            place_category,
            address,
            coordinates,
            ..
        } = &obj.payload
        {
            let category_label = place_category_label(*place_category).to_string();
            let category_slug = match place_category {
                catalog_model::PlaceCategory::Viewpoint => "viewpoint",
                catalog_model::PlaceCategory::Food => "food",
                catalog_model::PlaceCategory::Landmark => "landmark",
                catalog_model::PlaceCategory::Stop => "stop",
                catalog_model::PlaceCategory::Nature => "nature",
                catalog_model::PlaceCategory::History => "history",
                catalog_model::PlaceCategory::Film => "film",
                catalog_model::PlaceCategory::Other => "other",
            }
            .to_string();
            category_counts
                .entry(category_label.clone())
                .and_modify(|(_, count)| *count += 1)
                .or_insert_with(|| (category_slug.clone(), 1));
            let thumb_url = place_thumbs.get(&obj.key.id).cloned();
            let town = crate::index::normalize_place_town(address.as_deref());
            let clean_title = strip_markdown_inline(&obj.title);
            let page_url = format!("/places/{}/", obj.key.id);
            let map_url = format!("/map/?kind=place&id={}", obj.key.id);
            let search_text = format!(
                "{} {} {} {} {}",
                clean_title,
                obj.summary,
                category_label,
                town.as_deref().unwrap_or(""),
                address.as_deref().unwrap_or("")
            )
            .to_ascii_lowercase();
            search_entries.push(json!({
                "key": { "kind": "place", "id": obj.key.id },
                "title": clean_title,
                "summary": obj.summary,
                "place_category": category_slug,
                "category_slug": category_slug,
                "category_label": category_label,
                "address": address,
                "town": town,
                "point": coordinates,
                "bounds": [coordinates[0], coordinates[1], coordinates[0], coordinates[1]],
                "thumb_url": thumb_url,
                "page_url": page_url,
                "map_url": map_url,
                "search_text": search_text,
            }));
            all_cards.push(PlaceDirectoryCard {
                id: obj.key.id.clone(),
                title: clean_title,
                summary: obj.summary.clone(),
                category_slug,
                category_label,
                town,
                thumb_url,
                page_url,
                map_url,
            });
        }
    }

    let categories: Vec<CategoryFilterOption> = category_counts
        .into_iter()
        .map(|(label, (slug, count))| CategoryFilterOption { slug, label, count })
        .collect();

    let directory_json = serde_json::to_string(&search_entries)
        .unwrap_or_else(|_| "[]".to_string())
        .replace("</", "<\\/");

    let total_places = all_cards.len();
    let total_pages = if total_places == 0 {
        1
    } else {
        total_places.div_ceil(PLACES_PER_PAGE)
    };

    let mut rendered = Vec::with_capacity(total_pages);
    for page in 1..=total_pages {
        let start = (page - 1) * PLACES_PER_PAGE;
        let end = (start + PLACES_PER_PAGE).min(total_places);
        let page_cards = if total_places == 0 {
            Vec::new()
        } else {
            all_cards[start..end].to_vec()
        };

        let canonical_path = places_page_path(page);
        let canonical_url = format!("{trimmed_base}{canonical_path}");
        let prev_url = (page > 1).then(|| places_page_path(page - 1));
        let next_url = (page < total_pages).then(|| places_page_path(page + 1));
        let page_links: Vec<PaginationLink> = (1..=total_pages)
            .map(|n| PaginationLink {
                number: n,
                url: places_page_path(n),
                is_current: n == page,
            })
            .collect();

        let list_items: Vec<Value> = page_cards
            .iter()
            .enumerate()
            .map(|(idx, place)| {
                json!({
                    "@type": "ListItem",
                    "position": start + idx + 1,
                    "name": place.title,
                    "url": format!("{trimmed_base}{}", place.page_url)
                })
            })
            .collect();

        let json_ld = serialize_json_ld(&json!({
            "@context": "https://schema.org",
            "@graph": [
                {
                    "@type": "CollectionPage",
                    "name": format!("{} Stops & Places", branding.region_short),
                    "description": format!("Scenic overlooks, diners, historic stops, and landmarks along {} motorcycle routes.", branding.region_description),
                    "url": &canonical_url,
                    "mainEntity": {
                        "@type": "ItemList",
                        "numberOfItems": total_places,
                        "itemListElement": list_items
                    }
                },
                section_breadcrumb_json_ld(trimmed_base, "Places", &format!("{trimmed_base}/places/"))
            ]
        }));

        let template = PlacesIndexTemplate {
            branding: branding.clone(),
            canonical_url,
            canonical_path,
            prev_url,
            next_url,
            current_page: page,
            total_pages,
            page_size: PLACES_PER_PAGE,
            page_links,
            json_ld,
            place_count: total_places,
            categories: categories.clone(),
            places: page_cards,
            directory_json: directory_json.clone(),
        };
        rendered.push((page, template.render()?));
    }

    Ok(rendered)
}

#[derive(Template)]
#[template(path = "blog_index.html")]
pub struct BlogIndexTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub json_ld: String,
    pub posts: Vec<PostCardView>,
}

pub fn render_blog_index(
    production_url: &str,
    visible_posts: &[BlogPost],
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/blog/");
    let posts: Vec<PostCardView> = visible_posts.iter().map(post_to_card).collect();
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "Blog",
                "name": "Ride Atlas Blog",
                "description": "Announcements, road notices, and ride stories for Central Texas motorcyclists.",
                "url": &canonical_url,
                "inLanguage": "en-US"
            },
            section_breadcrumb_json_ld(trimmed_base, "Blog", &canonical_url)
        ]
    }));
    let template = BlogIndexTemplate {
        branding: SiteBranding::default(),
        canonical_url,
        json_ld,
        posts,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "blog_post.html")]
pub struct BlogPostTemplate {
    pub branding: SiteBranding,
    pub post_id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub reading_time_min: u32,
    pub canonical_url: String,
    pub json_ld: String,
    pub kind_label: String,
    pub is_announcement: bool,
    pub draft: bool,
    pub published_on: String,
    pub published_human: String,
    pub updated_on: Option<String>,
    pub updated_human: Option<String>,
    pub cover_photo: Option<CoverPhotoView>,
    pub cover_image_url: Option<String>,
    pub body_html: String,
    pub related_routes: Vec<FeaturedRouteCard>,
    pub related_places: Vec<RelatedPlaceCard>,
}

pub fn render_blog_post(
    post: &BlogPost,
    production_url: &str,
    objects: &[CatalogObject],
    cover_output: Option<&OutputPhoto>,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/blog/{}/", post.id);
    let body_html = render_markdown(&post.body_markdown);
    let author = post
        .author
        .clone()
        .filter(|a| !a.trim().is_empty())
        .unwrap_or_else(|| "Ride Atlas".to_string());
    let reading_time_min = compute_reading_time_min(&post.body_markdown);

    let related_routes: Vec<FeaturedRouteCard> = post
        .related_routes
        .iter()
        .filter_map(|rid| {
            objects
                .iter()
                .find(|o| o.key.kind == ObjectKind::Route && o.key.id == *rid)
                .and_then(|o| route_to_featured_card(o, true, false))
        })
        .collect();

    let related_places: Vec<RelatedPlaceCard> = post
        .related_places
        .iter()
        .filter_map(|pid| {
            objects
                .iter()
                .find(|o| o.key.kind == ObjectKind::Place && o.key.id == *pid)
                .map(|o| RelatedPlaceCard {
                    title: strip_markdown_inline(&o.title),
                    page_url: format!("/places/{}/", o.key.id),
                    map_url: format!("/map/?kind=place&id={}", o.key.id),
                })
        })
        .collect();

    let cover_photo = cover_output.and_then(|out| {
        let src = out
            .variants
            .last()
            .or_else(|| out.variants.first())
            .map(|v| v.url.clone())?;
        let caption = if !out.credit.is_empty() && !out.rights.is_empty() {
            format!("{} ({})", out.credit, out.rights)
        } else {
            out.credit.clone()
        };
        Some(CoverPhotoView {
            src,
            alt: out.alt.clone(),
            caption,
        })
    });
    let cover_image_url = cover_photo
        .as_ref()
        .map(|c| format!("{trimmed_base}{}", c.src))
        .or_else(|| {
            related_routes
                .first()
                .map(|r| format!("{trimmed_base}/social/routes/{}.png", r.id))
        })
        .or_else(|| Some(format!("{trimmed_base}/social/overview.png")));

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "BlogPosting",
                "headline": strip_markdown_inline(&post.title),
                "description": &post.summary,
                "author": { "@type": "Organization", "name": &author },
                "datePublished": &post.published_on,
                "dateModified": post.updated_on.as_deref().unwrap_or(&post.published_on),
                "url": &canonical_url,
                "image": &cover_image_url,
                "isPartOf": {
                    "@type": "Blog",
                    "name": "Ride Atlas Blog",
                    "url": format!("{trimmed_base}/blog/")
                }
            },
            breadcrumb_list_json_ld(trimmed_base, "Blog", "/blog/", &strip_markdown_inline(&post.title), &canonical_url)
        ]
    }));

    let template = BlogPostTemplate {
        branding: SiteBranding::default(),
        post_id: post.id.clone(),
        title: strip_markdown_inline(&post.title),
        description: post.summary.clone(),
        author,
        reading_time_min,
        canonical_url,
        json_ld,
        kind_label: post.kind.label().to_string(),
        is_announcement: post.kind == PostKind::Announcement,
        draft: post.draft,
        published_on: post.published_on.clone(),
        published_human: format_human_date(&post.published_on),
        updated_human: post.updated_on.as_deref().map(format_human_date),
        updated_on: post.updated_on.clone(),
        cover_photo,
        cover_image_url,
        body_html,
        related_routes,
        related_places,
    };
    template.render()
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn render_blog_rss(production_url: &str, visible_posts: &[BlogPost]) -> String {
    let trimmed_base = production_url.trim_end_matches('/');
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n");
    out.push_str("  <channel>\n");
    out.push_str("    <title>Ride Atlas Blog</title>\n");
    out.push_str(&format!(
        "    <link>{}/blog/</link>\n",
        xml_escape(trimmed_base)
    ));
    out.push_str(&format!(
        "    <atom:link href=\"{}/blog/feed.xml\" rel=\"self\" type=\"application/rss+xml\" />\n",
        xml_escape(trimmed_base)
    ));
    out.push_str("    <description>Announcements, road notices, and ride stories from Ride Atlas.</description>\n");
    out.push_str("    <language>en-us</language>\n");

    for post in visible_posts {
        let post_url = format!("{}/blog/{}/", trimmed_base, post.id);
        out.push_str("    <item>\n");
        out.push_str(&format!(
            "      <title>{}</title>\n",
            xml_escape(&post.title)
        ));
        out.push_str(&format!("      <link>{}</link>\n", xml_escape(&post_url)));
        out.push_str(&format!(
            "      <guid isPermaLink=\"true\">{}</guid>\n",
            xml_escape(&post_url)
        ));
        out.push_str(&format!(
            "      <category>{}</category>\n",
            xml_escape(post.kind.label())
        ));
        out.push_str(&format!(
            "      <description>{}</description>\n",
            xml_escape(&post.summary)
        ));
        out.push_str(&format!(
            "      <pubDate>{}</pubDate>\n",
            xml_escape(&post.published_on)
        ));
        out.push_str("    </item>\n");
    }

    out.push_str("  </channel>\n");
    out.push_str("</rss>\n");
    out
}

#[derive(Template)]
#[template(path = "about.html")]
pub struct AboutPageTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub json_ld: String,
}

#[derive(Template)]
#[template(path = "sources.html")]
pub struct SourcesPageTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub json_ld: String,
}

pub fn render_sources_page(production_url: &str) -> Result<String, askama::Error> {
    render_sources_page_with_branding(production_url, &SiteBranding::default())
}

pub fn render_sources_page_with_branding(
    production_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/sources/");
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebPage",
                "name": "Data Sources & Attribution — Ride Atlas",
                "description": "Official public data sources, licenses, and methodology behind Ride Atlas route telemetry, fuel stops, elevation profiles, road alerts, and FCC cellular dead zones.",
                "url": &canonical_url,
                "isPartOf": {
                    "@type": "WebSite",
                    "name": "Ride Atlas",
                    "url": format!("{trimmed_base}/")
                }
            },
            section_breadcrumb_json_ld(trimmed_base, "Data Sources", &canonical_url)
        ]
    }));
    let template = SourcesPageTemplate {
        branding: branding.clone(),
        canonical_url,
        json_ld,
    };
    template.render()
}

pub fn render_about_page(production_url: &str) -> Result<String, askama::Error> {
    render_about_page_with_branding(production_url, &SiteBranding::default())
}

pub fn render_about_page_with_branding(
    production_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/about/");
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "AboutPage",
                "name": format!("About {}", branding.site_title),
                "description": format!("About {}: a curated open-source collection of paved motorcycle routes in {}.", branding.site_title, branding.region_description),
                "url": &canonical_url,
                "isPartOf": {
                    "@type": "WebSite",
                    "name": "Ride Atlas",
                    "url": format!("{trimmed_base}/")
                }
            },
            section_breadcrumb_json_ld(trimmed_base, "About", &canonical_url)
        ]
    }));
    let template = AboutPageTemplate {
        branding: branding.clone(),
        canonical_url,
        json_ld,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "alerts.html")]
pub struct AlertsPageTemplate<'a> {
    pub branding: SiteBranding,
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: String,
    pub social_image_url: String,
    pub preview_image_url: String,
    pub image_alt: &'a str,
    pub json_ld: String,
    pub advisories: &'a [ResolvedRoadAdvisory],
}

pub fn render_alerts_page(
    production_url: &str,
    advisories: &[ResolvedRoadAdvisory],
) -> Result<String, askama::Error> {
    render_alerts_page_with_branding(
        production_url,
        advisories,
        "/social/alerts.jpg",
        &SiteBranding::default(),
    )
}

pub fn render_alerts_page_with_branding(
    production_url: &str,
    advisories: &[ResolvedRoadAdvisory],
    preview_image_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/alerts/");
    let social_image_url = format!("{trimmed_base}/social/alerts.png");
    let title = "Central Texas Road Alerts & Closures";
    let description = "Live TxDOT DriveTexas road work, chip seal, and curated Hill Country county road closures on the Ride Atlas motorcycle map.";
    let image_alt = "Central Texas motorcycle route map with road alert locations marked across the Hill Country";
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebPage",
                "name": title,
                "description": description,
                "url": &canonical_url,
                "isPartOf": {
                    "@type": "WebSite",
                    "name": "Ride Atlas",
                    "url": format!("{trimmed_base}/")
                }
            },
            section_breadcrumb_json_ld(trimmed_base, "Road Alerts", &canonical_url)
        ]
    }));

    let template = AlertsPageTemplate {
        branding: branding.clone(),
        title,
        description,
        canonical_url,
        social_image_url,
        preview_image_url: preview_image_url.to_string(),
        image_alt,
        json_ld,
        advisories,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "how_to_use_gpx.html")]
pub struct HowToUseGpxTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub json_ld: String,
}

pub fn render_how_to_use_gpx_page_with_branding(
    production_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/how-to-use-gpx/");
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "HowTo",
                "name": "How to Use GPX Files from Ride Atlas",
                "description": "Import free Ride Atlas GPX motorcycle tracks and shaping-point routes into Garmin, BMW, TomTom, Harley-Davidson Ride Planner, Scenic, Kurviger, Calimoto, Rever, OsmAnd, and Gaia GPS.",
                "url": &canonical_url
            },
            section_breadcrumb_json_ld(trimmed_base, "How to use GPX", &canonical_url)
        ]
    }));
    HowToUseGpxTemplate {
        branding: branding.clone(),
        canonical_url,
        json_ld,
    }
    .render()
}

#[derive(Template)]
#[template(path = "404.html")]
pub struct NotFoundPageTemplate {
    pub branding: SiteBranding,
}

pub fn render_not_found_page() -> Result<String, askama::Error> {
    render_not_found_page_with_branding(&SiteBranding::default())
}

pub fn render_not_found_page_with_branding(
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    NotFoundPageTemplate {
        branding: branding.clone(),
    }
    .render()
}

#[derive(Template)]
#[template(path = "links.html")]
pub struct LinksPageTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub json_ld: String,
}

pub fn render_links_page_with_branding(
    production_url: &str,
    branding: &SiteBranding,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/links/");
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "CollectionPage",
                "name": "Rider Links — Ride Atlas",
                "description": "Curated links to motorcycle route planners, Texas riding forums, blogs, and official road and park guides.",
                "url": &canonical_url
            },
            section_breadcrumb_json_ld(trimmed_base, "Rider Links", &canonical_url)
        ]
    }));
    LinksPageTemplate {
        branding: branding.clone(),
        canonical_url,
        json_ld,
    }
    .render()
}

#[derive(Template)]
#[template(path = "bookmarks.html")]
pub struct BookmarksPageTemplate {
    pub branding: SiteBranding,
    pub canonical_url: String,
    pub thumbs_json: String,
}

pub fn render_bookmarks_page_with_branding(
    production_url: &str,
    branding: &SiteBranding,
    thumbs_json: &str,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/bookmarks/");
    BookmarksPageTemplate {
        branding: branding.clone(),
        canonical_url,
        thumbs_json: thumbs_json.replace("</", "<\\/"),
    }
    .render()
}

fn push_sitemap_url(out: &mut String, loc: &str, lastmod: Option<&str>) {
    if let Some(date) = lastmod.filter(|d| !d.is_empty()) {
        out.push_str("  <url>\n");
        out.push_str(&format!("    <loc>{loc}</loc>\n"));
        out.push_str(&format!("    <lastmod>{date}</lastmod>\n"));
        out.push_str("  </url>\n");
    } else {
        out.push_str(&format!("  <url><loc>{loc}</loc></url>\n"));
    }
}

/// Generate sitemap.xml for all catalog objects.
/// Uses authored `updated_on` only; omits lastmod when no date is supplied.
pub fn generate_sitemap(base_url: &str, objects: &[CatalogObject]) -> String {
    generate_sitemap_with_sections(base_url, objects, &[], &[])
}

pub fn generate_sitemap_with_posts(
    base_url: &str,
    objects: &[CatalogObject],
    visible_posts: &[BlogPost],
) -> String {
    generate_sitemap_with_sections(base_url, objects, visible_posts, &[])
}

/// Generate sitemap.xml with deterministic section `<lastmod>` dates derived
/// strictly from authored `updated_on` / `published_on` / `verified_on` dates.
pub fn generate_sitemap_with_sections(
    base_url: &str,
    objects: &[CatalogObject],
    visible_posts: &[BlogPost],
    advisories: &[ResolvedRoadAdvisory],
) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    let trimmed_base = base_url.trim_end_matches('/');

    let routes_lastmod = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .filter_map(|o| o.updated_on.as_deref())
        .filter(|d| !d.is_empty())
        .max();
    let places_lastmod = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .filter_map(|o| o.updated_on.as_deref())
        .filter(|d| !d.is_empty())
        .max();
    let objects_lastmod = objects
        .iter()
        .filter_map(|o| o.updated_on.as_deref())
        .filter(|d| !d.is_empty())
        .max();
    let blog_lastmod = visible_posts
        .iter()
        .map(|p| p.updated_on.as_deref().unwrap_or(&p.published_on))
        .filter(|d| !d.is_empty())
        .max();
    let alerts_lastmod = advisories
        .iter()
        .map(|a| a.verified_on.as_str())
        .filter(|d| !d.is_empty())
        .max();
    let map_lastmod = [objects_lastmod, alerts_lastmod]
        .into_iter()
        .flatten()
        .max();
    let home_lastmod = [objects_lastmod, blog_lastmod, alerts_lastmod]
        .into_iter()
        .flatten()
        .max();

    push_sitemap_url(&mut out, &format!("{trimmed_base}/"), home_lastmod);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/map/"), map_lastmod);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/routes/"), routes_lastmod);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/places/"), places_lastmod);
    let total_places = objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .count();
    let total_place_pages = total_places.div_ceil(PLACES_PER_PAGE);
    for page in 2..=total_place_pages {
        push_sitemap_url(
            &mut out,
            &format!("{trimmed_base}/places/page/{page}/"),
            places_lastmod,
        );
    }
    push_sitemap_url(&mut out, &format!("{trimmed_base}/alerts/"), alerts_lastmod);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/blog/"), blog_lastmod);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/about/"), None);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/how-to-use-gpx/"), None);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/links/"), None);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/sources/"), None);
    push_sitemap_url(&mut out, &format!("{trimmed_base}/privacy/"), None);

    for post in visible_posts {
        let post_url = format!("{}/blog/{}/", trimmed_base, post.id);
        let lastmod = post.updated_on.as_deref().unwrap_or(&post.published_on);
        push_sitemap_url(&mut out, &post_url, Some(lastmod));
    }

    for obj in objects {
        let kind_dir = match obj.key.kind {
            ObjectKind::Route => "routes",
            ObjectKind::Road => "roads",
            ObjectKind::Place => "places",
        };
        let page_url = format!("{}/{}/{}/", trimmed_base, kind_dir, obj.key.id);
        push_sitemap_url(&mut out, &page_url, obj.updated_on.as_deref());
    }
    out.push_str("</urlset>\n");
    out
}

/// Generate robots.txt for the static site.
pub fn generate_robots_txt(base_url: &str, is_production: bool) -> String {
    if is_production {
        let trimmed_base = base_url.trim_end_matches('/');
        format!(
            "User-agent: *\nAllow: /\nDisallow: /map/?\nDisallow: /blog/?\nDisallow: /*?kind=\nDisallow: /index.html$\nDisallow: /*/index.html$\n\nSitemap: {trimmed_base}/sitemap.xml\n"
        )
    } else {
        "User-agent: *\nDisallow: /\n".to_string()
    }
}
