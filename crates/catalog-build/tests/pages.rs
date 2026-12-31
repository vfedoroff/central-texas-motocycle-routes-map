use catalog_build::pages::{
    FeaturedRouteCard, PlaceRouteLink, nearby_places_for_place, render_about_page,
    render_blog_index, render_not_found_page, render_place_page_with_context,
    render_place_page_with_preview, render_place_page_with_routes, render_privacy_page,
    render_road_page_with_preview, render_root_map, render_route_page_with_preview,
    render_route_page_with_related,
};
use catalog_build::{
    SiteBranding, generate_sitemap, generate_sitemap_with_sections, is_safe_link,
    render_about_page_with_branding, render_alerts_page, render_home_page,
    render_home_page_with_branding, render_markdown, render_place_page, render_places_index,
    render_route_page, render_routes_index,
};
use catalog_model::{
    AuthorNote, BlogPost, CatalogObject, CatalogPayload, NearbyPlace, ObjectDetail, ObjectKey,
    ObjectKind, PlaceCategory, PostKind, Recommendation, RelatedObject, ResolvedRoadAdvisory,
    RouteType, Source, StopDetail, VisitStatus,
};

#[test]
fn test_markdown_raw_html_dropped() {
    let md = "Hello <script>alert('xss')</script> world <div style='color:red'>test</div>!";
    let html = render_markdown(md);
    assert!(!html.contains("<script>"));
    assert!(!html.contains("</script>"));
    assert!(!html.contains("<div"));
    assert!(!html.contains("</div>"));
    assert!(html.contains("Hello"));
    assert!(html.contains("world"));

    // Block HTML script is completely omitted
    let block_md = "<script>\nalert('block_xss');\n</script>";
    let block_html = render_markdown(block_md);
    assert!(!block_html.contains("<script>"));
    assert!(!block_html.contains("alert('block_xss')"));
}

#[test]
fn test_markdown_images_dropped() {
    let md = "Here is an image: ![Attack](https://evil.com/tracker.png) and text.";
    let html = render_markdown(md);
    assert!(!html.contains("<img"));
    assert!(!html.contains("https://evil.com/tracker.png"));
    assert!(html.contains("Here is an image:"));
    assert!(html.contains("and text."));
}

#[test]
fn test_markdown_unsafe_links_blocked() {
    // javascript: URL
    let md_js = "[Click](javascript:alert(1))";
    let html_js = render_markdown(md_js);
    assert!(!html_js.contains("javascript:alert(1)"));

    // data: URL
    let md_data = "[Click](data:text/html,<script>alert(1)</script>)";
    let html_data = render_markdown(md_data);
    assert!(!html_data.contains("data:text/html"));

    // protocol-relative URL
    let md_proto = "[Click](//attacker.com/evil)";
    let html_proto = render_markdown(md_proto);
    assert!(!html_proto.contains("//attacker.com/evil"));

    // credentials in URL
    let md_creds = "[Click](http://user:pass@example.com/secret)";
    let html_creds = render_markdown(md_creds);
    assert!(!html_creds.contains("user:pass@"));

    // Valid safe links
    let md_safe = "[Safe](https://example.org/path) and [Relative](/routes/test/index.html)";
    let html_safe = render_markdown(md_safe);
    assert!(html_safe.contains("href=\"https://example.org/path\""));
    assert!(html_safe.contains("href=\"/routes/test/index.html\""));
}

#[test]
fn test_markdown_fenced_code_escaped() {
    let md = "```html\n<script>alert('code')</script>\n```";
    let html = render_markdown(md);
    assert!(!html.contains("<script>alert('code')</script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&lt;/script&gt;"));
    assert!(html.contains("<pre><code"));
}

#[test]
fn test_is_safe_link_logic() {
    assert!(is_safe_link("/routes/my-route/index.html"));
    assert!(is_safe_link("https://example.com/page"));
    assert!(is_safe_link("http://example.com/page"));

    assert!(!is_safe_link("//attacker.com"));
    assert!(!is_safe_link("javascript:void(0)"));
    assert!(!is_safe_link("data:image/svg+xml,..."));
    assert!(!is_safe_link("vbscript:msgbox"));
    assert!(!is_safe_link("http://admin:secret@example.com"));
}

#[test]
fn test_route_without_optional_content() {
    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "minimal-route".into(),
        },
        title: "Minimal Route".into(),
        summary: "Just a plain route".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.0, 30.0, -98.0, 30.0],
        coordinates: None,
        category: Some("Twisties & Canyons".into()),
        color: Some("#e74c3c".into()),
        distance_mi: Some(15.0),
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: Some(vec!["Start".into(), "End".into()]),
        via: Some("FM 1431".into()),
        route_type: Some(RouteType::Loop),
        start_label: None,
        place_category: None,
        address: None,
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: Some("/data/geometry/routes/minimal-route.geojson".into()),
        gpx_url: Some("/downloads/routes/minimal-route.gpx".into()),
        gpx_route_url: Some("/downloads/routes/minimal-route-route.gpx".into()),
    };

    let html = render_route_page(&detail, "https://rideatlas.org").expect("render route");
    assert!(!html.contains("unverified route"));
    assert!(
        !render_route_page_with_preview(&detail, "https://rideatlas.org", true)
            .unwrap()
            .contains("unverified route")
    );

    // Title, description, canonical, JSON-LD
    assert!(html.contains("<title>Ride Atlas — Minimal Route</title>"));
    assert!(
        html.contains(
            "<link rel=\"canonical\" href=\"https://rideatlas.org/routes/minimal-route/\">"
        )
    );
    assert!(html.contains("<meta name=\"description\" content=\"Just a plain route\">"));
    assert!(html.contains("application/ld+json"));
    assert!(html.contains("TouristAttraction"));
    assert!(html.contains("BreadcrumbList"));

    // Working map/GPX download links and no JS redirect
    assert!(!html.contains("window.location.replace"));
    assert!(html.contains("Open on map"));
    assert!(html.contains("/map/?kind=route&amp;id=minimal-route"));
    assert!(html.contains("https://rideatlas.org/routes/"));
    assert!(html.contains("href=\"/downloads/routes/minimal-route.gpx\""));
    assert!(html.contains("/app/analytics-adapter.js"));
    assert!(html.contains("data-analytics-event=\"catalog_gpx_download\""));
    assert!(html.contains("data-analytics-event=\"catalog_open_map_click\""));
    assert!(html.contains("data-analytics-event=\"catalog_share\""));
    assert!(html.contains("href=\"/data/geometry/routes/minimal-route.geojson\""));

    // Negative assertions: no Ride notes heading, no Route stops heading, no Near this route heading
    assert!(!html.contains("Ride notes"));
    assert!(!html.contains("Route stops"));
    assert!(!html.contains("Near this route"));
    assert!(!html.contains("<section class=\"ride-notes\">"));
    assert!(!html.contains("<section class=\"route-stops\">"));
    assert!(!html.contains("<section class=\"nearby-places\">"));
}

