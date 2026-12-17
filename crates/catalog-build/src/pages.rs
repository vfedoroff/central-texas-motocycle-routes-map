use askama::Template;
use catalog_model::{
    BlogPost, CatalogObject, CatalogPayload, NavigationMode, ObjectDetail, ObjectKind, OutputPhoto,
    PostKind, ResolvedRoadAdvisory, RouteType,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, html};
use serde_json::{Value, json};
use url::Url;

pub const SITE_CSS: &str = include_str!("../assets/site.css");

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

#[derive(Clone, Debug)]
pub struct FeaturedRouteCard {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category: String,
    pub color: String,
    pub distance_label: String,
    pub route_type_label: String,
    pub map_url: String,
    pub image_url: String,
}

#[derive(Clone, Debug)]
pub struct PostCardView {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub published_on: String,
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
    pub map_url: String,
}

#[derive(Clone, Debug)]
pub struct CoverPhotoView {
    pub src: String,
    pub alt: String,
    pub caption: String,
}

fn post_to_card(post: &BlogPost) -> PostCardView {
    PostCardView {
        id: post.id.clone(),
        title: post.title.clone(),
        summary: post.summary.clone(),
        published_on: post.published_on.clone(),
        kind_slug: post.kind.to_string(),
        kind_label: post.kind.label().to_string(),
        is_announcement: post.kind == PostKind::Announcement,
        pinned: post.pinned,
        draft: post.draft,
        url: format!("/blog/{}/", post.id),
        related_count: post.related_routes.len(),
    }
}

fn route_to_featured_card(obj: &CatalogObject) -> Option<FeaturedRouteCard> {
    if let CatalogPayload::Route {
        category,
        color,
        distance_mi,
        route_type,
        ..
    } = &obj.payload
    {
        let route_type_label = match route_type {
            RouteType::Loop => "Loop".to_string(),
            RouteType::Corridor => "Corridor".to_string(),
        };
        Some(FeaturedRouteCard {
            id: obj.key.id.clone(),
            title: obj.title.clone(),
            summary: obj.summary.clone(),
            category: category.clone(),
            color: color.clone(),
            distance_label: format!("{:.1} mi", distance_mi),
            route_type_label,
            map_url: format!("/map/?kind=route&id={}", obj.key.id),
            image_url: format!("/social/routes/{}.png", obj.key.id),
        })
    } else {
        None
    }
}

#[derive(Template)]
#[template(path = "home.html")]
pub struct HomePageTemplate {
    pub canonical_url: String,
    pub json_ld: String,
    pub route_count: usize,
    pub place_count: usize,
    pub pinned_notice: Option<PostCardView>,
    pub featured_routes: Vec<FeaturedRouteCard>,
    pub recent_posts: Vec<PostCardView>,
}

pub fn render_home_page(
    production_url: &str,
    objects: &[CatalogObject],
    featured_ids: &[String],
    visible_posts: &[BlogPost],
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

    let mut featured_routes = Vec::new();
    for fid in featured_ids {
        if let Some(obj) = objects
            .iter()
            .find(|o| o.key.kind == ObjectKind::Route && o.key.id == *fid)
            && let Some(card) = route_to_featured_card(obj)
        {
            featured_routes.push(card);
        }
    }
    if featured_routes.is_empty() {
        for obj in objects
            .iter()
            .filter(|o| o.key.kind == ObjectKind::Route)
            .take(4)
        {
            if let Some(card) = route_to_featured_card(obj) {
                featured_routes.push(card);
            }
        }
    }

    let pinned_notice = visible_posts
        .iter()
        .find(|p| p.pinned && p.kind == PostKind::Announcement)
        .map(post_to_card);

    let recent_posts: Vec<PostCardView> = visible_posts.iter().take(3).map(post_to_card).collect();

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@type": "WebSite",
        "name": "Ride Atlas",
        "url": &canonical_url,
        "description": "Curated scenic paved motorcycle routes, stops, GPX downloads, and road stories across Central Texas and the Hill Country."
    }));

    let template = HomePageTemplate {
        canonical_url,
        json_ld,
        route_count,
        place_count,
        pinned_notice,
        featured_routes,
        recent_posts,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "blog_index.html")]
pub struct BlogIndexTemplate {
    pub canonical_url: String,
    pub posts: Vec<PostCardView>,
}

pub fn render_blog_index(
    production_url: &str,
    visible_posts: &[BlogPost],
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/blog/");
    let posts: Vec<PostCardView> = visible_posts.iter().map(post_to_card).collect();
    let template = BlogIndexTemplate {
        canonical_url,
        posts,
    };
    template.render()
}

