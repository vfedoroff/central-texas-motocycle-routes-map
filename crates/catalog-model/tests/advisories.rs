use catalog_model::{
    Catalog, CatalogObject, CatalogPayload, ObjectKey, ObjectKind, RoadAdvisoriesFile,
    RoadAdvisoryInput, RouteType, Severity, advisories::add_days_yyyy_mm_dd, load_road_advisories,
    validate_road_advisories_at,
};

fn sample_catalog() -> Catalog {
    Catalog {
        objects: vec![CatalogObject {
            schema_version: 1,
            source_path: "content/routes/willow-city-loop-enchanted-rock-run.json".into(),
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "willow-city-loop-enchanted-rock-run".into(),
            },
            title: "Willow City Loop".into(),
            summary: "Scenic loop".into(),
            body_markdown: String::new(),
            tags: Vec::new(),
            sources: Vec::new(),
            photos: Vec::new(),
            related: Vec::new(),
            updated_on: None,
            author_note: None,
            payload: CatalogPayload::Route {
                category: "Twisties & Canyons".into(),
                color: "#e74c3c".into(),
                distance_mi: 50.0,
                waypoints: Vec::new(),
                via: "Willow City Loop".into(),
                geometry_path:
                    "content/geometry/routes/willow-city-loop-enchanted-rock-run.geojson".into(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: Vec::new(),
                stops: Vec::new(),
            },
            geometry: None,
        }],
    }
}

fn sample_entry() -> RoadAdvisoryInput {
    RoadAdvisoryInput {
        id: "willow-city-culvert-2026-12".into(),
        road: "Willow City Loop".into(),
        kind: "C".into(),
        seal: false,
        from: "TX-16".into(),
        to: "FM 1323".into(),
        desc: "County culvert maintenance; loose gravel near cattle guard.".into(),
        detour: false,
        route_ids: vec!["willow-city-loop-enchanted-rock-run".into()],
        lat: Some(30.4374),
        lon: Some(-98.8486),
        source_label: "Gillespie County Road Dept".into(),
        source_url: Some("https://www.gillespiecounty.org/".into()),
        verified_on: "2026-12-16".into(),
        valid_until: None,
        valid_for_days: Some(14),
        comment: Some("Internal agent verification note.".into()),
    }
}

#[test]
fn leap_year_date_math_and_ttl_resolution_work() {
    assert_eq!(
        add_days_yyyy_mm_dd("2028-02-28", 2).as_deref(),
        Some("2028-03-01")
    );
    assert_eq!(
        add_days_yyyy_mm_dd("2026-02-28", 2).as_deref(),
        Some("2026-03-02")
    );
}

#[test]
fn valid_entry_resolves_until_strips_comment_and_passes() {
    let catalog = sample_catalog();
    let file = RoadAdvisoriesFile {
        schema_version: 1,
        comment: Some("Top-level agent note.".into()),
        advisories: vec![sample_entry()],
    };
    let (resolved, diags) = validate_road_advisories_at(&file, &catalog, "2026-12-16");
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].valid_until, "2026-12-30");
    assert_eq!(resolved[0].source, "curated");
    let json = serde_json::to_string(&resolved[0]).unwrap();
    assert!(!json.contains("Internal agent verification note"));
}

#[test]
fn expired_entry_emits_warning_only_and_not_error() {
    let catalog = sample_catalog();
    let mut entry = sample_entry();
    entry.verified_on = "2026-11-01".into();
    entry.valid_for_days = None;
    entry.valid_until = Some("2026-11-15".into());
    let file = RoadAdvisoriesFile {
        schema_version: 1,
        comment: None,
        advisories: vec![entry],
    };
    let (resolved, diags) = validate_road_advisories_at(&file, &catalog, "2026-12-16");
    assert_eq!(resolved.len(), 1);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].severity, Severity::Warning);
    assert_eq!(diags[0].code, "expired_road_advisory");
}

#[test]
fn rejects_invalid_validity_routes_html_and_source_urls() {
    let catalog = sample_catalog();

    // Missing both valid_until and valid_for_days
    let mut e1 = sample_entry();
    e1.id = "missing-ttl".into();
    e1.valid_for_days = None;
    e1.valid_until = None;

    // Both specified + bad route_id + HTML + http:// source_url + >180 span
    let mut e2 = sample_entry();
    e2.id = "bad-fields".into();
    e2.desc = "<b>unsafe</b> road work".into();
    e2.route_ids = vec!["nonexistent-route".into()];
    e2.source_url = Some("http://insecure.example.com".into());
    e2.valid_for_days = Some(200);

    let file = RoadAdvisoriesFile {
        schema_version: 1,
        comment: None,
        advisories: vec![e1, e2],
    };
    let (resolved, diags) = validate_road_advisories_at(&file, &catalog, "2026-12-16");
    assert!(resolved.is_empty());
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"invalid_advisory_validity"));
    assert!(codes.contains(&"invalid_advisory_desc"));
    assert!(codes.contains(&"unknown_advisory_route_id"));
    assert!(codes.contains(&"invalid_advisory_source_url"));
    assert!(codes.contains(&"invalid_advisory_validity_range"));
}

#[test]
fn missing_file_defaults_to_empty_and_unknown_field_fails() {
    let dir = tempfile::tempdir().unwrap();
    let missing = load_road_advisories(dir.path()).unwrap();
    assert_eq!(missing.schema_version, 1);
    assert!(missing.advisories.is_empty());

    std::fs::create_dir_all(dir.path().join("content")).unwrap();
    std::fs::write(
        dir.path().join("content/road-advisories.json"),
        r#"{"schema_version": 1, "extra_field": true, "advisories": []}"#,
    )
    .unwrap();
    let err = load_road_advisories(dir.path()).unwrap_err();
    assert_eq!(err[0].code, "invalid_road_advisories_json");
}