#[test]
fn test_route_with_optional_content_and_places() {
    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "full-route".into(),
        },
        title: "Full Route".into(),
        summary: "A route with all bells and whistles".into(),
        body_html: "<p>Rendered description</p>".into(),
        body_markdown: String::new(),
        tags: vec!["scenic".into()],
        sources: vec![Source {
            title: "Texas Highways".into(),
            url: "https://texashighways.com".into(),
            accessed_on: "2026-10-07".into(),
        }],
        photos: vec![],
        related: vec![RelatedObject {
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "overlook".into(),
            },
            title: "Scenic Overlook".into(),
            page_url: "/places/overlook/index.html".into(),
        }],
        stops: vec![StopDetail {
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "historic-gas-station".into(),
            },
            title: "Historic Gas Station".into(),
            page_url: "/places/historic-gas-station/index.html".into(),
            coordinates: [-98.1, 30.2],
            note: Some("Great retro diner attached".into()),
        }],
        nearby_places: vec![NearbyPlace {
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "craft-bakery".into(),
            },
            title: "Craft Bakery".into(),
            page_url: "/places/craft-bakery/index.html".into(),
            coordinates: [-98.12, 30.22],
            distance_m: 800.0,
        }],
        bounds: [-98.2, 30.1, -98.0, 30.3],
        coordinates: None,
        category: Some("Lakes & Rivers".into()),
        color: Some("#2980b9".into()),
        distance_mi: Some(42.5),
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: Some(vec!["A".into(), "B".into()]),
        via: Some("RM 962".into()),
        route_type: Some(RouteType::Loop),
        start_label: None,
        surface_kind: None,
        estimated_ride_time_min: None,
        town: None,
        nearby_routes: Vec::new(),
        place_category: None,
        address: None,
        photos_url: None,

        hours: None,

        phone: None,

        website: None,
        author_note: Some(AuthorNote {
            visit_status: VisitStatus::Visited,
            visited_on: Some("2026-05-15".into()),
            recommendation: Some(Recommendation::Recommend),
            text: "Amazing sweepers in spring.".into(),
            updated_on: "2026-05-16".into(),
        }),
        navigation_links: vec![],
        geometry_url: Some("/data/geometry/routes/full-route.geojson".into()),
        gpx_url: Some("/downloads/routes/full-route.gpx".into()),
        gpx_route_url: Some("/downloads/routes/full-route-route.gpx".into()),
    };

    let html = render_route_page(&detail, "https://rideatlas.org").expect("render route");

    // Headings
    assert!(html.contains("<h2>Ride notes</h2>"));
    assert!(html.contains("<strong>Visit status:</strong> visited"));
    assert!(html.contains("<strong>Recommendation:</strong> recommend"));
    assert!(html.contains("<strong>Visited on:</strong> 2026-05-15"));
    assert!(html.contains("Amazing sweepers in spring."));

    // Stops with optional note
    assert!(html.contains("<h2>Route stops</h2>"));
    assert!(html.contains("Historic Gas Station"));
    assert!(html.contains("Great retro diner attached"));

    // Nearby places without repeated "(proximity)" suffix per item
    assert!(html.contains("<h2>Near this route</h2>"));
    assert!(html.contains("Craft Bakery"));
    assert!(!html.contains("(proximity)"));

    // Sources and related
    assert!(html.contains("Texas Highways"));
    assert!(html.contains("Scenic Overlook"));
}

#[test]
fn test_place_without_photos_rendered_cleanly() {
    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Place,
            id: "peaceful-park".into(),
        },
        title: "Peaceful Park".into(),
        summary: "A quiet shaded roadside park".into(),
        body_html: "<p>Shady trees and picnic tables.</p>".into(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.5, 30.5, -98.5, 30.5],
        coordinates: Some([-98.5, 30.5]),
        category: None,
        color: None,
        distance_mi: None,
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: None,
        start_label: None,
        place_category: Some(PlaceCategory::Landmark),
        address: Some("123 Country Rd, TX".into()),
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: None,
        gpx_url: None,
        gpx_route_url: None,
    };

    let html = render_place_page(&detail, "https://rideatlas.org").expect("render place");
    assert!(!html.contains("unverified route"));
    assert!(
        !render_place_page_with_preview(&detail, "https://rideatlas.org", true)
            .unwrap()
            .contains("unverified route")
    );
    let mut road = detail.clone();
    road.key.kind = ObjectKind::Road;
    assert!(
        !render_road_page_with_preview(&road, "https://rideatlas.org", false)
            .unwrap()
            .contains("unverified route")
    );
    assert!(
        !render_road_page_with_preview(&road, "https://rideatlas.org", true)
            .unwrap()
            .contains("unverified route")
    );
    assert!(html.contains("<title>Ride Atlas — Peaceful Park</title>"));
    assert!(html.contains("property=\"og:title\" content=\"Peaceful Park\""));
    assert!(html.contains("name=\"twitter:card\" content=\"summary\""));
    assert!(html.contains("application/ld+json"));
    assert!(html.contains("123 Country Rd, TX"));
    assert!(html.contains("Landmark"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("Ride notes"));
    assert!(html.contains("/app/analytics-adapter.js"));
    assert!(html.contains("data-analytics-event=\"catalog_open_map_click\""));
    assert!(html.contains("data-analytics-event=\"catalog_share\""));
}

