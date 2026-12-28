use catalog_model::{
    Catalog, CatalogObject, CatalogPayload, ObjectKey, ObjectKind, PostKind, RouteType, load_posts,
    validate_posts,
};
use std::fs;
use tempfile::tempdir;

fn sample_catalog() -> Catalog {
    Catalog {
        objects: vec![
            CatalogObject {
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
                    color: "#e74c3c".into(),
                    distance_mi: 42.0,
                    waypoints: vec!["Start".into(), "End".into()],
                    via: "RM 12".into(),
                    geometry_path: "content/geometry/routes/sample-loop.geojson".into(),
                    route_type: RouteType::Loop,
                    surface: None,
                    navigation_junctions: vec![],
                    stops: vec![],
                },
                geometry: None,
            },
            CatalogObject {
                schema_version: 1,
                source_path: "content/places/sample-stop.json".into(),
                key: ObjectKey {
                    kind: ObjectKind::Place,
                    id: "sample-stop".into(),
                },
                title: "Sample Stop".into(),
                summary: "A lookout.".into(),
                body_markdown: String::new(),
                tags: vec![],
                sources: vec![],
                photos: vec![],
                related: vec![],
                updated_on: None,
                author_note: None,
                payload: CatalogPayload::Place {
                    place_category: catalog_model::PlaceCategory::Viewpoint,
                    coordinates: [-98.1, 30.1],
                    address: None,
                    google_place_id: None,
                    photos_url: None,
                    hours: None,
                    phone: None,
                    website: None,
                },
                geometry: None,
            },
        ],
    }
}

#[test]
fn parses_valid_post_with_block_and_inline_lists() {
    let dir = tempdir().unwrap();
    let posts_dir = dir.path().join("content/posts");
    fs::create_dir_all(&posts_dir).unwrap();

    fs::write(
        posts_dir.join("spring-update.md"),
        r#"---
schema_version: 1
id: spring-update
kind: announcement
title: "Spring Update"
summary: "New routes added."
published_on: 2026-04-01
pinned: true
draft: true
related_routes:
  - sample-loop
related_places: [sample-stop]
tags: [spring, hill-country]
---

Hello riders!
"#,
    )
    .unwrap();

    let posts = load_posts(dir.path()).expect("load_posts");
    assert_eq!(posts.len(), 1);
    let post = &posts[0];
    assert_eq!(post.id, "spring-update");
    assert_eq!(post.kind, PostKind::Announcement);
    assert!(post.pinned);
    assert!(post.draft);
    assert_eq!(post.related_routes, vec!["sample-loop"]);
    assert_eq!(post.related_places, vec!["sample-stop"]);
    assert_eq!(post.tags, vec!["spring", "hill-country"]);
    assert_eq!(post.body_markdown, "Hello riders!");

    let diags = validate_posts(&posts, &sample_catalog(), dir.path());
    assert!(diags.is_empty(), "Unexpected diagnostics: {diags:?}");
}

#[test]
fn rejects_unknown_route_bad_date_and_filename_mismatch() {
    let dir = tempdir().unwrap();
    let posts_dir = dir.path().join("content/posts");
    fs::create_dir_all(&posts_dir).unwrap();

    fs::write(
        posts_dir.join("wrong-name.md"),
        r#"---
schema_version: 1
id: different-id
kind: story
title: "Test Story"
summary: "Summary"
published_on: 2026-13-45
related_routes: [nonexistent-route]
---

Body text.
"#,
    )
    .unwrap();

    let posts = load_posts(dir.path()).expect("load_posts");
    let diags = validate_posts(&posts, &sample_catalog(), dir.path());
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"filename_id_mismatch"));
    assert!(codes.contains(&"invalid_post_date"));
    assert!(codes.contains(&"unknown_related_route"));
}
