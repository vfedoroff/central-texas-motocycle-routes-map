use catalog_build::{
    is_valid_kebab_id, scaffold_advisory, scaffold_place, scaffold_post, scaffold_route,
};
use catalog_model::{RouteType, load_catalog, load_posts, load_road_advisories};
use std::{fs, process::Command};

fn seed_minimal_config(root: &std::path::Path) {
    fs::create_dir_all(root.join("config")).unwrap();
    fs::write(
        root.join("config/site.json"),
        serde_json::json!({
            "schema_version": 1,
            "title": "Test Atlas",
            "region_label": "Test Region",
            "production_url": "https://example.com",
            "api_base_url": "/api/v1",
            "language": "en",
            "nearby_radius_m": 2000,
            "nearby_limit": 20,
            "results_page_size": 30,
            "analytics": {
                "enabled": false,
                "measurement_id": "",
                "production_host": "example.com"
            },
            "pwa": {
                "enabled": true
            }
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
fn rejects_invalid_kebab_case_ids() {
    for bad in [
        "",
        "Bad_ID",
        "../escape",
        "has space",
        "-lead",
        "trail-",
        "a--b",
    ] {
        assert!(!is_valid_kebab_id(bad), "expected invalid id: {bad:?}");
    }
    assert!(is_valid_kebab_id("my-route-337"));
    let dir = tempfile::tempdir().unwrap();
    assert!(
        scaffold_route(
            dir.path(),
            "../bad",
            "Bad",
            "Twisties & Canyons",
            RouteType::Loop,
            Some("2026-12-27"),
            false,
        )
        .is_err()
    );
}

#[test]
fn scaffolded_route_place_post_and_advisory_parse_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    seed_minimal_config(dir.path());

    let route = scaffold_route(
        dir.path(),
        "test-loop",
        "Test Loop",
        "Twisties & Canyons",
        RouteType::Loop,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    assert!(!route.dry_run);
    assert_eq!(route.created_files.len(), 2);

    let place = scaffold_place(
        dir.path(),
        "test-stop",
        "Test Stop",
        "landmark",
        30.2672,
        -97.7431,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    assert_eq!(place.created_files.len(), 1);

    let catalog = load_catalog(dir.path()).expect("scaffolded route and place should load");
    assert_eq!(catalog.objects.len(), 2);

    let post = scaffold_post(
        dir.path(),
        "test-story",
        "Test Story",
        "story",
        true,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    assert_eq!(post.id, "2026-12-27-test-story");
    let posts = load_posts(dir.path()).expect("scaffolded post should load");
    assert_eq!(posts.len(), 1);
    assert!(posts[0].draft);

    let advisory = scaffold_advisory(
        dir.path(),
        "test-closure",
        "FM 123",
        "Z",
        30,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    assert_eq!(advisory.id, "test-closure");
    let advisories = load_road_advisories(dir.path()).expect("scaffolded advisory should load");
    assert_eq!(advisories.advisories.len(), 1);
}

#[test]
fn refuses_to_overwrite_existing_files_or_duplicate_advisory_ids() {
    let dir = tempfile::tempdir().unwrap();
    scaffold_place(
        dir.path(),
        "dup-stop",
        "Original",
        "landmark",
        30.2,
        -97.7,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    let original = fs::read_to_string(dir.path().join("content/places/dup-stop.json")).unwrap();
    assert!(
        scaffold_place(
            dir.path(),
            "dup-stop",
            "Overwritten",
            "landmark",
            30.2,
            -97.7,
            Some("2026-12-27"),
            false,
        )
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("content/places/dup-stop.json")).unwrap(),
        original
    );

    scaffold_advisory(
        dir.path(),
        "dup-adv",
        "RM 12",
        "C",
        14,
        Some("2026-12-27"),
        false,
    )
    .unwrap();
    assert!(
        scaffold_advisory(
            dir.path(),
            "dup-adv",
            "RM 12",
            "Z",
            30,
            Some("2026-12-27"),
            false,
        )
        .is_err()
    );
}

#[test]
fn cli_supports_version_json_dry_run_info_and_exit_codes() {
    let bin = env!("CARGO_BIN_EXE_catalog-build");

    // --version
    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver.status.success());
    let ver_stdout = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_stdout.contains("catalog-build"));
    assert!(ver_stdout.contains(env!("CARGO_PKG_VERSION")));

    let dir = tempfile::tempdir().unwrap();
    seed_minimal_config(dir.path());

    // Global --json before subcommand + --dry-run creates no files
    let dry = Command::new(bin)
        .args([
            "--json",
            "--root",
            dir.path().to_str().unwrap(),
            "new",
            "route",
            "dry-loop",
            "--title",
            "Dry Loop",
            "--date",
            "2026-12-27",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_json: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry_json["dry_run"], true);
    assert_eq!(dry_json["id"], "dry-loop");
    assert!(!dir.path().join("content/routes/dry-loop.json").exists());

    // Actual creation with --format json after subcommand
    let out = Command::new(bin)
        .args([
            "new",
            "place",
            "cli-stop",
            "--title",
            "CLI Stop",
            "--lat",
            "30.25",
            "--lon",
            "-97.75",
            "--date",
            "2026-12-27",
            "--root",
            dir.path().to_str().unwrap(),
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["kind"], "place");
    assert_eq!(parsed["id"], "cli-stop");
    assert_eq!(parsed["dry_run"], false);
    assert_eq!(parsed["created_files"][0], "content/places/cli-stop.json");

    // Collision returns exit code 3 and valid JSON error payload
    let dup = Command::new(bin)
        .args([
            "new",
            "place",
            "cli-stop",
            "--title",
            "Dup",
            "--lat",
            "30.25",
            "--lon",
            "-97.75",
            "--root",
            dir.path().to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(dup.status.code(), Some(3));
    let dup_json: serde_json::Value = serde_json::from_slice(&dup.stdout).unwrap();
    assert_eq!(dup_json["status"], "error");
    assert_eq!(dup_json["code"], "scaffold_error");

    // info --json
    let info = Command::new(bin)
        .args(["info", "--root", dir.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        info.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&info.stdout),
        String::from_utf8_lossy(&info.stderr)
    );
    let info_json: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
    assert_eq!(info_json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info_json["places"], 1);
    assert_eq!(info_json["routes"], 0);

    // Non-TTY text output has no ANSI escape sequences
    let text_info = Command::new(bin)
        .args(["info", "--root", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(text_info.status.success());
    assert!(!String::from_utf8_lossy(&text_info.stdout).contains("\x1b["));
}