#[test]
fn test_sitemap_generation_authored_dates_only() {
    let objects = vec![
        CatalogObject {
            schema_version: 1,
            source_path: "content/routes/route-a.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "route-a".into(),
            },
            title: "Route A".into(),
            summary: "Route with date".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: Some("2026-09-01".into()),
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Twisties & Canyons".into(),
                color: "#e74c3c".into(),
                distance_mi: 20.0,
                waypoints: vec![],
                via: "Via".into(),
                geometry_path: "".into(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: None,
        },
        CatalogObject {
            schema_version: 1,
            source_path: "content/places/place-b.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "place-b".into(),
            },
            title: "Place B".into(),
            summary: "Place without date".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None, // No updated_on
            author_note: None,
            payload: CatalogPayload::Place {
                place_category: PlaceCategory::Viewpoint,
                coordinates: [-98.0, 30.0],
                address: None,
                photos_url: None,

                hours: None,

                phone: None,

                website: None,
                google_place_id: None,
            },
            geometry: None,
        },
    ];

    let sitemap = generate_sitemap("https://rideatlas.org", &objects);

    let url_chunk = |loc: &str| {
        sitemap
            .split("<url>")
            .find(|chunk| chunk.contains(&format!("<loc>{loc}</loc>")))
            .unwrap_or_else(|| panic!("missing sitemap entry for {loc}"))
    };

    assert!(url_chunk("https://rideatlas.org/").contains("<lastmod>2026-09-01</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/map/").contains("<lastmod>2026-09-01</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/routes/").contains("<lastmod>2026-09-01</lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/places/").contains("<lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/alerts/").contains("<lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/blog/").contains("<lastmod>"));
    assert!(
        url_chunk("https://rideatlas.org/routes/route-a/")
            .contains("<lastmod>2026-09-01</lastmod>")
    );
    assert!(!url_chunk("https://rideatlas.org/places/place-b/").contains("<lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/privacy/").contains("<lastmod>"));
}

#[test]
fn test_sitemap_section_lastmod_from_authored_dates() {
    let objects = vec![
        CatalogObject {
            schema_version: 1,
            source_path: "content/routes/r1.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "r1".into(),
            },
            title: "Route 1".into(),
            summary: "s".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: Some("2026-08-15".into()),
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Twisties & Canyons".into(),
                color: "#e74c3c".into(),
                distance_mi: 10.0,
                waypoints: vec![],
                via: "Via".into(),
                geometry_path: "".into(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: None,
        },
        CatalogObject {
            schema_version: 1,
            source_path: "content/places/p1.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "p1".into(),
            },
            title: "Place 1".into(),
            summary: "s".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: Some("2026-09-20".into()),
            author_note: None,
            payload: CatalogPayload::Place {
                place_category: PlaceCategory::Viewpoint,
                coordinates: [-98.0, 30.0],
                address: None,
                photos_url: None,
                hours: None,
                phone: None,
                website: None,
                google_place_id: None,
            },
            geometry: None,
        },
    ];
    let posts = vec![
        BlogPost {
            schema_version: 1,
            id: "post-1".into(),
            source_path: "content/posts/post-1.md".into(),
            kind: PostKind::Story,
            title: "Post 1".into(),
            summary: "s".into(),
            author: None,
            published_on: "2026-10-01".into(),
            updated_on: None,
            pinned: false,
            expires_on: None,
            draft: false,
            cover_photo: None,
            related_routes: vec![],
            related_places: vec![],
            tags: vec![],
            body_markdown: String::new(),
        },
        BlogPost {
            schema_version: 1,
            id: "post-2".into(),
            source_path: "content/posts/post-2.md".into(),
            kind: PostKind::Announcement,
            title: "Post 2".into(),
            summary: "s".into(),
            author: None,
            published_on: "2026-10-05".into(),
            updated_on: Some("2026-11-12".into()),
            pinned: false,
            expires_on: None,
            draft: false,
            cover_photo: None,
            related_routes: vec![],
            related_places: vec![],
            tags: vec![],
            body_markdown: String::new(),
        },
    ];
    let advisories = vec![ResolvedRoadAdvisory {
        id: "adv-1".into(),
        road: "FM 1".into(),
        kind: "Z".into(),
        severity: "high".into(),
        seal: false,
        from: "".into(),
        to: "".into(),
        desc: "Closed".into(),
        detour: false,
        lat: Some(30.0),
        lon: Some(-98.0),
        route_ids: vec![],
        source: "manual".into(),
        source_label: "County".into(),
        source_url: None,
        verified_on: "2026-10-25".into(),
        valid_until: "2026-11-25".into(),
    }];

    let sitemap =
        generate_sitemap_with_sections("https://rideatlas.org", &objects, &posts, &advisories);
    let url_chunk = |loc: &str| {
        sitemap
            .split("<url>")
            .find(|chunk| chunk.contains(&format!("<loc>{loc}</loc>")))
            .unwrap_or_else(|| panic!("missing sitemap entry for {loc}"))
    };

    assert!(url_chunk("https://rideatlas.org/").contains("<lastmod>2026-11-12</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/map/").contains("<lastmod>2026-10-25</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/routes/").contains("<lastmod>2026-08-15</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/places/").contains("<lastmod>2026-09-20</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/alerts/").contains("<lastmod>2026-10-25</lastmod>"));
    assert!(url_chunk("https://rideatlas.org/blog/").contains("<lastmod>2026-11-12</lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/about/").contains("<lastmod>"));
    assert!(!url_chunk("https://rideatlas.org/privacy/").contains("<lastmod>"));
}

