use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use catalog_model::ResolvedRoadAdvisory;
use http_body_util::BodyExt;
use ride_atlas_api::{
    conditions::{BoxFuture, ConditionsResponse, ConditionsService, UpstreamFetcher},
    matcher::{BootstrapCounts, RouteMatcher},
    routes::{ApiError, AppState, BootstrapData, HealthResponse, build_router},
    security::{AbuseGuard, AbuseGuardConfig, RateLimitConfig},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tower::ServiceExt;

struct MockFetcher {
    calls: AtomicUsize,
    responses: Mutex<VecDeque<anyhow::Result<Value>>>,
}

impl MockFetcher {
    fn with_responses(responses: Vec<anyhow::Result<Value>>) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl UpstreamFetcher for MockFetcher {
    fn fetch_raw_geojson(&self) -> BoxFuture<'_, anyhow::Result<Value>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let next = self
            .responses
            .lock()
            .expect("mock lock")
            .pop_front()
            .unwrap_or_else(|| Err(anyhow::anyhow!("no mock response queued")));
        Box::pin(async move { next })
    }
}

fn sample_txdot_geojson() -> Value {
    json!({
        "type": "FeatureCollection",
        "features": [
            {
                "type": "Feature",
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[-99.7500, 29.7100], [-99.7500, 29.7400]]
                },
                "properties": {
                    "CNSTRNT_TYPE_CD": "C",
                    "RTE_NM": "RM0336",
                    "COND_LMT_FROM_DSCR": "Leakey",
                    "COND_LMT_TO_DSCR": "PR 41",
                    "COND_DSCR": "<p>Chip seal &amp; loose gravel</p>",
                    "CNSTRNT_DETOUR_FLAG": "N"
                }
            },
            {
                "type": "Feature",
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[-98.2000, 30.3000], [-98.2000, 30.3200]]
                },
                "properties": {
                    "CNSTRNT_TYPE_CD": "Z",
                    "RTE_NM": "FM1431",
                    "COND_LMT_FROM_DSCR": "Bridge",
                    "COND_LMT_TO_DSCR": "Oak St",
                    "COND_DSCR": "Road closed for bridge work",
                    "CNSTRNT_DETOUR_FLAG": "Y"
                }
            }
        ]
    })
}

fn test_state_with_guard(
    fetcher: Arc<dyn UpstreamFetcher>,
    ttl: Duration,
    cooldown: Duration,
    guard_config: AbuseGuardConfig,
) -> AppState {
    let matcher = Arc::new(RouteMatcher::from_routes(vec![
        (
            "the-three-twisted-sisters-circuit".to_string(),
            vec![[-99.7500, 29.7000], [-99.7500, 29.8000]],
        ),
        (
            "cow-creek-road".to_string(),
            vec![[-98.0500, 30.5000], [-98.0500, 30.5500]],
        ),
    ]));
    let routes_indexed = matcher.route_count();
    let conditions = Arc::new(ConditionsService::new(
        matcher, fetcher, ttl, 150.0, cooldown,
    ));
    let bootstrap = BootstrapData::new(
        "https://ride.v79tx.com",
        "deadbeef12345678".to_string(),
        BootstrapCounts {
            routes: routes_indexed,
            places: 12,
            posts: 3,
        },
    );
    let abuse_guard = Arc::new(AbuseGuard::new(guard_config));
    AppState::new(conditions, bootstrap, routes_indexed, abuse_guard)
}

fn test_state(fetcher: Arc<dyn UpstreamFetcher>, ttl: Duration) -> AppState {
    test_state_with_guard(
        fetcher,
        ttl,
        Duration::ZERO,
        AbuseGuardConfig {
            per_ip: RateLimitConfig {
                per_minute: 600,
                burst: 100,
                max_buckets: 1000,
            },
            global: RateLimitConfig {
                per_minute: 600,
                burst: 100,
                max_buckets: 1,
            },
            ..AbuseGuardConfig::default()
        },
    )
}

async fn read_json<T: serde::de::DeserializeOwned>(resp: axum::response::Response) -> T {
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("decode json")
}

