use serde::{Deserialize, Serialize};

#[cfg(feature = "native")]
use crate::{Catalog, Diagnostic, ObjectKind, Severity};
#[cfg(feature = "native")]
use std::{collections::HashSet, fs, path::Path, time::UNIX_EPOCH};

pub const ROAD_ADVISORIES_REL_PATH: &str = "content/road-advisories.json";
pub const MAX_VALIDITY_DAYS: i64 = 180;
pub const TEXAS_LAT_RANGE: std::ops::RangeInclusive<f64> = 25.5..=36.6;
pub const TEXAS_LON_RANGE: std::ops::RangeInclusive<f64> = -107.0..=-93.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadAdvisoriesFile {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default)]
    pub advisories: Vec<RoadAdvisoryInput>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadAdvisoryInput {
    pub id: String,
    pub road: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub seal: bool,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    pub desc: String,
    #[serde(default)]
    pub detour: bool,
    #[serde(default)]
    pub route_ids: Vec<String>,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    pub source_label: String,
    #[serde(default)]
    pub source_url: Option<String>,
    pub verified_on: String,
    #[serde(default)]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub valid_for_days: Option<u32>,
    #[serde(default)]
    pub comment: Option<String>,
}

/// Resolved public road advisory exported to `/data/manual-conditions.json` and `/api/v1/conditions`.
/// Editorial `comment` notes are intentionally omitted so they remain internal to Git.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedRoadAdvisory {
    pub id: String,
    pub road: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub severity: String,
    pub seal: bool,
    pub from: String,
    pub to: String,
    pub desc: String,
    pub detour: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
    pub route_ids: Vec<String>,
    pub source: String,
    pub source_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    pub verified_on: String,
    pub valid_until: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManualConditionsPayload {
    pub schema_version: u32,
    pub advisories: Vec<ResolvedRoadAdvisory>,
}

#[cfg(feature = "native")]
fn is_valid_kebab_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub fn parse_yyyy_mm_dd(value: &str) -> Option<(i32, u32, u32)> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i32 = value[..4].parse().ok()?;
    let month: u32 = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    if !(1970..=2999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return None;
    }
    Some((year, month, day))
}

/// Convert Gregorian date to days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert days since 1970-01-01 back to Gregorian `(year, month, day)`.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

pub fn add_days_yyyy_mm_dd(date: &str, days: u32) -> Option<String> {
    let (y, m, d) = parse_yyyy_mm_dd(date)?;
    let epoch_days = days_from_civil(y, m, d) + i64::from(days);
    let (ny, nm, nd) = civil_from_days(epoch_days);
    Some(format!("{ny:04}-{nm:02}-{nd:02}"))
}

pub fn days_between_yyyy_mm_dd(start: &str, end: &str) -> Option<i64> {
    let (sy, sm, sd) = parse_yyyy_mm_dd(start)?;
    let (ey, em, ed) = parse_yyyy_mm_dd(end)?;
    Some(days_from_civil(ey, em, ed) - days_from_civil(sy, sm, sd))
}

#[cfg(feature = "native")]
pub fn current_utc_yyyy_mm_dd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(feature = "native")]
fn advisory_diag(
    severity: Severity,
    code: &str,
    pointer: Option<String>,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        code: code.into(),
        severity,
        key: None,
        file: ROAD_ADVISORIES_REL_PATH.into(),
        json_pointer: pointer,
        coordinate_range: None,
        edge_id: None,
        message: message.into(),
    }
}

#[cfg(feature = "native")]
pub fn load_road_advisories(root: &Path) -> Result<RoadAdvisoriesFile, Vec<Diagnostic>> {
    let path = root.join(ROAD_ADVISORIES_REL_PATH);
    if !path.exists() {
        return Ok(RoadAdvisoriesFile {
            schema_version: 1,
            comment: None,
            advisories: Vec::new(),
        });
    }
    let raw = fs::read_to_string(&path).map_err(|err| {
        vec![advisory_diag(
            Severity::Error,
            "unreadable_road_advisories",
            None,
            format!("failed to read {}: {err}", ROAD_ADVISORIES_REL_PATH),
        )]
    })?;
    serde_json::from_str::<RoadAdvisoriesFile>(&raw).map_err(|err| {
        vec![advisory_diag(
            Severity::Error,
            "invalid_road_advisories_json",
            None,
            format!("invalid {}: {err}", ROAD_ADVISORIES_REL_PATH),
        )]
    })
}

#[cfg(feature = "native")]
pub fn validate_road_advisories(
    file: &RoadAdvisoriesFile,
    catalog: &Catalog,
) -> (Vec<ResolvedRoadAdvisory>, Vec<Diagnostic>) {
    let today = current_utc_yyyy_mm_dd();
    validate_road_advisories_at(file, catalog, &today)
}