#[test]
fn test_privacy_page_rendering() {
    let html = catalog_build::pages::render_privacy_page(
        "https://central-texas-routes-map.netlify.app",
        false,
    )
    .expect("render privacy page");

    assert!(html.contains("<h1>Privacy Policy</h1>"));
    assert!(html.contains("page_view"));
    assert!(html.contains("catalog_object_open"));
    assert!(html.contains("catalog_filter_apply"));
    assert!(html.contains("catalog_search_empty"));
    assert!(html.contains("catalog_maps_click"));
    assert!(html.contains("catalog_gpx_download"));
    assert!(html.contains("catalog_share"));
    assert!(html.contains("catalog_open_map_click"));
    assert!(html.contains("catalog_analytics_consent"));
    assert!(html.contains("btn-allow-consent"));
    assert!(html.contains("btn-decline-consent"));
    assert!(html.contains("/app/analytics-adapter.js"));
}

#[test]
fn test_robots_txt_generation() {
    let prod = catalog_build::generate_robots_txt("https://rideatlas.org/", true);
    assert!(prod.contains("Allow: /"));
    assert!(prod.contains("Disallow: /map/?"));
    assert!(prod.contains("Disallow: /blog/?"));
    assert!(prod.contains("Disallow: /*?kind="));
    assert!(prod.contains("Disallow: /index.html$"));
    assert!(prod.contains("Disallow: /*/index.html$"));
    assert!(prod.contains("Sitemap: https://rideatlas.org/sitemap.xml"));

    let dev = catalog_build::generate_robots_txt("https://rideatlas.org/", false);
    assert!(dev.contains("Disallow: /"));
    assert!(!dev.contains("Disallow: /map/?"));
    assert!(!dev.contains("Disallow: /blog/?"));
    assert!(!dev.contains("Disallow: /*?kind="));
    assert!(!dev.contains("Disallow: /index.html$"));
    assert!(!dev.contains("Disallow: /*/index.html$"));
    assert!(!dev.contains("Sitemap:"));
}

#[test]
fn test_route_page_navigation_and_export_disclosure() {
    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "nav-test-route".into(),
        },
        title: "Nav Test Route".into(),
        summary: "A route testing navigation and export disclosure".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.0, 30.0, -98.0, 30.0],
        coordinates: None,
        category: Some("Twisties & Canyons".into()),
        color: Some("#e74c3c".into()),
        distance_mi: Some(45.5),
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: Some(RouteType::Loop),
        start_label: Some("Oatmeal Community Center".into()),
        place_category: None,
        address: None,
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![
            catalog_model::NavigationLink {
                label: "Directions to start of Nav Test Route".into(),
                url: "https://www.google.com/maps/dir/?api=1&destination=30.0,-98.0".into(),
                mode: catalog_model::NavigationMode::Start,
            },
            catalog_model::NavigationLink {
                label: "Stage 1".into(),
                url: "https://www.google.com/maps/dir/?api=1&origin=30.0,-98.0&destination=30.5,-98.5".into(),
                mode: catalog_model::NavigationMode::Stage,
            },
        ],
        geometry_url: Some("/data/geometry/routes/nav-test-route.geojson".into()),
        gpx_url: Some("/downloads/routes/nav-test-route.gpx".into()),
        gpx_route_url: Some("/downloads/routes/nav-test-route-route.gpx".into()),
    };

    let html = render_route_page(&detail, "https://rideatlas.org").expect("render route");

    // Route type and start facts
    assert!(html.contains("<strong>Route type:</strong> Loop"));
    assert!(html.contains("<strong>Starts at:</strong> Oatmeal Community Center"));

    // Navigation section with start and stage links
    assert!(html.contains("Directions to start"));
    assert!(html.contains("Starts at: Oatmeal Community Center"));
    assert!(html.contains("This gets you to the start; it does not follow the full ride."));
    assert!(html.contains("Stage 1"));

    // Export route disclosure
    assert!(html.contains("<details class=\"export-route-disclosure detail-advanced-exports\">"));
    assert!(
        html.contains("<summary class=\"export-route-summary\">Raw map data (GeoJSON)</summary>")
    );
    assert!(html.contains("Download GPX"));
    assert!(html.contains("Download GeoJSON"));
}