#[tokio::test]
async fn health_and_bootstrap_return_expected_metadata_and_security_headers() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![]));
    let app = build_router(test_state(fetcher, Duration::from_secs(600)), "*");

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);
    assert_eq!(
        health_resp
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        health_resp
            .headers()
            .get(header::X_FRAME_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert!(
        health_resp
            .headers()
            .contains_key(header::STRICT_TRANSPORT_SECURITY)
    );
    let health: HealthResponse = read_json(health_resp).await;
    assert_eq!(health.status, "ok");
    assert_eq!(health.routes_indexed, 2);
    assert!(!health.cache_warm);

    let boot_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(boot_resp.status(), StatusCode::OK);
    let cache_ctrl = boot_resp
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(cache_ctrl.contains("s-maxage=600"));
    assert!(boot_resp.headers().contains_key(header::ETAG));
    let boot: BootstrapData = read_json(boot_resp).await;
    assert_eq!(boot.schema_version, 1);
    assert_eq!(boot.catalog_version, "deadbeef12345678");
    assert_eq!(boot.counts.routes, 2);
    assert_eq!(boot.counts.places, 12);
    assert_eq!(boot.counts.posts, 3);
    assert!(boot.features.conditions_api);
}

#[tokio::test]
async fn conditions_caches_upstream_matches_routes_and_filters() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![
        Ok(sample_txdot_geojson()),
    ]));
    let app = build_router(
        test_state(fetcher.clone(), Duration::from_secs(600)),
        "https://ride.v79tx.com",
    );

    let resp1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1: ConditionsResponse = read_json(resp1).await;
    assert_eq!(fetcher.call_count(), 1);
    assert_eq!(body1.total, 2);
    assert!(!body1.stale);
    assert!(body1.features.as_ref().is_some_and(|f| f.len() == 2));
    assert_eq!(body1.alerts[0].kind, "Z");
    assert_eq!(body1.alerts[0].source.as_deref(), Some("txdot"));
    assert_eq!(
        body1.alerts[0].source_label.as_deref(),
        Some("TxDOT DriveTexas")
    );
    assert_eq!(
        body1.alerts[0].source_url.as_deref(),
        Some("https://drivetexas.org")
    );
    assert_eq!(body1.alerts[1].road, "RM 336");
    assert_eq!(
        body1.alerts[1].route_ids,
        vec!["the-three-twisted-sisters-circuit"]
    );

    let resp2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?route_id=the-three-twisted-sisters-circuit&filter=chip_seal&include_geometry=false")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);
    let body2: ConditionsResponse = read_json(resp2).await;
    assert_eq!(fetcher.call_count(), 1);
    assert_eq!(body2.total, 1);
    assert_eq!(body2.alerts[0].road, "RM 336");
    assert!(body2.features.is_none());

    let resp3 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?filter=closures")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp3.status(), StatusCode::OK);
    let body3: ConditionsResponse = read_json(resp3).await;
    assert_eq!(body3.total, 1);
    assert_eq!(body3.alerts[0].kind, "Z");

    let bad = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?filter=bogus")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let err: ApiError = read_json(bad).await;
    assert_eq!(err.error, "invalid_filter");
}

#[tokio::test]
async fn conditions_serves_stale_when_upstream_fails_after_warm_cache() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![
        Ok(sample_txdot_geojson()),
        Err(anyhow::anyhow!("upstream timeout")),
    ]));
    let app = build_router(test_state(fetcher.clone(), Duration::ZERO), "*");

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let first_body: ConditionsResponse = read_json(first).await;
    assert!(!first_body.stale);

    let second = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let second_body: ConditionsResponse = read_json(second).await;
    assert_eq!(fetcher.call_count(), 2);
    assert!(second_body.stale);
    assert_eq!(second_body.total, 2);
    assert!(
        second_body
            .upstream_error
            .as_deref()
            .is_some_and(|e| e.contains("timeout"))
    );
}

#[tokio::test]
async fn cold_cache_upstream_failure_respects_cooldown_and_returns_503() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![
        Err(anyhow::anyhow!("connection refused")),
        Ok(sample_txdot_geojson()),
    ]));
    let app = build_router(
        test_state_with_guard(
            fetcher.clone(),
            Duration::from_secs(600),
            Duration::from_secs(30),
            AbuseGuardConfig::default(),
        ),
        "*",
    );

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::SERVICE_UNAVAILABLE);
    let err: ApiError = read_json(first).await;
    assert_eq!(err.error, "upstream_unavailable");
    assert_eq!(fetcher.call_count(), 1);

    let second = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(fetcher.call_count(), 1);
}

#[tokio::test]
async fn xff_spoofing_cannot_bypass_per_ip_rate_limit() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![]));
    let app = build_router(
        test_state_with_guard(
            fetcher,
            Duration::from_secs(600),
            Duration::from_secs(30),
            AbuseGuardConfig {
                per_ip: RateLimitConfig {
                    per_minute: 6,
                    burst: 2,
                    max_buckets: 100,
                },
                trusted_proxy_hops: 1,
                ..AbuseGuardConfig::default()
            },
        ),
        "*",
    );

    // Spoofing different left-side IPs must still share the right-most proxy IP bucket.
    for fake in ["1.1.1.1", "2.2.2.2"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/bootstrap")
                    .header("x-forwarded-for", format!("{fake}, 203.0.113.50"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .header("x-forwarded-for", "3.3.3.3, 203.0.113.50")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers().contains_key(header::RETRY_AFTER));
    let err: ApiError = read_json(blocked).await;
    assert_eq!(err.error, "rate_limited");

    // Different real IP on the right side is unaffected.
    let other_ip = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .header("x-forwarded-for", "3.3.3.3, 203.0.113.51")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other_ip.status(), StatusCode::OK);
}

