use crate::{
    auth::{AuthError, AuthenticatedUser, TokenVerifier, extract_bearer_token},
    conditions::{ConditionsFilter, ConditionsService, compute_conditions_etag},
    engagement::{
        EngagementService, EntityKind, MAX_SYNC_ITEMS, SyncLocalRequest, UpdateEngagementRequest,
        UpdateProfileRequest, sanitize_display_name,
    },
    matcher::{BootstrapCounts, CatalogIds},
    reports::{
        CreateReportRequest, CreateReportResponse, ReportSink, ReportValidationError, prepare_issue,
    },
    security::{AbuseGuard, abuse_protection_middleware, rate_limited_response},
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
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
    pub engagement: String,
    pub reports: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapFeatures {
    pub blog: bool,
    pub conditions_api: bool,
    pub offline_packs: bool,
    pub engagement: bool,
    pub reports: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootstrapAuthConfig {
    pub enabled: bool,
    pub project_id: String,
    pub api_key: String,
    pub auth_domain: String,
    pub providers: Vec<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<BootstrapAuthConfig>,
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
                engagement: "/api/v1/engagement".to_string(),
                reports: "/api/v1/reports".to_string(),
            },
            counts,
            features: BootstrapFeatures {
                blog: true,
                conditions_api: true,
                offline_packs: true,
                engagement: false,
                reports: false,
            },
            auth: None,
        }
    }

    pub fn with_engagement(
        mut self,
        engagement_enabled: bool,
        reports_enabled: bool,
        auth: Option<BootstrapAuthConfig>,
    ) -> Self {
        self.features.engagement = engagement_enabled;
        self.features.reports = reports_enabled;
        self.auth = auth;
        self
    }
}

#[derive(Clone)]
pub struct AppState {
    pub conditions: Arc<ConditionsService>,
    pub bootstrap_json: Bytes,
    pub bootstrap_etag: String,
    pub routes_indexed: usize,
    pub abuse_guard: Arc<AbuseGuard>,
    pub site_url: String,
    pub catalog_ids: Arc<CatalogIds>,
    pub token_verifier: Option<Arc<dyn TokenVerifier>>,
    pub engagement: Option<Arc<EngagementService>>,
    pub reports: Option<Arc<dyn ReportSink>>,
}

impl AppState {
    pub fn new(
        conditions: Arc<ConditionsService>,
        bootstrap: BootstrapData,
        routes_indexed: usize,
        abuse_guard: Arc<AbuseGuard>,
    ) -> Self {
        let site_url = bootstrap.site_url.clone();
        let bootstrap_json = Bytes::from(serde_json::to_vec(&bootstrap).expect("bootstrap json"));
        use sha2::Digest;
        let digest = sha2::Sha256::digest(&bootstrap_json);
        let bootstrap_etag = format!("\"boot-{}\"", crate::matcher::encode_hex_prefix(&digest, 8));
        Self {
            conditions,
            bootstrap_json,
            bootstrap_etag,
            routes_indexed,
            abuse_guard,
            site_url,
            catalog_ids: Arc::new(CatalogIds::default()),
            token_verifier: None,
            engagement: None,
            reports: None,
        }
    }

    pub fn with_community(
        mut self,
        catalog_ids: Arc<CatalogIds>,
        token_verifier: Option<Arc<dyn TokenVerifier>>,
        engagement: Option<Arc<EngagementService>>,
        reports: Option<Arc<dyn ReportSink>>,
    ) -> Self {
        self.catalog_ids = catalog_ids;
        self.token_verifier = token_verifier;
        self.engagement = engagement;
        self.reports = reports;
        self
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
        .route("/api/v1/engagement", get(engagement_summary_handler))
        .route("/api/v1/engagement/", get(engagement_summary_handler))
        .route("/api/v1/engagement/{kind}/{id}", put(update_vote_handler))
        .route("/api/v1/me", delete(delete_me_handler))
        .route("/api/v1/me/engagement", get(me_engagement_handler))
        .route("/api/v1/me/sync-local", post(sync_local_handler))
        .route("/api/v1/me/profile", put(update_profile_handler))
        .route("/api/v1/reports", post(create_report_handler))
        .route("/api/v1/reports/", post(create_report_handler))
        .fallback(not_found_handler)
        .with_state(state)
        .layer(DefaultBodyLimit::max(16_384))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn_with_state(
            guard,
            abuse_protection_middleware,
        ))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}

