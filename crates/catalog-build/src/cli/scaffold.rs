use anyhow::{Context, Result, bail};
use catalog_model::{
    RoadAdvisoriesFile, RoadAdvisoryInput, RouteType, advisories::ROAD_ADVISORIES_REL_PATH,
};
use serde::Serialize;
use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScaffoldReport {
    pub kind: String,
    pub id: String,
    pub dry_run: bool,
    pub created_files: Vec<String>,
    pub next_steps: Vec<String>,
}

/// Validate a stable lowercase kebab-case identifier (no path separators or uppercase).
pub fn is_valid_kebab_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn ensure_valid_id(id: &str, label: &str) -> Result<()> {
    if !is_valid_kebab_id(id) {
        bail!(
            "Invalid {label} '{id}': use lowercase ASCII letters, digits, and single hyphens only"
        );
    }
    Ok(())
}

fn ensure_valid_date(date: &str) -> Result<()> {
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        bail!("Invalid date '{date}': expected YYYY-MM-DD");
    }
    Ok(())
}

/// Return the current UTC date as `YYYY-MM-DD` without extra crate dependencies.
pub fn today_iso_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn resolve_date(date: Option<&str>) -> Result<String> {
    match date {
        Some(d) => {
            ensure_valid_date(d)?;
            Ok(d.to_string())
        }
        None => Ok(today_iso_date()),
    }
}

fn write_new_file(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("Refusing to overwrite or create file at {}", path.display()))?;
    file.write_all(content)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(())
}

pub fn scaffold_route(
    root: &Path,
    id: &str,
    title: &str,
    category: &str,
    route_type: RouteType,
    date: Option<&str>,
    dry_run: bool,
) -> Result<ScaffoldReport> {
    ensure_valid_id(id, "route id")?;
    let date = resolve_date(date)?;
    let rel_meta = format!("content/routes/{id}.json");
    let rel_geom = format!("content/geometry/routes/{id}.geojson");
    let meta_path = root.join(&rel_meta);
    let geom_path = root.join(&rel_geom);

    if meta_path.exists() {
        bail!("Route metadata already exists at {}", meta_path.display());
    }
    if geom_path.exists() {
        bail!("Route geometry already exists at {}", geom_path.display());
    }

    let (coords, rtype_str) = match route_type {
        RouteType::Loop => (vec![[-98.0, 30.25], [-98.05, 30.3], [-98.0, 30.25]], "loop"),
        RouteType::Corridor => (vec![[-98.0, 30.25], [-98.1, 30.3]], "corridor"),
    };

    let route_json = json!({
        "schema_version": 1,
        "id": id,
        "title": title,
        "summary": format!("TODO: One-sentence summary for {title}."),
        "body_markdown": "",
        "tags": [],
        "sources": [
            {
                "title": "TODO: Add factual source",
                "url": "https://example.com/",
                "accessed_on": date
            }
        ],
        "photos": [],
        "related": [],
        "updated_on": date,
        "category": category,
        "color": "#377eb8",
        "distance_mi": 10.0,
        "waypoints": ["TODO: Start", "TODO: End"],
        "via": "TODO: Add main roads",
        "geometry_path": rel_geom,
        "route_type": rtype_str,
        "navigation_junctions": [],
        "stops": []
    });

    let geojson = json!({
        "type": "Feature",
        "properties": {},
        "geometry": {
            "type": "LineString",
            "coordinates": coords
        }
    });

    if !dry_run {
        write_new_file(
            &meta_path,
            format!("{}\n", serde_json::to_string_pretty(&route_json)?).as_bytes(),
        )?;
        write_new_file(
            &geom_path,
            format!("{}\n", serde_json::to_string_pretty(&geojson)?).as_bytes(),
        )?;
    }

    Ok(ScaffoldReport {
        kind: "route".to_string(),
        id: id.to_string(),
        dry_run,
        created_files: vec![rel_meta.clone(), rel_geom.clone()],
        next_steps: vec![
            format!("Replace placeholder coordinates in {rel_geom}"),
            format!("Update summary, color, distance_mi, sources, and via in {rel_meta}"),
            format!("Run: catalog-build enrich --route {id}"),
            "Run: catalog-build validate".to_string(),
        ],
    })
}

#[allow(clippy::too_many_arguments)]
pub fn scaffold_place(
    root: &Path,
    id: &str,
    title: &str,
    category: &str,
    lat: f64,
    lon: f64,
    date: Option<&str>,
    dry_run: bool,
) -> Result<ScaffoldReport> {
    ensure_valid_id(id, "place id")?;
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        bail!("Invalid latitude {lat}: expected -90..=90");
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        bail!("Invalid longitude {lon}: expected -180..=180");
    }
    let date = resolve_date(date)?;
    let rel_path = format!("content/places/{id}.json");
    let full_path = root.join(&rel_path);

    let place_json = json!({
        "schema_version": 1,
        "id": id,
        "title": title,
        "summary": format!("TODO: Short summary for {title}."),
        "body_markdown": "",
        "tags": [],
        "sources": [
            {
                "title": "TODO: Add factual source",
                "url": "https://example.com/",
                "accessed_on": date
            }
        ],
        "photos": [],
        "related": [],
        "updated_on": date,
        "place_category": category,
        "coordinates": [lon, lat],
        "address": null,
        "google_place_id": null
    });

    if full_path.exists() {
        bail!("Place record already exists at {}", full_path.display());
    }

    if !dry_run {
        write_new_file(
            &full_path,
            format!("{}\n", serde_json::to_string_pretty(&place_json)?).as_bytes(),
        )?;
    }

    Ok(ScaffoldReport {
        kind: "place".to_string(),
        id: id.to_string(),
        dry_run,
        created_files: vec![rel_path.clone()],
        next_steps: vec![
            format!("Verify coordinates, summary, address, and sources in {rel_path}"),
            "Run: catalog-build validate".to_string(),
        ],
    })
}

