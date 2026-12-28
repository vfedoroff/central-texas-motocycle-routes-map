use catalog_build::pwa::{
    compute_site_version, generate_brand_icon, generate_global_offline_manifest, generate_manifest,
    generate_offline_route_packs, generate_pwa_icons, generate_service_worker,
};
use catalog_model::{Catalog, CatalogObject, CatalogPayload, ObjectKey, ObjectKind, RouteType};
use std::fs;
use tempfile::tempdir;

#[test]
fn test_brand_icon_generation() {
    let icon_192 = generate_brand_icon(192, false).expect("192 icon generation failed");
    assert!(!icon_192.is_empty());
    // Verify valid PNG header (bytes 0..8: 137, 80, 78, 71, 13, 10, 26, 10)
    assert_eq!(&icon_192[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    let icon_512 = generate_brand_icon(512, false).expect("512 icon generation failed");
    assert_eq!(&icon_512[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    let maskable_192 = generate_brand_icon(192, true).expect("maskable 192 icon generation failed");
    assert_eq!(&maskable_192[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
}

#[test]
fn test_manifest_and_icons_generation() {
    let dir = tempdir().expect("tempdir");
    let staging = dir.path();

    generate_pwa_icons(staging).expect("generate icons");
    assert!(staging.join("icons/icon-192.png").exists());
    assert!(staging.join("icons/icon-512.png").exists());
    assert!(staging.join("icons/icon-maskable-192.png").exists());
    assert!(staging.join("icons/icon-maskable-512.png").exists());

    generate_manifest(staging, "Ride Atlas Test").expect("generate manifest");
    let manifest_file = staging.join("manifest.webmanifest");
    assert!(manifest_file.exists());

    let content = fs::read_to_string(&manifest_file).expect("read manifest");
    let val: serde_json::Value = serde_json::from_str(&content).expect("parse json");
    assert_eq!(val["name"], "Ride Atlas Test");
    assert_eq!(val["display"], "standalone");
    assert_eq!(val["start_url"], "/");
    assert_eq!(val["theme_color"], "#1e293b");

    let icons = val["icons"].as_array().expect("icons array");
    assert_eq!(icons.len(), 4);
}

#[test]
fn test_site_version_and_service_worker() {
    let dir = tempdir().expect("tempdir");
    let staging = dir.path();

    fs::write(
        staging.join("index.html"),
        "<html><body>Ride Atlas</body></html>",
    )
    .unwrap();
    fs::write(staging.join("test.txt"), "hello world").unwrap();

    let site_ver1 = compute_site_version(staging).expect("compute site version");
    assert_eq!(site_ver1.len(), 64); // SHA-256 hex string

    // Noncircular check: presence of service-worker.js or offline-manifest.json does not change version
    fs::write(staging.join("service-worker.js"), "// dummy worker").unwrap();
    fs::write(staging.join("offline-manifest.json"), "{}").unwrap();

    let site_ver2 = compute_site_version(staging).expect("compute site version after sw");
    assert_eq!(site_ver1, site_ver2);

    let shell_urls = vec!["/".to_string(), "/index.html".to_string()];
    generate_service_worker(staging, &site_ver1, &shell_urls).expect("generate sw");

    let sw_content = fs::read_to_string(staging.join("service-worker.js")).expect("read sw");
    assert!(sw_content.contains(&site_ver1));
    assert!(sw_content.contains("SHELL_CACHE"));
    assert!(sw_content.contains("SKIP_WAITING"));
    assert!(sw_content.contains("self.skipWaiting()"));
    assert!(sw_content.contains("cache: \"no-cache\""));
    assert!(sw_content.contains("openstreetmap"));
}

#[test]
fn test_offline_manifest_and_route_packs_use_clean_urls() {
    let dir = tempdir().expect("tempdir");
    let staging = dir.path();

    for rel in [
        "index.html",
        "map/index.html",
        "routes/index.html",
        "places/index.html",
        "blog/index.html",
        "about/index.html",
        "sources/index.html",
        "alerts/index.html",
        "privacy/index.html",
        "routes/test-loop/index.html",
        "data/routes/test-loop.json",
        "data/geometry/routes/test-loop.geojson",
        "downloads/routes/test-loop.gpx",
    ] {
        let p = staging.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "content").unwrap();
    }

    let catalog = Catalog {
        objects: vec![CatalogObject {
            schema_version: 1,
            key: ObjectKey {
                kind: ObjectKind::Route,
                id: "test-loop".into(),
            },
            title: "Test Loop".into(),
            summary: "Summary".into(),
            body_markdown: String::new(),
            tags: vec![],
            sources: vec![],
            photos: vec![],
            related: vec![],
            author_note: None,
            updated_on: None,
            source_path: "content/routes/test-loop.json".into(),
            payload: CatalogPayload::Route {
                category: "Twisties & Canyons".into(),
                color: "#e74c3c".into(),
                distance_mi: 10.0,
                waypoints: vec![],
                via: String::new(),
                geometry_path: String::new(),
                route_type: RouteType::Loop,
                surface: None,
                navigation_junctions: vec![],
                stops: vec![],
            },
            geometry: None,
        }],
    };

    let packs = generate_offline_route_packs(&catalog, staging).expect("route packs");
    assert_eq!(packs.len(), 1);
    let pack_json = fs::read_to_string(staging.join("data/offline/routes/test-loop.json")).unwrap();
    assert!(pack_json.contains("\"/routes/test-loop/\""));
    assert!(!pack_json.contains("/index.html"));

    let shell_urls =
        generate_global_offline_manifest(staging, "abc123", packs).expect("offline manifest");
    assert!(shell_urls.contains(&"/".to_string()));
    assert!(shell_urls.contains(&"/map/".to_string()));
    assert!(shell_urls.contains(&"/routes/".to_string()));
    assert!(shell_urls.contains(&"/places/".to_string()));
    assert!(shell_urls.contains(&"/blog/".to_string()));
    assert!(shell_urls.contains(&"/about/".to_string()));
    assert!(shell_urls.contains(&"/sources/".to_string()));
    assert!(shell_urls.contains(&"/alerts/".to_string()));
    assert!(shell_urls.contains(&"/privacy/".to_string()));
    assert!(!shell_urls.iter().any(|u| u.contains("/index.html")));

    let manifest_json = fs::read_to_string(staging.join("offline-manifest.json")).unwrap();
    assert!(!manifest_json.contains("/index.html"));
}