fn build_cors_layer(cors_origins: &str) -> CorsLayer {
    let base = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::OPTIONS,
            Method::POST,
            Method::PUT,
            Method::DELETE,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::IF_NONE_MATCH,
        ]);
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

fn api_error(status: StatusCode, error: &str, message: impl Into<String>) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(ApiError {
            error: error.to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

fn bad_request(error: &str, message: impl Into<String>) -> Response {
    api_error(StatusCode::BAD_REQUEST, error, message)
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

fn is_valid_catalog_slug(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn require_user(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<AuthenticatedUser, Box<Response>> {
    let Some(verifier) = &state.token_verifier else {
        return Err(Box::new(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth_disabled",
            "User sign-in is not configured on this server.",
        )));
    };
    let Some(token) = extract_bearer_token(headers) else {
        return Err(Box::new(api_error(
            StatusCode::UNAUTHORIZED,
            "missing_token",
            "Sign in required.",
        )));
    };
    verifier
        .verify_id_token(token)
        .await
        .map_err(|err| match err {
            AuthError::MissingToken => Box::new(api_error(
                StatusCode::UNAUTHORIZED,
                "missing_token",
                "Sign in required.",
            )),
            AuthError::InvalidToken(msg) => {
                Box::new(api_error(StatusCode::UNAUTHORIZED, "invalid_token", msg))
            }
            AuthError::VerifierUnavailable(msg) => {
                tracing::warn!(error = %msg, "JWT verifier unavailable");
                Box::new(api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "auth_unavailable",
                    "Authentication service temporarily unavailable.",
                ))
            }
        })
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

    let cache_control = "public, max-age=60, s-maxage=60".to_string();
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
            if !is_valid_catalog_slug(id) {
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
                    return api_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "serialization_error",
                        err.to_string(),
                    );
                }
            };
            state.abuse_guard.record_egress_bytes(bytes.len() as u64);
            json_bytes_response(bytes, etag, cache_header)
        }
        Err(msg) => api_error(StatusCode::SERVICE_UNAVAILABLE, "upstream_unavailable", msg),
    }
}

async fn engagement_summary_handler(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if raw_query.as_deref().is_some_and(|q| !q.is_empty()) {
        return bad_request(
            "unknown_query_param",
            "engagement summary does not accept query parameters",
        );
    }

    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };

    match service.get_summary_encoded().await {
        Ok((bytes, etag)) => {
            let cache_control = "public, max-age=30, s-maxage=60".to_string();
            if etag_matches(&headers, &etag) {
                return (
                    StatusCode::NOT_MODIFIED,
                    [(header::ETAG, etag), (header::CACHE_CONTROL, cache_control)],
                )
                    .into_response();
            }
            state.abuse_guard.record_egress_bytes(bytes.len() as u64);
            json_bytes_response(bytes, etag, cache_control)
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to fetch engagement summary");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not load engagement counts right now.",
            )
        }
    }
}

async fn me_engagement_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };

    match service
        .get_user_state(&user.uid, user.display_name.as_deref())
        .await
    {
        Ok(data) => (
            StatusCode::OK,
            [(header::CACHE_CONTROL, "no-store")],
            Json(data),
        )
            .into_response(),
        Err(err) => {
            tracing::warn!(error = %err, "failed to fetch user engagement state");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not load your saved reactions right now.",
            )
        }
    }
}

async fn update_vote_handler(
    State(state): State<AppState>,
    Path((raw_kind, id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<UpdateEngagementRequest>,
) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    if let Err(retry_after) = state.abuse_guard.user_write_limiter.check(&user.uid) {
        return rate_limited_response("user_rate_limited", retry_after);
    }
    if state.abuse_guard.write_budget.is_exceeded() {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "write_budget_guard_active",
            "Daily write limit reached; please try again tomorrow.",
        );
    }
    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };
    let Some(kind) = EntityKind::parse(&raw_kind) else {
        return bad_request("invalid_kind", "kind must be route, place, or post");
    };
    if !is_valid_catalog_slug(&id) {
        return bad_request("invalid_id", "invalid catalog object id");
    }
    if let Err(msg) = payload.validate_for(kind) {
        return bad_request("invalid_payload", msg);
    }
    if !service.catalog_ids.contains(kind.as_str(), &id) {
        return api_error(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{} '{}' not found", kind.as_str(), id),
        );
    }

    match service
        .update_vote(&user.uid, kind, &id, payload, user.display_name.as_deref())
        .await
    {
        Ok((resp, writes)) => {
            state.abuse_guard.record_firestore_writes(writes);
            (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(resp),
            )
                .into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to update vote");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not save your reaction right now.",
            )
        }
    }
}

