use crate::matcher::{RouteMatcher, encode_hex_prefix};
use anyhow::{Context, Result, bail};
use axum::body::Bytes;
use catalog_model::ResolvedRoadAdvisory;
use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, FixedOffset, NaiveDate, Timelike, Utc,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, RwLock};

pub const TXDOT_CONDITIONS_URL: &str = "https://services.arcgis.com/KTcxiTD9dsQw4r7Z/arcgis/rest/services/HCRS_CC/FeatureServer/1/query";
pub const MAX_UPSTREAM_BODY_BYTES: usize = 8 * 1024 * 1024;

pub fn compute_conditions_etag(
    updated_at: &str,
    filter: ConditionsFilter,
    route_id: Option<&str>,
    include_geometry: bool,
    total: usize,
) -> String {
    let filter_key = match filter {
        ConditionsFilter::All => "all",
        ConditionsFilter::Closures => "closures",
        ConditionsFilter::ChipSeal => "chip_seal",
    };
    let mut hasher = Sha256::new();
    hasher.update(updated_at.as_bytes());
    hasher.update(b"|");
    hasher.update(filter_key.as_bytes());
    hasher.update(b"|");
    hasher.update(route_id.unwrap_or("").as_bytes());
    hasher.update(b"|");
    hasher.update(if include_geometry { b"1" } else { b"0" });
    hasher.update(b"|");
    hasher.update(total.to_string().as_bytes());
    format!("\"cond-{}\"", encode_hex_prefix(&hasher.finalize(), 8))
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ConditionsFilter {
    #[default]
    All,
    Closures,
    ChipSeal,
}

impl ConditionsFilter {
    pub fn parse(raw: Option<&str>) -> std::result::Result<Self, String> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("all") => Ok(Self::All),
            Some("closures") | Some("closed") => Ok(Self::Closures),
            Some("chip_seal") | Some("seal") => Ok(Self::ChipSeal),
            Some(other) => Err(format!(
                "unsupported filter '{other}'; expected one of: all, closures, chip_seal"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConditionAlert {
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
    #[serde(default)]
    pub route_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

impl ConditionAlert {
    pub fn priority(&self) -> u8 {
        if self.kind == "Z" {
            0
        } else if self.seal {
            1
        } else if self.kind == "D" {
            2
        } else if self.kind == "F" {
            3
        } else {
            4
        }
    }

    pub fn matches_filter(&self, filter: ConditionsFilter) -> bool {
        match filter {
            ConditionsFilter::All => true,
            ConditionsFilter::Closures => self.kind == "Z",
            ConditionsFilter::ChipSeal => self.seal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConditionFeatureProps {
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
    pub route_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConditionFeature {
    #[serde(rename = "type")]
    pub feature_type: String,
    pub geometry: Value,
    pub properties: ConditionFeatureProps,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConditionsResponse {
    pub schema_version: u32,
    pub updated_at: String,
    pub updated_label: String,
    pub source: String,
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_error: Option<String>,
    pub total: usize,
    pub alerts: Vec<ConditionAlert>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<ConditionFeature>>,
}

#[derive(Clone, Debug)]
pub struct ConditionsSnapshot {
    pub updated_at: String,
    pub updated_label: String,
    pub stale: bool,
    pub upstream_error: Option<String>,
    pub items: Vec<(ConditionAlert, Value)>,
    pub default_preencoded: Option<(Bytes, String)>,
}

impl ConditionsSnapshot {
    pub fn into_response(
        &self,
        filter: ConditionsFilter,
        route_id: Option<&str>,
        include_geometry: bool,
    ) -> ConditionsResponse {
        let mut alerts = Vec::new();
        let mut features = if include_geometry {
            Some(Vec::new())
        } else {
            None
        };

        for (alert, geometry) in &self.items {
            if !alert.matches_filter(filter) {
                continue;
            }
            if let Some(target_route) = route_id
                && !alert.route_ids.iter().any(|r| r == target_route)
            {
                continue;
            }

            if let Some(feat_list) = &mut features
                && !geometry.is_null()
            {
                feat_list.push(ConditionFeature {
                    feature_type: "Feature".to_string(),
                    geometry: geometry.clone(),
                    properties: ConditionFeatureProps {
                        id: alert.id.clone(),
                        road: alert.road.clone(),
                        kind: alert.kind.clone(),
                        severity: alert.severity.clone(),
                        seal: alert.seal,
                        from: alert.from.clone(),
                        to: alert.to.clone(),
                        desc: alert.desc.clone(),
                        detour: alert.detour,
                        route_ids: alert.route_ids.clone(),
                        source: alert.source.clone(),
                        verified_on: alert.verified_on.clone(),
                        valid_until: alert.valid_until.clone(),
                        source_label: alert.source_label.clone(),
                        source_url: alert.source_url.clone(),
                    },
                });
            }
            alerts.push(alert.clone());
        }

        ConditionsResponse {
            schema_version: 1,
            updated_at: self.updated_at.clone(),
            updated_label: self.updated_label.clone(),
            source: "TxDOT DriveTexas".to_string(),
            stale: self.stale,
            upstream_error: self.upstream_error.clone(),
            total: alerts.len(),
            alerts,
            features,
        }
    }
}

pub trait UpstreamFetcher: Send + Sync {
    fn fetch_raw_geojson(&self) -> BoxFuture<'_, Result<Value>>;
}

pub struct TxdotHttpFetcher {
    client: reqwest::Client,
    url: String,
}

impl TxdotHttpFetcher {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("ride-atlas-api/0.1 (+https://ride.v79tx.com)")
            .build()
            .context("failed to build reqwest client")?;
        Ok(Self {
            client,
            url: TXDOT_CONDITIONS_URL.to_string(),
        })
    }
}

impl UpstreamFetcher for TxdotHttpFetcher {
    fn fetch_raw_geojson(&self) -> BoxFuture<'_, Result<Value>> {
        Box::pin(async move {
            let params = [
                ("where", "CNSTRNT_TYPE_CD IN ('C','Z','F','D')"),
                ("geometry", "-100.3,29.2,-96.4,31.7"),
                ("geometryType", "esriGeometryEnvelope"),
                ("inSR", "4326"),
                ("spatialRel", "esriSpatialRelIntersects"),
                (
                    "outFields",
                    "CNSTRNT_TYPE_CD,RTE_NM,COND_LMT_FROM_DSCR,COND_LMT_TO_DSCR,COND_DSCR,CNSTRNT_DETOUR_FLAG",
                ),
                ("outSR", "4326"),
                ("f", "geojson"),
                ("resultRecordCount", "2000"),
            ];

            let mut resp = self
                .client
                .get(&self.url)
                .query(&params)
                .send()
                .await
                .context("TxDOT HTTP request failed")?;

            let status = resp.status();
            if !status.is_success() {
                bail!("TxDOT returned HTTP {status}");
            }

            if resp
                .content_length()
                .is_some_and(|n| n > MAX_UPSTREAM_BODY_BYTES as u64)
            {
                bail!("TxDOT response exceeds {MAX_UPSTREAM_BODY_BYTES} byte limit");
            }

            let mut buf = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .context("failed to read TxDOT body chunk")?
            {
                if buf.len() + chunk.len() > MAX_UPSTREAM_BODY_BYTES {
                    bail!("TxDOT response exceeded {MAX_UPSTREAM_BODY_BYTES} byte limit");
                }
                buf.extend_from_slice(&chunk);
            }

            let data: Value =
                serde_json::from_slice(&buf).context("failed to decode TxDOT JSON response")?;
            if let Some(err_obj) = data.get("error") {
                let msg = err_obj
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("TxDOT ArcGIS error");
                bail!("{msg}");
            }
            if !data.get("features").is_some_and(Value::is_array) {
                bail!("invalid TxDOT GeoJSON: missing features array");
            }
            Ok(data)
        })
    }
}

struct CachedEntry {
    fetched_at: Instant,
    updated_at: String,
    updated_label: String,
    preencoded_day: String,
    items: Vec<(ConditionAlert, Value)>,
    default_preencoded: (Bytes, String),
}

pub struct ConditionsService {
    matcher: Arc<RouteMatcher>,
    fetcher: Arc<dyn UpstreamFetcher>,
    manual_advisories: Arc<Vec<ResolvedRoadAdvisory>>,
    ttl: Duration,
    match_threshold_m: f64,
    failure_cooldown: Duration,
    cache: RwLock<Option<CachedEntry>>,
    last_failure: RwLock<Option<(Instant, String)>>,
    refresh_lock: Mutex<()>,
}

impl ConditionsService {
    pub fn new(
        matcher: Arc<RouteMatcher>,
        fetcher: Arc<dyn UpstreamFetcher>,
        ttl: Duration,
        match_threshold_m: f64,
        failure_cooldown: Duration,
    ) -> Self {
        Self {
            matcher,
            fetcher,
            manual_advisories: Arc::new(Vec::new()),
            ttl,
            match_threshold_m,
            failure_cooldown,
            cache: RwLock::new(None),
            last_failure: RwLock::new(None),
            refresh_lock: Mutex::new(()),
        }
    }

    pub fn with_manual_advisories(mut self, advisories: Arc<Vec<ResolvedRoadAdvisory>>) -> Self {
        self.manual_advisories = advisories;
        self
    }

    pub async fn cache_status(&self) -> (bool, Option<u64>) {
        let guard = self.cache.read().await;
        match &*guard {
            Some(entry) => (true, Some(entry.fetched_at.elapsed().as_secs())),
            None => (false, None),
        }
    }

    async fn stale_or_err(
        &self,
        err_msg: String,
    ) -> std::result::Result<ConditionsSnapshot, String> {
        let guard = self.cache.read().await;
        if let Some(entry) = &*guard {
            let today = central_today_yyyy_mm_dd(Utc::now());
            Ok(ConditionsSnapshot {
                updated_at: entry.updated_at.clone(),
                updated_label: entry.updated_label.clone(),
                stale: true,
                upstream_error: Some(err_msg),
                items: merge_manual_advisories(&entry.items, &self.manual_advisories, &today),
                default_preencoded: None,
            })
        } else {
            Err(err_msg)
        }
    }

    pub async fn get_conditions(&self) -> std::result::Result<ConditionsSnapshot, String> {
        {
            let guard = self.cache.read().await;
            if let Some(entry) = &*guard
                && entry.fetched_at.elapsed() < self.ttl
            {
                let today = central_today_yyyy_mm_dd(Utc::now());
                let same_day = self.manual_advisories.is_empty() || entry.preencoded_day == today;
                return Ok(ConditionsSnapshot {
                    updated_at: entry.updated_at.clone(),
                    updated_label: entry.updated_label.clone(),
                    stale: false,
                    upstream_error: None,
                    items: merge_manual_advisories(&entry.items, &self.manual_advisories, &today),
                    default_preencoded: same_day.then(|| entry.default_preencoded.clone()),
                });
            }
        }

        let _refresh_guard = self.refresh_lock.lock().await;

        // Re-check cache after acquiring single-flight lock to prevent stampedes.
        {
            let guard = self.cache.read().await;
            if let Some(entry) = &*guard
                && entry.fetched_at.elapsed() < self.ttl
            {
                let today = central_today_yyyy_mm_dd(Utc::now());
                let same_day = self.manual_advisories.is_empty() || entry.preencoded_day == today;
                return Ok(ConditionsSnapshot {
                    updated_at: entry.updated_at.clone(),
                    updated_label: entry.updated_label.clone(),
                    stale: false,
                    upstream_error: None,
                    items: merge_manual_advisories(&entry.items, &self.manual_advisories, &today),
                    default_preencoded: same_day.then(|| entry.default_preencoded.clone()),
                });
            }
        }

        // Negative-cache cooldown prevents hammering TxDOT when upstream is down.
        if !self.failure_cooldown.is_zero() {
            let guard = self.last_failure.read().await;
            if let Some((failed_at, err_msg)) = &*guard
                && failed_at.elapsed() < self.failure_cooldown
            {
                return self.stale_or_err(err_msg.clone()).await;
            }
        }

        match self.fetcher.fetch_raw_geojson().await {
            Ok(raw) => {
                let txdot_items = normalize_features(&raw, &self.matcher, self.match_threshold_m);
                let now = Utc::now();
                let updated_at = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                let updated_label = format_central_time_label(now);
                let today = central_today_yyyy_mm_dd(now);
                let merged_items =
                    merge_manual_advisories(&txdot_items, &self.manual_advisories, &today);

                let mut snapshot = ConditionsSnapshot {
                    updated_at: updated_at.clone(),
                    updated_label: updated_label.clone(),
                    stale: false,
                    upstream_error: None,
                    items: merged_items,
                    default_preencoded: None,
                };
                let default_resp = snapshot.into_response(ConditionsFilter::All, None, true);
                let default_bytes =
                    Bytes::from(serde_json::to_vec(&default_resp).map_err(|e| e.to_string())?);
                let default_etag = compute_conditions_etag(
                    &updated_at,
                    ConditionsFilter::All,
                    None,
                    true,
                    default_resp.total,
                );
                let preencoded = (default_bytes, default_etag);
                snapshot.default_preencoded = Some(preencoded.clone());

                {
                    let mut guard = self.cache.write().await;
                    *guard = Some(CachedEntry {
                        fetched_at: Instant::now(),
                        updated_at,
                        updated_label,
                        preencoded_day: today,
                        items: txdot_items,
                        default_preencoded: preencoded,
                    });
                }
                *self.last_failure.write().await = None;
                Ok(snapshot)
            }
            Err(err) => {
                let msg = err.to_string();
                *self.last_failure.write().await = Some((Instant::now(), msg.clone()));
                self.stale_or_err(msg).await
            }
        }
    }
}

pub fn merge_manual_advisories(
    txdot_items: &[(ConditionAlert, Value)],
    manual_advisories: &[ResolvedRoadAdvisory],
    today_central: &str,
) -> Vec<(ConditionAlert, Value)> {
    if manual_advisories.is_empty() {
        return txdot_items.to_vec();
    }

    let mut out = Vec::with_capacity(txdot_items.len() + manual_advisories.len());
    out.extend(txdot_items.iter().cloned());

    for adv in manual_advisories {
        if adv.valid_until.as_str() < today_central {
            continue;
        }
        let geom = match (adv.lat, adv.lon) {
            (Some(lat), Some(lon)) => json!({
                "type": "Point",
                "coordinates": [lon, lat],
            }),
            _ => Value::Null,
        };
        out.push((
            ConditionAlert {
                id: adv.id.clone(),
                road: adv.road.clone(),
                kind: adv.kind.clone(),
                severity: adv.severity.clone(),
                seal: adv.seal,
                from: adv.from.clone(),
                to: adv.to.clone(),
                desc: adv.desc.clone(),
                detour: adv.detour,
                lat: adv.lat,
                lon: adv.lon,
                route_ids: adv.route_ids.clone(),
                source: Some(adv.source.clone()),
                verified_on: Some(adv.verified_on.clone()),
                valid_until: Some(adv.valid_until.clone()),
                source_label: Some(adv.source_label.clone()),
                source_url: adv.source_url.clone(),
            },
            geom,
        ));
    }

    out.sort_by(|(a, _), (b, _)| {
        a.priority()
            .cmp(&b.priority())
            .then_with(|| a.road.cmp(&b.road))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

pub fn normalize_features(
    raw: &Value,
    matcher: &RouteMatcher,
    threshold_m: f64,
) -> Vec<(ConditionAlert, Value)> {
    let Some(features) = raw.get("features").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(features.len());
    for feature in features {
        let Some(geometry) = feature.get("geometry") else {
            continue;
        };
        if geometry.is_null() {
            continue;
        }

        let props = feature.get("properties").unwrap_or(&Value::Null);
        let kind = props
            .get("CNSTRNT_TYPE_CD")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("C")
            .to_string();

        let road = props
            .get("RTE_NM")
            .and_then(Value::as_str)
            .map(prettify_route)
            .unwrap_or_else(|| "Texas highway".to_string());

        let from = props
            .get("COND_LMT_FROM_DSCR")
            .and_then(Value::as_str)
            .map(strip_html)
            .unwrap_or_default();

        let to = props
            .get("COND_LMT_TO_DSCR")
            .and_then(Value::as_str)
            .map(strip_html)
            .unwrap_or_default();

        let desc = props
            .get("COND_DSCR")
            .and_then(Value::as_str)
            .map(strip_html)
            .unwrap_or_default();

        let detour = props
            .get("CNSTRNT_DETOUR_FLAG")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("Y"));

        let seal = is_seal_coat(&desc);
        let severity = if kind == "Z" {
            "critical"
        } else if seal || kind == "D" || kind == "F" {
            "warning"
        } else {
            "info"
        }
        .to_string();

        let midpoint = condition_midpoint(geometry);
        let route_ids = matcher.match_geometry(geometry, threshold_m);
        let id = alert_id(&road, &kind, &from, &to, &desc);

        out.push((
            ConditionAlert {
                id,
                road,
                kind,
                severity,
                seal,
                from,
                to,
                desc,
                detour,
                lat: midpoint.map(|m| m[1]),
                lon: midpoint.map(|m| m[0]),
                route_ids,
                source: Some("txdot".to_string()),
                verified_on: None,
                valid_until: None,
                source_label: Some("TxDOT DriveTexas".to_string()),
                source_url: Some("https://drivetexas.org".to_string()),
            },
            geometry.clone(),
        ));
    }

    out.sort_by(|(a, _), (b, _)| {
        a.priority()
            .cmp(&b.priority())
            .then_with(|| a.road.cmp(&b.road))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn alert_id(road: &str, kind: &str, from: &str, to: &str, desc: &str) -> String {
    let mut hasher = Sha256::new();
    for field in [road, kind, from, to, desc] {
        hasher.update(field.as_bytes());
        hasher.update(b"\x1f");
    }
    encode_hex_prefix(&hasher.finalize(), 8)
}

pub fn is_seal_coat(desc: &str) -> bool {
    let lower = desc.to_ascii_lowercase();
    lower.contains("seal") || lower.contains("chip") || lower.contains("loose aggregate")
}

pub fn strip_html(raw: &str) -> String {
    let mut no_tags = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                no_tags.push(' ');
            }
            '>' => {
                in_tag = false;
                no_tags.push(' ');
            }
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }

    let decoded = no_tags
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");

    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn prettify_route(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Texas highway".to_string();
    }

    let prefix_len = trimmed
        .bytes()
        .take(4)
        .take_while(u8::is_ascii_uppercase)
        .count();
    if (1..=4).contains(&prefix_len) {
        let rest = &trimmed[prefix_len..];
        let zero_count = rest.bytes().take_while(|&b| b == b'0').count();
        let after_zeros = &rest[zero_count..];
        if zero_count > 0
            && after_zeros
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit())
        {
            return format!("{} {}", &trimmed[..prefix_len], after_zeros);
        }
    }

    trimmed.to_string()
}

fn condition_midpoint(geom: &Value) -> Option<[f64; 2]> {
    let geom_type = geom.get("type")?.as_str()?;
    let coords = geom.get("coordinates")?;
    let line = match geom_type {
        "Point" => {
            let arr = coords.as_array()?;
            let lon = arr.first()?.as_f64()?;
            let lat = arr.get(1)?.as_f64()?;
            return (lon.is_finite() && lat.is_finite()).then_some([lon, lat]);
        }
        "LineString" => coords.as_array()?,
        "MultiLineString" => coords.as_array()?.first()?.as_array()?,
        _ => return None,
    };

    if line.is_empty() {
        return None;
    }
    let pt = line[line.len() / 2].as_array()?;
    let lon = pt.first()?.as_f64()?;
    let lat = pt.get(1)?.as_f64()?;
    (lon.is_finite() && lat.is_finite()).then_some([lon, lat])
}

/// Computes US Central Time (`America/Chicago`) offset in seconds (-5h CDT / -6h CST).
fn central_offset_secs(utc: DateTime<Utc>) -> i32 {
    let year = utc.year();
    let march_1 = NaiveDate::from_ymd_opt(year, 3, 1).expect("valid date");
    let days_to_sun_mar = (7 - march_1.weekday().num_days_from_sunday()) % 7;
    let second_sunday_mar = march_1 + ChronoDuration::days(i64::from(days_to_sun_mar) + 7);
    let dst_start_utc = second_sunday_mar
        .and_hms_opt(8, 0, 0)
        .expect("valid time")
        .and_utc();

    let nov_1 = NaiveDate::from_ymd_opt(year, 11, 1).expect("valid date");
    let days_to_sun_nov = (7 - nov_1.weekday().num_days_from_sunday()) % 7;
    let first_sunday_nov = nov_1 + ChronoDuration::days(i64::from(days_to_sun_nov));
    let dst_end_utc = first_sunday_nov
        .and_hms_opt(7, 0, 0)
        .expect("valid time")
        .and_utc();

    if utc >= dst_start_utc && utc < dst_end_utc {
        -5 * 3600
    } else {
        -6 * 3600
    }
}

pub fn format_central_time_label(utc: DateTime<Utc>) -> String {
    let offset = FixedOffset::east_opt(central_offset_secs(utc)).expect("valid central offset");
    let local = utc.with_timezone(&offset);
    let hour24 = local.hour();
    let (hour12, am_pm) = match hour24 {
        0 => (12, "AM"),
        1..=11 => (hour24, "AM"),
        12 => (12, "PM"),
        _ => (hour24 - 12, "PM"),
    };
    format!("{}:{:02} {} CT", hour12, local.minute(), am_pm)
}

pub fn central_today_yyyy_mm_dd(utc: DateTime<Utc>) -> String {
    let offset = FixedOffset::east_opt(central_offset_secs(utc)).expect("valid central offset");
    utc.with_timezone(&offset).format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prettifies_txdot_routes_and_strips_html() {
        assert_eq!(prettify_route("RM0336"), "RM 336");
        assert_eq!(prettify_route("IH0035"), "IH 35");
        assert_eq!(prettify_route("FM1431"), "FM1431");
        assert_eq!(prettify_route("   "), "Texas highway");

        assert_eq!(
            strip_html("<p>Chip seal &amp; loose&nbsp;aggregate   ahead</p>"),
            "Chip seal & loose aggregate ahead"
        );
        assert!(is_seal_coat("Seal coat operations Mon-Fri"));
        assert!(!is_seal_coat("Bridge deck repair"));
    }

    #[test]
    fn formats_central_time_for_dst_and_standard_time() {
        let winter = DateTime::parse_from_rfc3339("2026-01-15T18:05:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(format_central_time_label(winter), "12:05 PM CT");

        let summer = DateTime::parse_from_rfc3339("2026-07-15T18:05:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(format_central_time_label(summer), "1:05 PM CT");
    }

    #[test]
    fn normalizes_and_sorts_txdot_features_with_route_matching() {
        let matcher = RouteMatcher::from_routes(vec![(
            "three-sisters".to_string(),
            vec![[-99.75, 29.70], [-99.75, 29.80]],
        )]);

        let raw = json!({
            "type": "FeatureCollection",
            "features": [
                {
                    "type": "Feature",
                    "geometry": { "type": "LineString", "coordinates": [[-99.75, 29.71], [-99.75, 29.72]] },
                    "properties": {
                        "CNSTRNT_TYPE_CD": "C",
                        "RTE_NM": "RM0336",
                        "COND_LMT_FROM_DSCR": "Mile <b>1</b>",
                        "COND_LMT_TO_DSCR": "Mile 5",
                        "COND_DSCR": "Chip seal work",
                        "CNSTRNT_DETOUR_FLAG": "N"
                    }
                },
                {
                    "type": "Feature",
                    "geometry": { "type": "LineString", "coordinates": [[-97.70, 30.25], [-97.70, 30.26]] },
                    "properties": {
                        "CNSTRNT_TYPE_CD": "Z",
                        "RTE_NM": "IH0035",
                        "COND_LMT_FROM_DSCR": "Exit 230",
                        "COND_LMT_TO_DSCR": "Exit 232",
                        "COND_DSCR": "Full closure",
                        "CNSTRNT_DETOUR_FLAG": "Y"
                    }
                }
            ]
        });

        let items = normalize_features(&raw, &matcher, 150.0);
        assert_eq!(items.len(), 2);
        // Z closure sorts ahead of chip seal
        assert_eq!(items[0].0.kind, "Z");
        assert_eq!(items[0].0.road, "IH 35");
        assert!(items[0].0.detour);
        assert!(items[0].0.route_ids.is_empty());

        assert_eq!(items[1].0.kind, "C");
        assert_eq!(items[1].0.road, "RM 336");
        assert!(items[1].0.seal);
        assert_eq!(items[1].0.from, "Mile 1");
        assert_eq!(items[1].0.route_ids, vec!["three-sisters"]);
    }
}
