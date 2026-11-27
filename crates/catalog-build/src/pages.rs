use askama::Template;
use catalog_model::{CatalogObject, NavigationMode, ObjectDetail, ObjectKind, RouteType};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, html};
use serde_json::{Value, json};
use url::Url;

fn serialize_json_ld(value: &Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/")
}

fn breadcrumb_list_json_ld(
    base_url: &str,
    section_label: &str,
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
                "item": format!("{trimmed_base}/")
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

#[derive(Template)]
#[template(path = "route.html")]
pub struct RoutePageTemplate<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub social_image_url: String,
    pub json_ld: String,
    pub detail: &'a ObjectDetail,
    pub note_html: String,
    pub development_preview: bool,
}

#[derive(Template)]
#[template(path = "road.html")]
pub struct RoadPageTemplate<'a> {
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
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub json_ld: String,
    pub detail: &'a ObjectDetail,
    pub note_html: String,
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
            breadcrumb_list_json_ld(trimmed_base, "Routes", &detail.title, &canonical_url)
        ]
    }));

    let template = RoutePageTemplate {
        title: &detail.title,
        description: &detail.summary,
        canonical_url: &canonical_url,
        social_image_url,
        json_ld,
        detail,
        note_html,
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
            breadcrumb_list_json_ld(trimmed_base, "Roads", &detail.title, &canonical_url)
        ]
    }));

    let template = RoadPageTemplate {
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
    let note_html = if let Some(note) = &detail.author_note {
        render_markdown(&note.text)
    } else {
        String::new()
    };

    let trimmed_base = base_url.trim_end_matches('/');
    let canonical_url = format!("{}/places/{}/", trimmed_base, detail.key.id);

    let mut place = serde_json::Map::new();
    place.insert("@type".into(), json!("TouristAttraction"));
    place.insert("name".into(), json!(&detail.title));
    place.insert("description".into(), json!(&detail.summary));
    place.insert("url".into(), json!(&canonical_url));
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
                "streetAddress": addr
            }),
        );
    }

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            Value::Object(place),
            breadcrumb_list_json_ld(trimmed_base, "Places", &detail.title, &canonical_url)
        ]
    }));

    let template = PlacePageTemplate {
        title: &detail.title,
        description: &detail.summary,
        canonical_url: &canonical_url,
        json_ld,
        detail,
        note_html,
        development_preview,
    };

    template.render()
}

#[derive(Template)]
#[template(path = "root_map.html")]
pub struct RootMapTemplate<'a> {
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
    let canonical_url = format!("{trimmed_base}/");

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

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebSite",
                "name": "Ride Atlas",
                "url": &canonical_url,
                "description": "Curated scenic motorcycle routes, paved roads, and destinations in Central Texas and Hill Country."
            },
            {
                "@type": "CollectionPage",
                "name": "Ride Atlas — Central Texas Motorcycle Routes",
                "url": &canonical_url,
                "about": "Central Texas and Hill Country motorcycle routes, scenic roads, and riding destinations."
            }
        ]
    }));

    let template = RootMapTemplate {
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
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: &'a str,
    pub production_url: &'a str,
    pub development_preview: bool,
}

pub fn render_privacy_page(
    production_url: &str,
    development_preview: bool,
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{}/privacy/", trimmed_base);
    let template = PrivacyPageTemplate {
        title: "Privacy Policy",
        description: "Privacy policy and analytics disclosure for Ride Atlas.",
        canonical_url: &canonical_url,
        production_url: trimmed_base,
        development_preview,
    };
    template.render()
}

/// Generate sitemap.xml for all catalog objects.
/// Uses authored `updated_on` only; omits lastmod when no date is supplied.
pub fn generate_sitemap(base_url: &str, objects: &[CatalogObject]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    let trimmed_base = base_url.trim_end_matches('/');

    out.push_str(&format!("  <url><loc>{}/</loc></url>\n", trimmed_base));
    out.push_str(&format!(
        "  <url><loc>{}/privacy/</loc></url>\n",
        trimmed_base
    ));

    for obj in objects {
        let kind_dir = match obj.key.kind {
            ObjectKind::Route => "routes",
            ObjectKind::Road => "roads",
            ObjectKind::Place => "places",
        };
        let page_url = format!("{}/{}/{}/", trimmed_base, kind_dir, obj.key.id);
        out.push_str("  <url>\n");
        out.push_str(&format!("    <loc>{}</loc>\n", page_url));
        if let Some(updated_on) = &obj.updated_on {
            out.push_str(&format!("    <lastmod>{}</lastmod>\n", updated_on));
        }
        out.push_str("  </url>\n");
    }
    out.push_str("</urlset>\n");
    out
}

/// Generate robots.txt for the static site.
pub fn generate_robots_txt(base_url: &str, is_production: bool) -> String {
    if is_production {
        let trimmed_base = base_url.trim_end_matches('/');
        format!("User-agent: *\nAllow: /\n\nSitemap: {trimmed_base}/sitemap.xml\n")
    } else {
        "User-agent: *\nDisallow: /\n".to_string()
    }
}