#[test]
fn test_route_page_has_top_gpx_and_share_ride_controls() {
    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "share-test-route".into(),
        },
        title: "Share Test Route".into(),
        summary: "Route testing top-level GPX and Share ride.".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.0, 30.0, -98.0, 30.0],
        coordinates: None,
        category: Some("Twisties & Canyons".into()),
        color: Some("#b91c1c".into()),
        distance_mi: Some(33.0),
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: Some(RouteType::Loop),
        start_label: None,
        place_category: None,
        address: None,
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: Some("/data/geometry/routes/share-test-route.geojson".into()),
        gpx_url: Some("/downloads/routes/share-test-route.gpx".into()),
        gpx_route_url: Some("/downloads/routes/share-test-route-route.gpx".into()),
    };

    let html = render_route_page(&detail, "https://rideatlas.org").expect("render route");
    assert!(!html.contains("window.location.replace"));
    let actions_pos = html
        .find("class=\"detail-actions\"")
        .expect("detail-actions");
    let gpx_pos = html
        .find("btn-download-gpx")
        .expect("top-level btn-download-gpx");
    let share_pos = html
        .find("id=\"btn-share-route\"")
        .expect("btn-share-route");
    let preview_pos = html.find("class=\"route-preview\"").expect("route-preview");
    assert!(actions_pos < gpx_pos && gpx_pos < preview_pos);
    assert!(actions_pos < share_pos && share_pos < preview_pos);
    assert!(html.contains("href=\"/downloads/routes/share-test-route.gpx\""));
    assert!(html.contains("Share ride"));
    assert!(html.contains("id=\"route-share-status\""));
    assert!(html.contains("role=\"status\""));
    assert!(html.contains("id=\"route-manual-copy\""));
}

#[test]
fn test_seo_metadata_favicons_and_cross_links() {
    let route_detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "seo-route".into(),
        },
        title: "SEO Route".into(),
        summary: "A route with full SEO metadata.".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.0, 30.0, -98.0, 30.0],
        coordinates: None,
        category: Some("Twisties & Canyons".into()),
        color: Some("#b91c1c".into()),
        distance_mi: Some(40.0),
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: Some("RM 337".into()),
        route_type: Some(RouteType::Loop),
        start_label: None,
        place_category: None,
        address: None,
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: Some("/data/geometry/routes/seo-route.geojson".into()),
        gpx_url: Some("/downloads/routes/seo-route.gpx".into()),
        gpx_route_url: Some("/downloads/routes/seo-route-route.gpx".into()),
    };
    let more = vec![FeaturedRouteCard {
        id: "other-route".into(),
        title: "Other Canyon Run".into(),
        summary: "Another twisty ride.".into(),
        category: "Twisties & Canyons".into(),
        category_slug: "twisties-canyons".into(),
        via: "RM 335".into(),
        via_short: "RM 335".into(),
        start_label: "Leakey".into(),
        estimated_ride_time: Some("~1 hr".into()),
        surface_slug: "paved".into(),
        color: "#1d4ed8".into(),
        distance_label: "28.0 mi".into(),
        route_type_label: "Corridor".into(),
        curviness_label: Some("Twisty".into()),
        curviness_slug: Some("twisty".into()),
        turns_label: Some("64 turns (2.3/mi)".into()),
        page_url: "/routes/other-route/".into(),
        map_url: "/map/?kind=route&id=other-route".into(),
        gpx_url: "/downloads/routes/test.gpx".into(),
        image_url: "/social/routes/other-route.png".into(),
        card_image_url: "/social/routes/other-route-card.jpg".into(),
        jpg_image_url: "/social/routes/other-route.jpg".into(),
        lazy_image: true,
        eager_high_priority: false,
    }];
    let route_html =
        render_route_page_with_related(&route_detail, "https://rideatlas.org", false, more)
            .expect("render route");
    assert!(route_html.contains("More routes to ride"));
    assert!(route_html.contains("href=\"/routes/other-route/\""));
    assert!(route_html.contains("fetchpriority=\"high\""));
    assert!(route_html.contains("rel=\"icon\""));
    assert!(route_html.contains("\"isAccessibleForFree\":true"));
    assert!(route_html.contains("\"areaServed\":\"Central Texas\""));

    let place_detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Place,
            id: "seo-place".into(),
        },
        title: "SEO Place".into(),
        summary: "Roadside stop.".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.5, 30.5, -98.5, 30.5],
        coordinates: Some([-98.5, 30.5]),
        category: None,
        color: None,
        distance_mi: None,
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: None,
        start_label: None,
        place_category: Some(PlaceCategory::Food),
        address: Some("100 Main St, TX".into()),
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: None,
        gpx_url: None,
        gpx_route_url: None,
    };
    let place_routes = vec![PlaceRouteLink {
        title: "SEO Route".into(),
        page_url: "/routes/seo-route/".into(),
        category: "Twisties & Canyons".into(),
        color: "#b91c1c".into(),
        distance_label: "40.0 mi".into(),
        route_type_label: "Loop".into(),
        relation_label: "Authored stop".into(),
    }];
    let place_html =
        render_place_page_with_routes(&place_detail, "https://rideatlas.org", false, place_routes)
            .expect("render place");
    assert!(place_html.contains("Routes near this place"));
    assert!(place_html.contains("href=\"/routes/seo-route/\""));
    assert!(place_html.contains("Authored stop"));
    assert!(!place_html.contains("<img"));
    assert!(place_html.contains("rel=\"icon\""));
    assert!(place_html.contains("\"addressCountry\":\"US\""));

    let blog_html = render_blog_index("https://rideatlas.org", &[]).expect("blog index");
    assert!(blog_html.contains("\"@type\":\"Blog\""));
    assert!(blog_html.contains("BreadcrumbList"));
    assert!(blog_html.contains("rel=\"icon\""));
    assert!(blog_html.contains("name=\"twitter:card\""));

    let about_html = render_about_page("https://rideatlas.org").expect("about");
    assert!(about_html.contains("\"@type\":\"AboutPage\""));
    assert!(about_html.contains("BreadcrumbList"));
    assert!(about_html.contains("property=\"og:title\""));
    assert!(about_html.contains("rel=\"icon\""));

    let privacy_html = render_privacy_page("https://rideatlas.org", false).expect("privacy");
    assert!(privacy_html.contains("\"@type\":\"WebPage\""));
    assert!(privacy_html.contains("BreadcrumbList"));
    assert!(privacy_html.contains("property=\"og:title\""));
    assert!(privacy_html.contains("rel=\"icon\""));

    let sample_route = CatalogObject {
        schema_version: 1,
        source_path: "content/routes/sample-loop.json".into(),
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "sample-loop".into(),
        },
        title: "Sample Loop".into(),
        summary: "A scenic loop.".into(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        updated_on: None,
        author_note: None,
        payload: CatalogPayload::Route {
            category: "Twisties & Canyons".into(),
            color: "#b91c1c".into(),
            distance_mi: 40.0,
            waypoints: vec![],
            via: "RM 337".into(),
            geometry_path: String::new(),
            route_type: RouteType::Loop,
            surface: None,
            navigation_junctions: vec![],
            stops: vec![],
        },
        geometry: None,
    };
    let home_html = render_home_page(
        "https://rideatlas.org",
        std::slice::from_ref(&sample_route),
        &[],
        &[],
    )
    .expect("home");
    assert!(home_html.contains("property=\"og:image\""));
    assert!(home_html.contains("name=\"twitter:card\" content=\"summary_large_image\""));
    assert!(home_html.contains("\"@type\":\"Organization\""));

    let routes_html =
        render_routes_index("https://rideatlas.org", &[sample_route]).expect("routes index");
    assert!(routes_html.contains("property=\"og:image\""));
    assert!(routes_html.contains("name=\"twitter:card\" content=\"summary_large_image\""));
    assert!(routes_html.contains("RM 337"));
    assert!(routes_html.contains("id=\"routes-directory-data\""));
    assert!(routes_html.contains("/app/site-widgets.js"));
    assert!(routes_html.contains("fetchpriority=\"high\""));
}