pub fn scaffold_post(
    root: &Path,
    slug: &str,
    title: &str,
    kind: &str,
    draft: bool,
    date: Option<&str>,
    dry_run: bool,
) -> Result<ScaffoldReport> {
    ensure_valid_id(slug, "post slug")?;
    if !matches!(kind, "story" | "announcement") {
        bail!("Invalid post kind '{kind}': expected 'story' or 'announcement'");
    }
    let date = resolve_date(date)?;
    let id = format!("{date}-{slug}");
    let rel_path = format!("content/posts/{id}.md");
    let full_path = root.join(&rel_path);

    let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
    let markdown = format!(
        "---\n\
schema_version: 1\n\
id: {id}\n\
kind: {kind}\n\
title: \"{escaped_title}\"\n\
summary: \"TODO: Short summary for {escaped_title}.\"\n\
published_on: {date}\n\
pinned: false\n\
draft: {draft}\n\
related_routes: []\n\
related_places: []\n\
tags: [{kind}]\n\
---\n\
\n\
TODO: Write post content here.\n"
    );

    if full_path.exists() {
        bail!("Post already exists at {}", full_path.display());
    }

    if !dry_run {
        write_new_file(&full_path, markdown.as_bytes())?;
    }

    Ok(ScaffoldReport {
        kind: "post".to_string(),
        id,
        dry_run,
        created_files: vec![rel_path.clone()],
        next_steps: vec![
            format!("Edit summary, related_routes, and body in {rel_path}"),
            "Set draft: false when ready to publish".to_string(),
            "Run: catalog-build validate".to_string(),
        ],
    })
}

pub fn scaffold_advisory(
    root: &Path,
    id: &str,
    road: &str,
    kind: &str,
    valid_for_days: u32,
    date: Option<&str>,
    dry_run: bool,
) -> Result<ScaffoldReport> {
    ensure_valid_id(id, "advisory id")?;
    if !matches!(kind, "Z" | "C") {
        bail!("Invalid advisory kind '{kind}': expected 'Z' (closure) or 'C' (construction)");
    }
    if valid_for_days == 0 || valid_for_days > 180 {
        bail!("Invalid valid_for_days {valid_for_days}: expected 1..=180");
    }
    let date = resolve_date(date)?;
    let full_path = root.join(ROAD_ADVISORIES_REL_PATH);

    let mut file_data: RoadAdvisoriesFile = if full_path.exists() {
        let raw = fs::read_to_string(&full_path)
            .with_context(|| format!("Failed to read {}", full_path.display()))?;
        serde_json::from_str(&raw)
            .with_context(|| format!("Failed to parse {}", full_path.display()))?
    } else {
        RoadAdvisoriesFile {
            schema_version: 1,
            comment: None,
            advisories: Vec::new(),
        }
    };

    if file_data.advisories.iter().any(|a| a.id == id) {
        bail!(
            "Advisory id '{id}' already exists in {}",
            full_path.display()
        );
    }

    file_data.advisories.push(RoadAdvisoryInput {
        id: id.to_string(),
        road: road.to_string(),
        kind: kind.to_string(),
        seal: false,
        from: String::new(),
        to: String::new(),
        desc: format!("TODO: Describe current condition on {road}."),
        detour: false,
        route_ids: Vec::new(),
        lat: None,
        lon: None,
        source_label: "TODO: Official source name".to_string(),
        source_url: None,
        verified_on: date,
        valid_until: None,
        valid_for_days: Some(valid_for_days),
        comment: Some("TODO: Add internal verification notes before publishing.".to_string()),
    });

    if !dry_run {
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = full_path.with_extension("json.tmp");
        fs::write(
            &tmp_path,
            format!("{}\n", serde_json::to_string_pretty(&file_data)?),
        )?;
        fs::rename(&tmp_path, &full_path)?;
    }

    Ok(ScaffoldReport {
        kind: "advisory".to_string(),
        id: id.to_string(),
        dry_run,
        created_files: vec![ROAD_ADVISORIES_REL_PATH.to_string()],
        next_steps: vec![
            format!(
                "Fill desc, coordinates, route_ids, source_label, and source_url in {ROAD_ADVISORIES_REL_PATH}"
            ),
            "Run: catalog-build validate".to_string(),
        ],
    })
}