async fn sync_local_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SyncLocalRequest>,
) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    if let Err(retry_after) = state.abuse_guard.user_write_limiter.check(&user.uid) {
        return rate_limited_response("user_rate_limited", retry_after);
    }
    if payload.rode_routes.len() > MAX_SYNC_ITEMS
        || payload.been_places.len() > MAX_SYNC_ITEMS
        || payload.bookmarked_routes.len() > MAX_SYNC_ITEMS
        || payload.bookmarked_places.len() > MAX_SYNC_ITEMS
    {
        return bad_request(
            "too_many_items",
            format!("at most {MAX_SYNC_ITEMS} routes or places can be synced at once"),
        );
    }
    if state.abuse_guard.write_budget.is_exceeded() {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "write_budget_guard_active",
            "Daily write limit reached; please try again tomorrow.",
        );
    }
    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };

    match service
        .sync_local(
            &user.uid,
            payload.rode_routes,
            payload.been_places,
            payload.bookmarked_routes,
            payload.bookmarked_places,
            user.display_name.as_deref(),
        )
        .await
    {
        Ok((resp, writes)) => {
            state.abuse_guard.record_firestore_writes(writes);
            (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(resp),
            )
                .into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to sync local check-ins");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not sync local check-ins right now.",
            )
        }
    }
}

async fn update_profile_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateProfileRequest>,
) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    if let Err(retry_after) = state.abuse_guard.user_write_limiter.check(&user.uid) {
        return rate_limited_response("user_rate_limited", retry_after);
    }
    if state.abuse_guard.write_budget.is_exceeded() {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "write_budget_guard_active",
            "Daily write limit reached; please try again tomorrow.",
        );
    }
    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };

    match service
        .update_profile(&user.uid, payload.display_name, payload.bike)
        .await
    {
        Ok((profile, writes)) => {
            state.abuse_guard.record_firestore_writes(writes);
            (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(profile),
            )
                .into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to update profile");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not update your profile right now.",
            )
        }
    }
}

async fn delete_me_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    if let Err(retry_after) = state.abuse_guard.user_write_limiter.check(&user.uid) {
        return rate_limited_response("user_rate_limited", retry_after);
    }
    let Some(service) = &state.engagement else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "engagement_disabled",
            "Engagement features are not enabled.",
        );
    };

    match service.delete_user(&user.uid).await {
        Ok(writes) => {
            state.abuse_guard.record_firestore_writes(writes);
            (
                StatusCode::NO_CONTENT,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to delete user data");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "engagement_unavailable",
                "Could not delete your account data right now.",
            )
        }
    }
}