#[test]
fn test_routes_and_places_directory_rendering() {
    let objects = vec![
        CatalogObject {
            schema_version: 1,
            source_path: "content/routes/z-route.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "z-route".into(),
            },
            title: "Zebra Canyon Loop".into(),
            summary: "Winding canyon road.".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Twisties & Canyons".into(),
                color: "#b91c1c".into(),
                distance_mi: 32.5,
                waypoints: vec![],
                via: "RM 335".into(),
                geometry_path: String::new(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: None,
        },
        CatalogObject {
            schema_version: 1,
            source_path: "content/routes/a-route.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "a-route".into(),
            },
            title: "Alpha Lake Run".into(),
            summary: "Lakeside sweepers.".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Lakes & Rivers".into(),
                color: "#1d4ed8".into(),
                distance_mi: 21.0,
                waypoints: vec![],
                via: "FM 1431".into(),
                geometry_path: String::new(),
                route_type: RouteType::Corridor,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: None,
        },
        CatalogObject {
            schema_version: 1,
            source_path: "content/places/overlook-b.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "overlook-b".into(),
            },
            title: "Beta Overlook".into(),
            summary: "Ridge viewpoint.".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Place {
                place_category: PlaceCategory::Viewpoint,
                coordinates: [-98.2, 30.2],
                address: Some("100 Ridge Rd, TX".into()),
                photos_url: None,

                hours: None,

                phone: None,

                website: None,
                google_place_id: None,
            },
            geometry: None,
        },
        CatalogObject {
            schema_version: 1,
            source_path: "content/places/diner-a.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Place,
                id: "diner-a".into(),
            },
            title: "Alpha Diner".into(),
            summary: "Classic roadside burgers.".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Place {
                place_category: PlaceCategory::Food,
                coordinates: [-98.1, 30.1],
                address: None,
                photos_url: None,

                hours: None,

                phone: None,

                website: None,
                google_place_id: None,
            },
            geometry: None,
        },
    ];

    let routes_html = render_routes_index("https://rideatlas.org", &objects).expect("routes index");
    assert!(
        routes_html.contains("<link rel=\"canonical\" href=\"https://rideatlas.org/routes/\">")
    );
    assert!(routes_html.contains("ItemList"));
    assert!(routes_html.contains("BreadcrumbList"));
    assert!(routes_html.contains("href=\"/routes/a-route/\""));
    assert!(routes_html.contains("href=\"/routes/z-route/\""));
    assert!(routes_html.contains("id=\"routes-directory-data\""));
    assert!(
        routes_html.contains("Twisties &amp; Canyons")
            || routes_html.contains("Twisties & Canyons")
    );
    assert!(routes_html.contains("Lakes &amp; Rivers") || routes_html.contains("Lakes & Rivers"));
    assert!(routes_html.contains("/app/analytics-adapter.js"));
    assert!(routes_html.contains("/app/site-widgets.js"));
    assert!(
        routes_html.find("Alpha Lake Run").unwrap()
            < routes_html.find("Zebra Canyon Loop").unwrap()
    );

    let places_html = render_places_index("https://rideatlas.org", &objects).expect("places index");
    assert!(
        places_html.contains("<link rel=\"canonical\" href=\"https://rideatlas.org/places/\">")
    );
    assert!(places_html.contains("ItemList"));
    assert!(places_html.contains("BreadcrumbList"));
    assert!(places_html.contains("href=\"/places/diner-a/\""));
    assert!(places_html.contains("href=\"/places/overlook-b/\""));
    assert!(places_html.contains("100 Ridge Rd, TX"));
    assert!(places_html.contains("id=\"places-directory-data\""));
    assert!(places_html.contains("\"food\""));
    assert!(places_html.contains("\"viewpoint\""));
    assert!(places_html.contains("/app/analytics-adapter.js"));
    assert!(places_html.contains("/app/site-widgets.js"));
    assert!(places_html.find("Alpha Diner").unwrap() < places_html.find("Beta Overlook").unwrap());
}

