use crate::{
    conditions::{ConditionsFilter, ConditionsService, compute_conditions_etag},
    matcher::BootstrapCounts,
    security::{AbuseGuard, abuse_protection_middleware},
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use tower_http::{
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapEndpoints {
    pub catalog_index: String,
    pub posts_index: String,
    pub conditions: String,
    pub health: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapFeatures {
    pub blog: bool,
    pub conditions_api: bool,
    pub offline_packs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapData {
    pub schema_version: u32,
    pub catalog_version: String,
    pub min_ios_version: String,
    pub site_url: String,
    pub endpoints: BootstrapEndpoints,
    pub counts: BootstrapCounts,
    pub features: BootstrapFeatures,
}

impl BootstrapData {
    pub fn new(site_url: &str, catalog_version: String, counts: BootstrapCounts) -> Self {
        let base = site_url.trim_end_matches('/');
        Self {
            schema_version: 1,
            catalog_version,
            min_ios_version: "1.0.0".to_string(),
            site_url: base.to_string(),
            endpoints: BootstrapEndpoints {
                catalog_index: format!("{base}/catalog-index.json"),
                posts_index: format!("{base}/data/posts-index.json"),
                conditions: "/api/v1/conditions".to_string(),
                health: "/api/v1/health".to_string(),
            },
            counts,
            features: BootstrapFeatures {
                blog: true,
                conditions_api: true,
                offline_packs: true,
            },
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub conditions: Arc<ConditionsService>,
    pub bootstrap_json: Bytes,
    pub bootstrap_etag: String,
    pub routes_indexed: usize,
    pub abuse_guard: Arc<AbuseGuard>,
}

impl AppState {
    pub fn new(
        conditions: Arc<ConditionsService>,
        bootstrap: BootstrapData,
        routes_indexed: usize,
        abuse_guard: Arc<AbuseGuard>,
    ) -> Self {
        let bootstrap_etag = format!("\"boot-{}\"", bootstrap.catalog_version);
        let bootstrap_json = Bytes::from(serde_json::to_vec(&bootstrap).expect("bootstrap json"));
        Self {
            conditions,
            bootstrap_json,
            bootstrap_etag,
            routes_indexed,
            abuse_guard,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub version: String,
    pub routes_indexed: usize,
    pub cache_warm: bool,
    pub cache_age_secs: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
    pub message: String,
}

pub fn build_router(state: AppState, cors_origins: &str) -> Router {
    let cors = build_cors_layer(cors_origins);
    let guard = state.abuse_guard.clone();

    Router::new()
        .route("/api/v1/health", get(health_handler))
        .route("/api/v1/health/", get(health_handler))
        .route("/api/v1/bootstrap", get(bootstrap_handler))
        .route("/api/v1/bootstrap/", get(bootstrap_handler))
        .route("/api/v1/conditions", get(conditions_handler))
        .route("/api/v1/conditions/", get(conditions_handler))
        .fallback(not_found_handler)
        .with_state(state)
        .layer(DefaultBodyLimit::max(4096))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn_with_state(
            guard,
            abuse_protection_middleware,
        ))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}

fn build_cors_layer(cors_origins: &str) -> CorsLayer {
    let base = CorsLayer::new().allow_methods([Method::GET, Method::HEAD, Method::OPTIONS]);
    let trimmed = cors_origins.trim();
    if trimmed == "*" {
        return base.allow_origin(Any);
    }

    let origins: Vec<HeaderValue> = trimmed
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| HeaderValue::from_str(s).ok())
        .collect();

    if origins.is_empty() {
        base.allow_origin(Any)
    } else {
        base.allow_origin(origins)
    }
}

fn bad_request(error: &str, message: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        [(header::CACHE_CONTROL, "no-store")],
        Json(ApiError {
            error: error.to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    let Some(raw) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let target = etag.trim().strip_prefix("W/").unwrap_or(etag.trim());
    raw.split(',').map(str::trim).any(|candidate| {
        if candidate == "*" {
            return true;
        }
        let normalized = candidate.strip_prefix("W/").unwrap_or(candidate);
        normalized == target
    })
}

fn json_bytes_response(bytes: Bytes, etag: String, cache_control: String) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (header::ETAG, etag),
            (header::CACHE_CONTROL, cache_control),
        ],
        bytes,
    )
        .into_response()
}

async fn not_found_handler() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CACHE_CONTROL, "public, max-age=60")],
        Json(ApiError {
            error: "not_found".to_string(),
            message: "Endpoint not found.".to_string(),
        }),
    )
        .into_response()
}

async fn health_handler(State(state): State<AppState>) -> Response {
    let (cache_warm, cache_age_secs) = state.conditions.cache_status().await;
    (
        StatusCode::OK,
        [(header::CACHE_CONTROL, "no-store")],
        Json(HealthResponse {
            status: "ok".to_string(),
            service: "ride-atlas-api".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            routes_indexed: state.routes_indexed,
            cache_warm,
            cache_age_secs,
        }),
    )
        .into_response()
}

async fn bootstrap_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if raw_query.as_deref().is_some_and(|q| !q.is_empty()) {
        return bad_request(
            "unknown_query_param",
            "bootstrap does not accept query parameters",
        );
    }

    let cache_control = "public, max-age=300, s-maxage=600".to_string();
    if etag_matches(&headers, &state.bootstrap_etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, state.bootstrap_etag.clone()),
                (header::CACHE_CONTROL, cache_control),
            ],
        )
            .into_response();
    }

    state
        .abuse_guard
        .record_egress_bytes(state.bootstrap_json.len() as u64);
    json_bytes_response(
        state.bootstrap_json.clone(),
        state.bootstrap_etag.clone(),
        cache_control,
    )
}