#[tokio::test]
async fn global_rate_limit_stops_distributed_ips() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![]));
    let app = build_router(
        test_state_with_guard(
            fetcher,
            Duration::from_secs(600),
            Duration::from_secs(30),
            AbuseGuardConfig {
                global: RateLimitConfig {
                    per_minute: 6,
                    burst: 2,
                    max_buckets: 1,
                },
                ..AbuseGuardConfig::default()
            },
        ),
        "*",
    );

    for ip in ["198.51.100.1", "198.51.100.2"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/bootstrap")
                    .header("x-forwarded-for", ip)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let third = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .header("x-forwarded-for", "198.51.100.3")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(third.status(), StatusCode::TOO_MANY_REQUESTS);
    let err: ApiError = read_json(third).await;
    assert_eq!(err.error, "global_rate_limited");
}

#[tokio::test]
async fn daily_egress_budget_trips_circuit_breaker() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![]));
    let app = build_router(
        test_state_with_guard(
            fetcher,
            Duration::from_secs(600),
            Duration::from_secs(30),
            AbuseGuardConfig {
                max_daily_egress_bytes: 100,
                ..AbuseGuardConfig::default()
            },
        ),
        "*",
    );

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);

    // Bootstrap JSON is > 100 bytes, so the 2nd request must trip the budget circuit breaker.
    let second = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(second.headers().contains_key(header::RETRY_AFTER));
    let err: ApiError = read_json(second).await;
    assert_eq!(err.error, "budget_guard_active");
}

#[tokio::test]
async fn health_is_separately_rate_limited_for_public_callers_but_exempts_googlehc() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![]));
    let app = build_router(
        test_state_with_guard(
            fetcher,
            Duration::from_secs(600),
            Duration::from_secs(30),
            AbuseGuardConfig {
                health: RateLimitConfig {
                    per_minute: 6,
                    burst: 1,
                    max_buckets: 100,
                },
                ..AbuseGuardConfig::default()
            },
        ),
        "*",
    );

    let r1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .header("x-forwarded-for", "203.0.113.80")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r1.status(), StatusCode::OK);

    let r2 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .header("x-forwarded-for", "203.0.113.80")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r2.status(), StatusCode::TOO_MANY_REQUESTS);

    // Cloud Run health check probe stays exempt
    let probe = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .header("x-forwarded-for", "203.0.113.80")
                .header(header::USER_AGENT, "GoogleHC/1.0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(probe.status(), StatusCode::OK);
}

#[tokio::test]
async fn method_uri_length_unknown_paths_and_etag_304_work() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![
        Ok(sample_txdot_geojson()),
    ]));
    let app = build_router(test_state(fetcher, Duration::from_secs(600)), "*");

    // POST -> 405 Method Not Allowed
    let post = app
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
    assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        post.headers()
            .get(header::ALLOW)
            .and_then(|v| v.to_str().ok()),
        Some("GET, HEAD, OPTIONS")
    );

    // > 512 byte URI -> 414 URI Too Long
    let long_uri = format!("/api/v1/conditions?route_id={}", "a".repeat(520));
    let uri_414 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(long_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(uri_414.status(), StatusCode::URI_TOO_LONG);
    let err_414: ApiError = read_json(uri_414).await;
    assert_eq!(err_414.error, "uri_too_long");

    // Scanner path -> 404 Not Found
    let not_found = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/wp-admin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(not_found.status(), StatusCode::NOT_FOUND);
    let err_404: ApiError = read_json(not_found).await;
    assert_eq!(err_404.error, "not_found");

    // Bootstrap ETag -> 304
    let boot = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(boot.status(), StatusCode::OK);
    let boot_etag = boot
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let boot_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap")
                .header(header::IF_NONE_MATCH, boot_etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(boot_304.status(), StatusCode::NOT_MODIFIED);
    let empty_bytes = boot_304.into_body().collect().await.unwrap().to_bytes();
    assert!(empty_bytes.is_empty());

    // Conditions ETag -> 304
    let cond = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cond.status(), StatusCode::OK);
    let cond_etag = cond
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let cond_cache = cond
        .headers()
        .get(header::CACHE_CONTROL)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cond_cache.contains("s-maxage=600"));

    let cond_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions")
                .header(header::IF_NONE_MATCH, cond_etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cond_304.status(), StatusCode::NOT_MODIFIED);

    // Anti-cache-busting & validation
    let cb_cond = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?cb=999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb_cond.status(), StatusCode::BAD_REQUEST);
    let cb_err: ApiError = read_json(cb_cond).await;
    assert_eq!(cb_err.error, "unknown_query_param");

    let bad_route = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?route_id=../etc/passwd")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_route.status(), StatusCode::BAD_REQUEST);
    let route_err: ApiError = read_json(bad_route).await;
    assert_eq!(route_err.error, "invalid_route_id");

    let cb_boot = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/bootstrap?foo=bar")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb_boot.status(), StatusCode::BAD_REQUEST);
    let boot_err: ApiError = read_json(cb_boot).await;
    assert_eq!(boot_err.error, "unknown_query_param");
}