#[test]
fn test_alerts_page_has_no_js_redirect_and_has_map_cta() {
    let html = render_alerts_page("https://rideatlas.org", &[]).expect("render alerts");
    assert!(!html.contains("window.location.replace"));
    assert!(html.contains("href=\"/map/?tab=alerts\""));
    assert!(html.contains("Open on map"));
    assert!(html.contains("href=\"/routes/\""));
    assert!(html.contains("href=\"/places/\""));
    assert!(html.contains("href=\"/alerts/\""));
    assert!(html.contains("BreadcrumbList"));
}

#[test]
fn test_home_page_route_cards_link_to_static_routes() {
    let objects = vec![CatalogObject {
        schema_version: 1,
        source_path: "content/routes/sample-loop.json".into(),
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "sample-loop".into(),
        },
        title: "Sample Loop".into(),
        summary: "A scenic loop.".into(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        updated_on: None,
        author_note: None,
        payload: CatalogPayload::Route {
            category: "Twisties & Canyons".into(),
            color: "#b91c1c".into(),
            distance_mi: 40.0,
            waypoints: vec![],
            via: "RM 337".into(),
            geometry_path: String::new(),
            route_type: RouteType::Loop,
            surface: None,
            navigation_junctions: vec![],
            stops: vec![],
        },
        geometry: None,
    }];

    let html = render_home_page("https://rideatlas.org", &objects, &[], &[]).expect("home page");
    assert!(html.contains("An Atlas of Central Texas Motorcycle Roads"));
    assert!(html.contains("Browse Rides"));
    assert!(html.contains("Open Interactive Map"));
    assert!(html.contains("id=\"hero-map-root\""));
    assert!(html.contains("/social/overview.jpg"));
    assert!(html.contains("href=\"/routes/\""));
    assert!(html.contains("href=\"/places/\""));
    assert!(html.contains("href=\"/alerts/\""));
}

#[test]
fn test_custom_region_branding_replaces_default_literals() {
    let branding = SiteBranding {
        site_title: "Blue Ridge Atlas".into(),
        region_short: "Blue Ridge".into(),
        region_description: "the Blue Ridge Mountains".into(),
        repository_url: "https://github.com/example/blue-ridge-routes".into(),
    };
    let home = render_home_page_with_branding(
        "https://blueridge.example.com",
        &[],
        &[],
        &[],
        &std::collections::BTreeMap::new(),
        &branding,
    )
    .expect("render branded home");
    assert!(home.contains("Blue Ridge Atlas"));
    assert!(home.contains("Blue Ridge"));
    assert!(home.contains("https://github.com/example/blue-ridge-routes"));
    assert!(!home.contains("Central Texas"));
    assert!(!home.contains("vfedoroff"));

    let about = render_about_page_with_branding("https://blueridge.example.com", &branding)
        .expect("render branded about");
    assert!(about.contains("Blue Ridge Atlas"));
    assert!(about.contains("the Blue Ridge Mountains"));
    assert!(about.contains("https://github.com/example/blue-ridge-routes"));
    assert!(!about.contains("Central Texas"));
    assert!(!about.contains("vfedoroff"));
}

#[test]
fn test_render_not_found_page() {
    let html = render_not_found_page().expect("render 404 page");
    assert!(html.contains("noindex, follow"));
    assert!(html.contains("/static/404-road-glide.avif"));
    assert!(html.contains("/static/404-road-glide.jpg"));
    assert!(html.contains("<style>"));
    assert!(html.contains("<h1"));
    assert!(html.contains("href=\"/map/\""));
    assert!(html.contains("href=\"/routes/\""));
    assert!(html.contains("href=\"/places/\""));
    assert!(html.contains("href=\"/alerts/\""));
    assert!(html.contains("href=\"/\""));
}

#[test]
fn test_render_root_map_metadata_and_json_ld() {
    let html =
        render_root_map("", false, "{}", "https://rideatlas.org/", &[]).expect("render root map");
    assert!(html.contains("<title>Ride Atlas — Interactive Map</title>"));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://rideatlas.org/map/\">"));
    assert!(html.contains("\"@type\":\"WebApplication\""));
    assert!(html.contains("\"isPartOf\":{\"@type\":\"WebSite\",\"name\":\"Ride Atlas\",\"url\":\"https://rideatlas.org/\"}"));
    assert!(!html.contains(
        "\"@type\":\"WebSite\",\"name\":\"Ride Atlas\",\"url\":\"https://rideatlas.org/map/\""
    ));
    assert!(html.contains("BreadcrumbList"));
    assert!(html.contains("href=\"/sources/\""));
}