async fn create_report_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateReportRequest>,
) -> Response {
    let user = match require_user(&state, &headers).await {
        Ok(u) => u,
        Err(resp) => return *resp,
    };
    let Some(sink) = &state.reports else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "reports_disabled",
            "In-app reporting is not configured on this server.",
        );
    };
    if let Err(retry_after) = state.abuse_guard.user_report_limiter.check(&user.uid) {
        return rate_limited_response("report_rate_limited", retry_after);
    }
    if state.abuse_guard.report_budget.is_exceeded() {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "report_budget_guard_active",
            "Daily report submission limit reached. Please try again tomorrow.",
        );
    }

    let (reporter_name, reporter_bike) = match &state.engagement {
        Some(service) => match service
            .get_user_state(&user.uid, user.display_name.as_deref())
            .await
        {
            Ok(me) => (me.profile.display_name, me.profile.bike),
            Err(_) => (sanitize_display_name(user.display_name.as_deref()), None),
        },
        None => (sanitize_display_name(user.display_name.as_deref()), None),
    };

    let issue = match prepare_issue(
        &payload,
        &state.catalog_ids,
        &state.site_url,
        &user.uid,
        &reporter_name,
        reporter_bike.as_deref(),
    ) {
        Ok(issue) => issue,
        Err(ReportValidationError::BadRequest(msg)) => return bad_request("invalid_report", msg),
        Err(ReportValidationError::NotFound(msg)) => {
            return api_error(StatusCode::NOT_FOUND, "not_found", msg);
        }
    };

    match sink.submit_report(issue).await {
        Ok(submitted) => {
            state.abuse_guard.record_report_submitted();
            (
                StatusCode::CREATED,
                [(header::CACHE_CONTROL, "no-store")],
                Json(CreateReportResponse {
                    status: "submitted".to_string(),
                    issue_number: submitted.issue_number,
                    issue_url: submitted.issue_url,
                }),
            )
                .into_response()
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to submit report issue");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "report_submission_failed",
                "Could not submit your report right now. Please try again later.",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        auth::DevMemoryTokenVerifier,
        conditions::{BoxFuture, ConditionsService, UpstreamFetcher},
        engagement::InMemoryEngagementStore,
        matcher::{BootstrapCounts, RouteMatcher},
        reports::{InMemoryReportSink, ReportCategory, ReportTargetKind},
        security::AbuseGuardConfig,
    };
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use std::time::Duration;
    use tower::ServiceExt;

    struct StaticFetcher;

    impl UpstreamFetcher for StaticFetcher {
        fn fetch_raw_geojson(&self) -> BoxFuture<'_, anyhow::Result<serde_json::Value>> {
            Box::pin(async { Ok(json!({"type": "FeatureCollection", "features": []})) })
        }
    }

    fn test_app(guard_cfg: AbuseGuardConfig) -> (Router, Arc<InMemoryReportSink>) {
        let matcher = Arc::new(RouteMatcher::from_routes(Vec::new()));
        let conditions = Arc::new(ConditionsService::new(
            matcher,
            Arc::new(StaticFetcher),
            Duration::from_secs(60),
            100.0,
            Duration::from_secs(10),
        ));
        let mut catalog_ids = CatalogIds::default();
        catalog_ids
            .routes
            .insert("test-loop".to_string(), "Test Loop".to_string());
        catalog_ids
            .places
            .insert("test-cafe".to_string(), "Test Cafe".to_string());
        catalog_ids
            .posts
            .insert("test-post".to_string(), "Test Post".to_string());
        let catalog_arc = Arc::new(catalog_ids.clone());

        let bootstrap = BootstrapData::new(
            "https://example.com",
            "v1".to_string(),
            BootstrapCounts {
                routes: 1,
                places: 1,
                posts: 1,
            },
        )
        .with_engagement(true, true, None);
        let guard = Arc::new(AbuseGuard::new(guard_cfg));
        let engagement = Arc::new(EngagementService::new(
            Arc::new(InMemoryEngagementStore::new()),
            catalog_ids,
            Duration::from_secs(30),
        ));
        let report_sink = Arc::new(InMemoryReportSink::new());
        let app = build_router(
            AppState::new(conditions, bootstrap, 1, guard).with_community(
                catalog_arc,
                Some(Arc::new(DevMemoryTokenVerifier)),
                Some(engagement),
                Some(report_sink.clone()),
            ),
            "*",
        );
        (app, report_sink)
    }

    #[tokio::test]
    async fn trailing_slash_aliases_return_ok() {
        let (app, _) = test_app(AbuseGuardConfig::default());

        for path in [
            "/api/v1/health/",
            "/api/v1/bootstrap/",
            "/api/v1/conditions/",
            "/api/v1/engagement/",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 OK for {path}");
        }
    }

    #[tokio::test]
    async fn write_endpoints_reject_unauthenticated_and_conditions_rejects_post() {
        let (app, _) = test_app(AbuseGuardConfig::default());

        let cond_post = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/conditions")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cond_post.status(), StatusCode::METHOD_NOT_ALLOWED);

        let vote_unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/engagement/route/test-loop")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"liked":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vote_unauth.status(), StatusCode::UNAUTHORIZED);

        let report_unauth = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/reports")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"kind":"general","category":"site_bug","message":"Button does not respond on mobile."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(report_unauth.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn authenticated_engagement_and_report_lifecycle() {
        let (app, report_sink) = test_app(AbuseGuardConfig::default());

        // Vote on unknown route -> 404
        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/engagement/route/nope")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"liked":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        // Like + ride on valid route
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/engagement/route/test-loop")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"liked":true,"rode":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["likes"], 1);
        assert_eq!(body["rode_count"], 1);

        // Update profile
        let prof_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/me/profile")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"display_name":"TX Alex","bike":"BMW R1250GS"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(prof_resp.status(), StatusCode::OK);

        // Submit report -> 201 Created and includes profile bike
        let req_body = serde_json::to_vec(&CreateReportRequest {
            kind: ReportTargetKind::Route,
            id: Some("test-loop".to_string()),
            category: ReportCategory::RoadClosure,
            message: "Bridge closed due to flooding near mile 5.".to_string(),
            page_path: Some("/routes/test-loop/".to_string()),
        })
        .unwrap();
        let rep_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/reports")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(req_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rep_resp.status(), StatusCode::CREATED);
        let issues = report_sink.submitted();
        assert_eq!(issues.len(), 1);
        assert!(issues[0].body.contains("TX Alex (BMW R1250GS)"));

        // Delete account -> 204 and counters return to empty
        let del_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri("/api/v1/me")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);

        let sum_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/engagement")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let sum_bytes = sum_resp.into_body().collect().await.unwrap().to_bytes();
        let sum_json: Value = serde_json::from_slice(&sum_bytes).unwrap();
        assert_eq!(sum_json["routes"], json!({}));

        // Bookmark-only toggle and sync-local bookmark migration keep public summary empty
        let bm_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/engagement/route/test-loop")
                    .header(header::AUTHORIZATION, "Bearer dev:u2:Sam")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"bookmarked":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bm_resp.status(), StatusCode::OK);
        let bm_bytes = bm_resp.into_body().collect().await.unwrap().to_bytes();
        let bm_json: Value = serde_json::from_slice(&bm_bytes).unwrap();
        assert_eq!(bm_json["bookmarked"], true);
        assert_eq!(bm_json["likes"], 0);

        let sync_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/me/sync-local")
                    .header(header::AUTHORIZATION, "Bearer dev:u2:Sam")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"bookmarked_routes":["test-loop","unknown"],"bookmarked_places":[]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sync_resp.status(), StatusCode::OK);
        let sync_bytes = sync_resp.into_body().collect().await.unwrap().to_bytes();
        let sync_json: Value = serde_json::from_slice(&sync_bytes).unwrap();
        assert_eq!(sync_json["routes"]["test-loop"]["bookmarked"], true);
        assert!(sync_json["routes"].get("unknown").is_none());

        let sum_after = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/engagement")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let sum_after_bytes = sum_after.into_body().collect().await.unwrap().to_bytes();
        let sum_after_json: Value = serde_json::from_slice(&sum_after_bytes).unwrap();
        assert_eq!(sum_after_json["routes"], json!({}));
    }

    #[test]
    fn bootstrap_etag_changes_when_features_or_auth_change() {
        let matcher = Arc::new(RouteMatcher::from_routes(Vec::new()));
        let conditions = Arc::new(ConditionsService::new(
            matcher,
            Arc::new(StaticFetcher),
            Duration::from_secs(60),
            100.0,
            Duration::from_secs(10),
        ));
        let counts = BootstrapCounts {
            routes: 1,
            places: 1,
            posts: 1,
        };
        let b1 = BootstrapData::new(
            "https://example.com",
            "same-ver".to_string(),
            counts.clone(),
        );
        let b2 = BootstrapData::new("https://example.com", "same-ver".to_string(), counts)
            .with_engagement(
                true,
                true,
                Some(BootstrapAuthConfig {
                    enabled: true,
                    project_id: "proj".to_string(),
                    api_key: "key".to_string(),
                    auth_domain: "auth.example.com".to_string(),
                    providers: vec!["apple".to_string(), "google".to_string()],
                }),
            );
        let s1 = AppState::new(
            conditions.clone(),
            b1,
            1,
            Arc::new(AbuseGuard::new(AbuseGuardConfig::default())),
        );
        let s2 = AppState::new(
            conditions,
            b2,
            1,
            Arc::new(AbuseGuard::new(AbuseGuardConfig::default())),
        );
        assert_ne!(s1.bootstrap_etag, s2.bootstrap_etag);
    }

    #[tokio::test]
    async fn enforces_write_and_report_budget_guards() {
        let cfg = AbuseGuardConfig {
            max_daily_firestore_writes: 0,
            max_daily_reports: 0,
            ..Default::default()
        };
        let (app, _) = test_app(cfg);

        let vote_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/v1/engagement/route/test-loop")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"liked":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vote_resp.status(), StatusCode::SERVICE_UNAVAILABLE);

        let report_resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/reports")
                    .header(header::AUTHORIZATION, "Bearer dev:u1:Alex")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"kind":"general","category":"site_bug","message":"Report budget should block this request."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(report_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