async fn conditions_handler(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    for key in params.keys() {
        if !matches!(key.as_str(), "route_id" | "filter" | "include_geometry") {
            return bad_request(
                "unknown_query_param",
                format!("unsupported query parameter '{key}'"),
            );
        }
    }

    let raw_filter = params.get("filter").map(String::as_str);
    let filter = match ConditionsFilter::parse(raw_filter) {
        Ok(f) => f,
        Err(msg) => return bad_request("invalid_filter", msg),
    };

    let route_id = match params
        .get("route_id")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(id) => {
            if id.len() > 96
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return bad_request(
                    "invalid_route_id",
                    "route_id must be <= 96 lowercase alphanumeric/hyphen characters",
                );
            }
            Some(id)
        }
        None => None,
    };

    let include_geometry = match params.get("include_geometry").map(|s| s.trim()) {
        None | Some("") => true,
        Some(s) if s.eq_ignore_ascii_case("true") => true,
        Some(s) if s.eq_ignore_ascii_case("false") => false,
        Some(_) => {
            return bad_request(
                "invalid_parameter",
                "include_geometry must be 'true' or 'false'",
            );
        }
    };

    match state.conditions.get_conditions().await {
        Ok(snapshot) => {
            let cache_header = if snapshot.stale {
                "no-store".to_string()
            } else {
                "public, max-age=300, s-maxage=600, stale-while-revalidate=600".to_string()
            };

            if filter == ConditionsFilter::All
                && route_id.is_none()
                && include_geometry
                && !snapshot.stale
                && let Some((bytes, etag)) = snapshot.default_preencoded
            {
                if etag_matches(&headers, &etag) {
                    return (
                        StatusCode::NOT_MODIFIED,
                        [(header::ETAG, etag), (header::CACHE_CONTROL, cache_header)],
                    )
                        .into_response();
                }
                state.abuse_guard.record_egress_bytes(bytes.len() as u64);
                return json_bytes_response(bytes, etag, cache_header);
            }

            let body = snapshot.into_response(filter, route_id, include_geometry);
            let etag = compute_conditions_etag(
                &body.updated_at,
                filter,
                route_id,
                include_geometry,
                body.total,
            );

            if !body.stale && etag_matches(&headers, &etag) {
                return (
                    StatusCode::NOT_MODIFIED,
                    [(header::ETAG, etag), (header::CACHE_CONTROL, cache_header)],
                )
                    .into_response();
            }

            let bytes = match serde_json::to_vec(&body) {
                Ok(v) => Bytes::from(v),
                Err(err) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        [(header::CACHE_CONTROL, "no-store")],
                        Json(ApiError {
                            error: "serialization_error".to_string(),
                            message: err.to_string(),
                        }),
                    )
                        .into_response();
                }
            };
            state.abuse_guard.record_egress_bytes(bytes.len() as u64);
            json_bytes_response(bytes, etag, cache_header)
        }
        Err(msg) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CACHE_CONTROL, "no-store")],
            Json(ApiError {
                error: "upstream_unavailable".to_string(),
                message: msg,
            }),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        conditions::{BoxFuture, ConditionsService, UpstreamFetcher},
        matcher::{BootstrapCounts, RouteMatcher},
        security::AbuseGuardConfig,
    };
    use axum::{body::Body, http::Request};
    use serde_json::json;
    use std::time::Duration;
    use tower::ServiceExt;

    struct StaticFetcher;

    impl UpstreamFetcher for StaticFetcher {
        fn fetch_raw_geojson(&self) -> BoxFuture<'_, anyhow::Result<serde_json::Value>> {
            Box::pin(async { Ok(json!({"type": "FeatureCollection", "features": []})) })
        }
    }

    #[tokio::test]
    async fn trailing_slash_aliases_return_ok() {
        let matcher = Arc::new(RouteMatcher::from_routes(Vec::new()));
        let conditions = Arc::new(ConditionsService::new(
            matcher,
            Arc::new(StaticFetcher),
            Duration::from_secs(60),
            100.0,
            Duration::from_secs(10),
        ));
        let bootstrap = BootstrapData::new(
            "https://example.com",
            "v1".to_string(),
            BootstrapCounts {
                routes: 0,
                places: 0,
                posts: 0,
            },
        );
        let guard = Arc::new(AbuseGuard::new(AbuseGuardConfig::default()));
        let app = build_router(AppState::new(conditions, bootstrap, 0, guard), "*");

        for path in [
            "/api/v1/health/",
            "/api/v1/bootstrap/",
            "/api/v1/conditions/",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 OK for {path}");
        }
    }
}