#[test]
fn test_nearby_places_for_place_and_render_context() {
    let make_place = |id: &str, title: &str, coords: [f64; 2], cat: PlaceCategory| CatalogObject {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Place,
            id: id.into(),
        },
        title: title.into(),
        summary: format!("{title} summary"),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        author_note: None,
        updated_on: None,
        geometry: None,
        source_path: format!("content/places/{id}.json"),
        payload: CatalogPayload::Place {
            place_category: cat,
            coordinates: coords,
            address: None,
            photos_url: None,

            hours: None,

            phone: None,

            website: None,
            google_place_id: None,
        },
    };

    let objects = vec![
        make_place("origin", "Origin Stop", [-98.0, 30.0], PlaceCategory::Stop),
        make_place("far", "Far Stop", [-99.5, 31.5], PlaceCategory::Landmark),
        make_place("close", "Close Diner", [-98.01, 30.0], PlaceCategory::Food),
        make_place(
            "mid",
            "Mid Overlook",
            [-98.05, 30.0],
            PlaceCategory::Viewpoint,
        ),
    ];

    let nearby = nearby_places_for_place("origin", [-98.0, 30.0], &objects, 80_467.2, 4);
    assert_eq!(nearby.len(), 2);
    assert_eq!(nearby[0].page_url, "/places/close/");
    assert_eq!(nearby[0].title, "Close Diner");
    assert_eq!(nearby[1].page_url, "/places/mid/");
    assert_eq!(nearby[1].title, "Mid Overlook");

    let detail = ObjectDetail {
        schema_version: 1,
        key: ObjectKey {
            kind: ObjectKind::Place,
            id: "origin".into(),
        },
        title: "Origin Stop".into(),
        summary: "Origin stop summary".into(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-98.0, 30.0, -98.0, 30.0],
        coordinates: Some([-98.0, 30.0]),
        category: None,
        color: None,
        distance_mi: None,
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: None,
        start_label: None,
        place_category: Some(PlaceCategory::Stop),
        address: None,
        surface_kind: None,

        estimated_ride_time_min: None,

        town: None,

        hours: None,

        phone: None,

        website: None,

        nearby_routes: Vec::new(),

        photos_url: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: None,
        gpx_url: None,
        gpx_route_url: None,
    };

    let html =
        render_place_page_with_context(&detail, "https://rideatlas.org", false, vec![], nearby)
            .expect("render place with context");
    assert!(html.contains("Nearby stops &amp; places"));
    assert!(html.contains("href=\"/places/close/\""));
    assert!(html.contains("href=\"/places/mid/\""));
    assert!(html.contains("href=\"/map/?kind=place&amp;id=origin\" rel=\"nofollow\""));
    assert!(html.contains("id=\"btn-share-place\""));
    assert!(html.contains("href=\"/sources/\""));
}

#[test]
fn test_copy_hygiene_strips_markdown_and_omits_raw_path_eyebrows() {
    let place = CatalogObject {
        schema_version: 1,
        source_path: "content/places/sam-houston.json".into(),
        key: ObjectKey {
            kind: ObjectKind::Place,
            id: "sam-houston".into(),
        },
        title: "Sam Houston Statue (*A Tribute to Courage*)".into(),
        summary: "Giant roadside statue along I-45.".into(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        updated_on: None,
        author_note: None,
        payload: CatalogPayload::Place {
            place_category: PlaceCategory::Landmark,
            coordinates: [-95.512, 30.661],
            address: Some("Huntsville, TX".into()),
            photos_url: None,
            hours: None,
            phone: None,
            website: None,
            google_place_id: None,
        },
        geometry: None,
    };

    let places_html = render_places_index("https://rideatlas.org", std::slice::from_ref(&place))
        .expect("places index");
    assert!(places_html.contains("Sam Houston Statue (A Tribute to Courage)"));
    assert!(!places_html.contains("(*"));
    assert!(!places_html.contains("(/map/)"));
    assert!(!places_html.contains("(/blog/)"));

    let detail = ObjectDetail {
        schema_version: 1,
        key: place.key.clone(),
        title: place.title.clone(),
        summary: place.summary.clone(),
        body_html: String::new(),
        body_markdown: String::new(),
        tags: vec![],
        sources: vec![],
        photos: vec![],
        related: vec![],
        stops: vec![],
        nearby_places: vec![],
        bounds: [-95.512, 30.661, -95.512, 30.661],
        coordinates: Some([-95.512, 30.661]),
        category: None,
        color: None,
        distance_mi: None,
        curviness: None,
        elevation: None,
        fuel: None,
        surface: None,
        water_crossings: None,
        coverage: None,
        waypoints: None,
        via: None,
        route_type: None,
        start_label: None,
        surface_kind: None,
        estimated_ride_time_min: None,
        town: Some("Huntsville".into()),
        nearby_routes: vec![],
        place_category: Some(PlaceCategory::Landmark),
        address: Some("Huntsville, TX".into()),
        photos_url: None,
        hours: None,
        phone: None,
        website: None,
        author_note: None,
        navigation_links: vec![],
        geometry_url: None,
        gpx_url: None,
        gpx_route_url: None,
    };
    let page_html = render_place_page(&detail, "https://rideatlas.org").expect("place page");
    assert!(page_html.contains("Sam Houston Statue (A Tribute to Courage)"));
    assert!(!page_html.contains("(*"));
    assert!(!page_html.contains("(/map/)"));
    assert!(!page_html.contains("(/blog/)"));
}

#[test]
fn test_search_index_expands_road_numbers() {
    let route = CatalogObject {
        schema_version: 1,
        source_path: "content/routes/lime-creek.json".into(),
        key: ObjectKey {
            kind: ObjectKind::Route,
            id: "lime-creek".into(),
        },
        title: "Lime Creek Run".into(),
        summary: "Twisty loop along Lake Travis.".into(),
        body_markdown: String::new(),
        tags: vec!["twisty".into()],
        sources: vec![],
        photos: vec![],
        related: vec![],
        updated_on: None,
        author_note: None,
        payload: CatalogPayload::Route {
            category: "Twisties & Canyons".into(),
            color: "#b91c1c".into(),
            distance_mi: 26.7,
            waypoints: vec!["Cedar Park".into()],
            via: "FM 1431 / Lime Creek Rd".into(),
            geometry_path: String::new(),
            route_type: RouteType::Loop,
            surface: None,
            navigation_junctions: vec![],
            stops: vec![],
        },
        geometry: None,
    };
    let catalog = catalog_model::Catalog {
        objects: vec![route],
    };
    let idx = catalog_build::index::build_index(&catalog);
    let search = catalog_build::index::build_search_index(&idx, &[], &[]);
    assert_eq!(search.items.len(), 1);
    let text = &search.items[0].search_text;
    assert!(text.contains("1431"), "expected '1431' in {text}");
    assert!(text.contains("fm 1431"), "expected 'fm 1431' in {text}");
    assert!(text.contains("fm1431"), "expected 'fm1431' in {text}");
}