#[cfg(feature = "native")]
pub fn validate_road_advisories_at(
    file: &RoadAdvisoriesFile,
    catalog: &Catalog,
    today_yyyy_mm_dd: &str,
) -> (Vec<ResolvedRoadAdvisory>, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut resolved = Vec::new();

    if file.schema_version != 1 {
        diagnostics.push(advisory_diag(
            Severity::Error,
            "unsupported_advisories_schema_version",
            Some("/schema_version".into()),
            format!(
                "expected schema_version 1 in {}, got {}",
                ROAD_ADVISORIES_REL_PATH, file.schema_version
            ),
        ));
    }

    if let Some(comment) = &file.comment
        && comment.chars().count() > 1000
    {
        diagnostics.push(advisory_diag(
            Severity::Error,
            "advisory_comment_too_long",
            Some("/comment".into()),
            "file-level comment must be <= 1000 characters",
        ));
    }

    let valid_route_ids: HashSet<&str> = catalog
        .objects
        .iter()
        .filter(|obj| obj.key.kind == ObjectKind::Route)
        .map(|obj| obj.key.id.as_str())
        .collect();

    let mut seen_ids = HashSet::new();

    for (idx, entry) in file.advisories.iter().enumerate() {
        let ptr_prefix = format!("/advisories/{idx}");
        let start_errors = diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();

        if !is_valid_kebab_id(&entry.id) {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_id",
                Some(format!("{ptr_prefix}/id")),
                format!(
                    "advisory id '{}' must be kebab-case (1..=120 chars)",
                    entry.id
                ),
            ));
        } else if !seen_ids.insert(entry.id.as_str()) {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "duplicate_advisory_id",
                Some(format!("{ptr_prefix}/id")),
                format!("duplicate advisory id '{}'", entry.id),
            ));
        }

        let road = entry.road.trim();
        if road.is_empty() || road.chars().count() > 120 {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_road",
                Some(format!("{ptr_prefix}/road")),
                "advisory road name must be 1..=120 non-whitespace characters",
            ));
        }

        if !matches!(entry.kind.as_str(), "Z" | "C" | "D" | "F" | "A" | "O") {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_type",
                Some(format!("{ptr_prefix}/type")),
                format!(
                    "advisory type '{}' must be one of Z, C, D, F, A, O",
                    entry.kind
                ),
            ));
        }

        let from = entry.from.trim();
        if from.chars().count() > 120 {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_limits",
                Some(format!("{ptr_prefix}/from")),
                "advisory 'from' must be <= 120 characters",
            ));
        }
        let to = entry.to.trim();
        if to.chars().count() > 120 {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_limits",
                Some(format!("{ptr_prefix}/to")),
                "advisory 'to' must be <= 120 characters",
            ));
        }

        let desc = entry.desc.trim();
        if desc.is_empty() || desc.chars().count() > 500 || desc.contains('<') || desc.contains('>')
        {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_desc",
                Some(format!("{ptr_prefix}/desc")),
                "advisory desc must be 1..=500 plain-text characters without '<' or '>'",
            ));
        }

        let source_label = entry.source_label.trim();
        if source_label.is_empty() || source_label.chars().count() > 120 {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_source",
                Some(format!("{ptr_prefix}/source_label")),
                "advisory source_label must be 1..=120 non-whitespace characters",
            ));
        }

        let source_url = entry
            .source_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(ref url) = source_url
            && (!url.starts_with("https://")
                || url.chars().any(char::is_whitespace)
                || url.len() > 512)
        {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_source_url",
                Some(format!("{ptr_prefix}/source_url")),
                format!(
                    "advisory source_url '{}' must start with https:// and contain no spaces",
                    url
                ),
            ));
        }

        match (entry.lat, entry.lon) {
            (Some(lat), Some(lon)) => {
                if !lat.is_finite()
                    || !lon.is_finite()
                    || !TEXAS_LAT_RANGE.contains(&lat)
                    || !TEXAS_LON_RANGE.contains(&lon)
                {
                    diagnostics.push(advisory_diag(
                        Severity::Error,
                        "invalid_advisory_coordinates",
                        Some(format!("{ptr_prefix}/lat")),
                        format!(
                            "advisory coordinates ({lat}, {lon}) must be finite and within Texas bounds"
                        ),
                    ));
                }
            }
            (None, None) => {}
            _ => {
                diagnostics.push(advisory_diag(
                    Severity::Error,
                    "incomplete_advisory_coordinates",
                    Some(ptr_prefix.clone()),
                    "advisory lat and lon must either both be present or both omitted",
                ));
            }
        }

        let mut seen_routes = HashSet::new();
        for route_id in &entry.route_ids {
            if !valid_route_ids.contains(route_id.as_str()) {
                diagnostics.push(advisory_diag(
                    Severity::Error,
                    "unknown_advisory_route_id",
                    Some(format!("{ptr_prefix}/route_ids")),
                    format!("advisory references unknown route_id '{}'", route_id),
                ));
            } else if !seen_routes.insert(route_id.as_str()) {
                diagnostics.push(advisory_diag(
                    Severity::Error,
                    "duplicate_advisory_route_id",
                    Some(format!("{ptr_prefix}/route_ids")),
                    format!("advisory repeats route_id '{}'", route_id),
                ));
            }
        }

        if let Some(comment) = &entry.comment
            && comment.chars().count() > 1000
        {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "advisory_comment_too_long",
                Some(format!("{ptr_prefix}/comment")),
                "advisory comment must be <= 1000 characters",
            ));
        }

        let verified_ok = parse_yyyy_mm_dd(&entry.verified_on).is_some();
        if !verified_ok {
            diagnostics.push(advisory_diag(
                Severity::Error,
                "invalid_advisory_date",
                Some(format!("{ptr_prefix}/verified_on")),
                format!(
                    "verified_on '{}' must be a valid YYYY-MM-DD date",
                    entry.verified_on
                ),
            ));
        }

        let mut resolved_valid_until: Option<String> = None;
        match (&entry.valid_until, entry.valid_for_days) {
            (Some(until), None) => {
                if parse_yyyy_mm_dd(until).is_none() {
                    diagnostics.push(advisory_diag(
                        Severity::Error,
                        "invalid_advisory_date",
                        Some(format!("{ptr_prefix}/valid_until")),
                        format!("valid_until '{until}' must be a valid YYYY-MM-DD date"),
                    ));
                } else if verified_ok {
                    match days_between_yyyy_mm_dd(&entry.verified_on, until) {
                        Some(span) if (0..=MAX_VALIDITY_DAYS).contains(&span) => {
                            resolved_valid_until = Some(until.clone());
                        }
                        Some(span) if span < 0 => {
                            diagnostics.push(advisory_diag(
                                Severity::Error,
                                "invalid_advisory_validity_range",
                                Some(format!("{ptr_prefix}/valid_until")),
                                format!(
                                    "valid_until '{}' precedes verified_on '{}'",
                                    until, entry.verified_on
                                ),
                            ));
                        }
                        _ => {
                            diagnostics.push(advisory_diag(
                                Severity::Error,
                                "invalid_advisory_validity_range",
                                Some(format!("{ptr_prefix}/valid_until")),
                                format!(
                                    "advisory validity span cannot exceed {} days",
                                    MAX_VALIDITY_DAYS
                                ),
                            ));
                        }
                    }
                }
            }
            (None, Some(days)) => {
                if days == 0 || i64::from(days) > MAX_VALIDITY_DAYS {
                    diagnostics.push(advisory_diag(
                        Severity::Error,
                        "invalid_advisory_validity_range",
                        Some(format!("{ptr_prefix}/valid_for_days")),
                        format!("valid_for_days must be between 1 and {MAX_VALIDITY_DAYS}"),
                    ));
                } else if verified_ok {
                    resolved_valid_until = add_days_yyyy_mm_dd(&entry.verified_on, days);
                }
            }
            _ => {
                diagnostics.push(advisory_diag(
                    Severity::Error,
                    "invalid_advisory_validity",
                    Some(ptr_prefix.clone()),
                    "advisory must specify exactly one of valid_until or valid_for_days",
                ));
            }
        }

        let end_errors = diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();

        if end_errors == start_errors
            && let Some(valid_until) = resolved_valid_until
        {
            if valid_until.as_str() < today_yyyy_mm_dd {
                diagnostics.push(advisory_diag(
                    Severity::Warning,
                    "expired_road_advisory",
                    Some(format!("{ptr_prefix}/valid_until")),
                    format!(
                        "road advisory '{}' expired on {} (verified {}); it is hidden in runtime UI/API and should be pruned or refreshed",
                        entry.id, valid_until, entry.verified_on
                    ),
                ));
            }

            let severity = if entry.kind == "Z" {
                "critical"
            } else if entry.seal || entry.kind == "D" || entry.kind == "F" {
                "warning"
            } else {
                "info"
            };

            resolved.push(ResolvedRoadAdvisory {
                id: entry.id.clone(),
                road: road.to_string(),
                kind: entry.kind.clone(),
                severity: severity.to_string(),
                seal: entry.seal,
                from: from.to_string(),
                to: to.to_string(),
                desc: desc.to_string(),
                detour: entry.detour,
                lat: entry.lat,
                lon: entry.lon,
                route_ids: entry.route_ids.clone(),
                source: "curated".to_string(),
                source_label: source_label.to_string(),
                source_url,
                verified_on: entry.verified_on.clone(),
                valid_until,
            });
        }
    }

    resolved.sort_by(|a, b| a.id.cmp(&b.id));
    (resolved, diagnostics)
}