#[tokio::test]
async fn manual_advisories_merge_filter_by_validity_and_strip_comments() {
    let fetcher = Arc::new(MockFetcher::with_responses(vec![Ok(json!({
        "type": "FeatureCollection",
        "features": []
    }))]));
    let matcher = Arc::new(RouteMatcher::from_routes(vec![(
        "willow-city-loop-enchanted-rock-run".to_string(),
        vec![[-98.85, 30.43], [-98.84, 30.44]],
    )]));
    let advisories = Arc::new(vec![
        ResolvedRoadAdvisory {
            id: "active-county-closure".to_string(),
            road: "Willow City Loop".to_string(),
            kind: "Z".to_string(),
            severity: "critical".to_string(),
            seal: false,
            from: "TX-16".to_string(),
            to: "FM 1323".to_string(),
            desc: "Low-water crossing closed by county.".to_string(),
            detour: true,
            lat: Some(30.4374),
            lon: Some(-98.8486),
            route_ids: vec!["willow-city-loop-enchanted-rock-run".to_string()],
            source: "curated".to_string(),
            source_label: "Gillespie County Road Dept".to_string(),
            source_url: Some("https://www.gillespiecounty.org/".to_string()),
            verified_on: "2026-12-16".to_string(),
            valid_until: "2099-12-31".to_string(),
        },
        ResolvedRoadAdvisory {
            id: "expired-county-work".to_string(),
            road: "CR 308".to_string(),
            kind: "C".to_string(),
            severity: "info".to_string(),
            seal: false,
            from: String::new(),
            to: String::new(),
            desc: "Old county patching.".to_string(),
            detour: false,
            lat: None,
            lon: None,
            route_ids: vec![],
            source: "curated".to_string(),
            source_label: "County Dept".to_string(),
            source_url: None,
            verified_on: "2020-01-01".to_string(),
            valid_until: "2020-01-10".to_string(),
        },
    ]);

    let conditions = Arc::new(
        ConditionsService::new(
            matcher,
            fetcher,
            Duration::from_secs(600),
            150.0,
            Duration::ZERO,
        )
        .with_manual_advisories(advisories),
    );
    let bootstrap = BootstrapData::new(
        "https://ride.v79tx.com",
        "deadbeef12345678".to_string(),
        BootstrapCounts {
            routes: 1,
            places: 0,
            posts: 0,
        },
    );
    let abuse_guard = Arc::new(AbuseGuard::new(AbuseGuardConfig {
        per_ip: RateLimitConfig {
            per_minute: 60,
            burst: 20,
            max_buckets: 100,
        },
        global: RateLimitConfig {
            per_minute: 300,
            burst: 100,
            max_buckets: 1,
        },
        health: RateLimitConfig {
            per_minute: 60,
            burst: 20,
            max_buckets: 100,
        },
        max_in_flight: 16,
        request_timeout: Duration::from_secs(5),
        trusted_proxy_hops: 1,
        max_daily_egress_bytes: 10 * 1024 * 1024,
        ..AbuseGuardConfig::default()
    }));
    let app = build_router(AppState::new(conditions, bootstrap, 1, abuse_guard), "*");

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/conditions?route_id=willow-city-loop-enchanted-rock-run&filter=closures")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: ConditionsResponse = read_json(resp).await;
    assert_eq!(body.total, 1);
    assert_eq!(body.alerts[0].id, "active-county-closure");
    assert_eq!(body.alerts[0].source.as_deref(), Some("curated"));
    assert_eq!(body.alerts[0].verified_on.as_deref(), Some("2026-12-16"));
    assert_eq!(body.alerts[0].valid_until.as_deref(), Some("2099-12-31"));
    assert_eq!(
        body.alerts[0].source_label.as_deref(),
        Some("Gillespie County Road Dept")
    );
    assert_eq!(
        body.alerts[0].source_url.as_deref(),
        Some("https://www.gillespiecounty.org/")
    );
    assert!(body.features.as_ref().is_some_and(|f| f.len() == 1));
}