#[derive(Template)]
#[template(path = "blog_post.html")]
pub struct BlogPostTemplate {
    pub title: String,
    pub description: String,
    pub canonical_url: String,
    pub json_ld: String,
    pub kind_label: String,
    pub is_announcement: bool,
    pub draft: bool,
    pub published_on: String,
    pub updated_on: Option<String>,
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

    let related_routes: Vec<FeaturedRouteCard> = post
        .related_routes
        .iter()
        .filter_map(|rid| {
            objects
                .iter()
                .find(|o| o.key.kind == ObjectKind::Route && o.key.id == *rid)
                .and_then(route_to_featured_card)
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
                    title: o.title.clone(),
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
        .map(|c| format!("{trimmed_base}{}", c.src));

    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@type": "BlogPosting",
        "headline": &post.title,
        "description": &post.summary,
        "datePublished": &post.published_on,
        "dateModified": post.updated_on.as_deref().unwrap_or(&post.published_on),
        "url": &canonical_url,
        "isPartOf": {
            "@type": "Blog",
            "name": "Ride Atlas Blog",
            "url": format!("{trimmed_base}/blog/")
        }
    }));

    let template = BlogPostTemplate {
        title: post.title.clone(),
        description: post.summary.clone(),
        canonical_url,
        json_ld,
        kind_label: post.kind.label().to_string(),
        is_announcement: post.kind == PostKind::Announcement,
        draft: post.draft,
        published_on: post.published_on.clone(),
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
    pub canonical_url: String,
}

pub fn render_about_page(production_url: &str) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let template = AboutPageTemplate {
        canonical_url: format!("{trimmed_base}/about/"),
    };
    template.render()
}

#[derive(Template)]
#[template(path = "alerts.html")]
pub struct AlertsPageTemplate<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub canonical_url: String,
    pub social_image_url: String,
    pub image_alt: &'a str,
    pub json_ld: String,
    pub advisories: &'a [ResolvedRoadAdvisory],
}

pub fn render_alerts_page(
    production_url: &str,
    advisories: &[ResolvedRoadAdvisory],
) -> Result<String, askama::Error> {
    let trimmed_base = production_url.trim_end_matches('/');
    let canonical_url = format!("{trimmed_base}/alerts/");
    let social_image_url = format!("{trimmed_base}/social/alerts.png");
    let title = "Central Texas Road Alerts & Closures";
    let description = "Live TxDOT DriveTexas road work, chip seal, and curated Hill Country county road closures on the Ride Atlas motorcycle map.";
    let image_alt = "Central Texas motorcycle route map with road alert locations marked across the Hill Country";
    let json_ld = serialize_json_ld(&json!({
        "@context": "https://schema.org",
        "@type": "WebPage",
        "name": title,
        "description": description,
        "url": canonical_url,
        "isPartOf": {
            "@type": "WebSite",
            "name": "Ride Atlas",
            "url": format!("{trimmed_base}/")
        }
    }));

    let template = AlertsPageTemplate {
        title,
        description,
        canonical_url,
        social_image_url,
        image_alt,
        json_ld,
        advisories,
    };
    template.render()
}

/// Generate sitemap.xml for all catalog objects.
/// Uses authored `updated_on` only; omits lastmod when no date is supplied.
pub fn generate_sitemap(base_url: &str, objects: &[CatalogObject]) -> String {
    generate_sitemap_with_posts(base_url, objects, &[])
}

pub fn generate_sitemap_with_posts(
    base_url: &str,
    objects: &[CatalogObject],
    visible_posts: &[BlogPost],
) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    let trimmed_base = base_url.trim_end_matches('/');

    out.push_str(&format!("  <url><loc>{}/</loc></url>\n", trimmed_base));
    out.push_str(&format!("  <url><loc>{}/map/</loc></url>\n", trimmed_base));
    out.push_str(&format!(
        "  <url><loc>{}/alerts/</loc></url>\n",
        trimmed_base
    ));
    out.push_str(&format!("  <url><loc>{}/blog/</loc></url>\n", trimmed_base));
    out.push_str(&format!(
        "  <url><loc>{}/about/</loc></url>\n",
        trimmed_base
    ));
    out.push_str(&format!(
        "  <url><loc>{}/privacy/</loc></url>\n",
        trimmed_base
    ));

    for post in visible_posts {
        let post_url = format!("{}/blog/{}/", trimmed_base, post.id);
        out.push_str("  <url>\n");
        out.push_str(&format!("    <loc>{}</loc>\n", post_url));
        let lastmod = post.updated_on.as_deref().unwrap_or(&post.published_on);
        out.push_str(&format!("    <lastmod>{}</lastmod>\n", lastmod));
        out.push_str("  </url>\n");
    }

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
