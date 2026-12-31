use anyhow::{Context, Result};
use ride_atlas_api::{
    AppConfig,
    auth::{DevMemoryTokenVerifier, FirebaseJwtVerifier, TokenVerifier},
    conditions::{ConditionsService, TxdotHttpFetcher},
    engagement::{
        EngagementService, EngagementStore, FirestoreEngagementStore, InMemoryEngagementStore,
    },
    matcher::CatalogSnapshot,
    reports::{GitHubIssuesReportSink, InMemoryReportSink, ReportSink},
    routes::{AppState, BootstrapAuthConfig, BootstrapData, build_router},
    security::{AbuseGuard, AbuseGuardConfig, RateLimitConfig},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("ride_atlas_api=info,tower_http=warn"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();

    let config = AppConfig::from_env();
    let snapshot = CatalogSnapshot::load(&config.content_root).with_context(|| {
        format!(
            "failed to load catalog snapshot from '{}'",
            config.content_root.display()
        )
    })?;

    let routes_indexed = snapshot.matcher.route_count();
    let catalog_ids = Arc::new(snapshot.catalog_ids.clone());

    type CommunitySetup = (
        Option<Arc<dyn TokenVerifier>>,
        Option<Arc<EngagementService>>,
        Option<BootstrapAuthConfig>,
    );
    let backend = config.resolved_engagement_backend().to_string();
    let (token_verifier, engagement_service, auth_config): CommunitySetup = match backend.as_str() {
        "firestore" => {
            let project_id = config
                .firebase_project_id
                .clone()
                .context("FIREBASE_PROJECT_ID required for firestore backend")?;
            let verifier: Arc<dyn TokenVerifier> =
                Arc::new(FirebaseJwtVerifier::new(project_id.clone())?);
            let store: Arc<dyn EngagementStore> =
                Arc::new(FirestoreEngagementStore::new(project_id.clone())?);
            let service = Arc::new(EngagementService::new(
                store,
                snapshot.catalog_ids.clone(),
                Duration::from_secs(config.engagement_cache_ttl_secs),
            ));
            let web_auth = match (&config.firebase_web_api_key, &config.firebase_auth_domain) {
                (Some(api_key), Some(auth_domain)) => Some(BootstrapAuthConfig {
                    enabled: true,
                    project_id,
                    api_key: api_key.clone(),
                    auth_domain: auth_domain.clone(),
                    providers: vec!["apple".to_string(), "google".to_string()],
                }),
                _ => None,
            };
            (Some(verifier), Some(service), web_auth)
        }
        "memory" => {
            let verifier: Arc<dyn TokenVerifier> = match &config.firebase_project_id {
                Some(project_id) => Arc::new(FirebaseJwtVerifier::new(project_id.clone())?),
                None => Arc::new(DevMemoryTokenVerifier),
            };
            let store: Arc<dyn EngagementStore> = Arc::new(InMemoryEngagementStore::new());
            let service = Arc::new(EngagementService::new(
                store,
                snapshot.catalog_ids.clone(),
                Duration::from_secs(config.engagement_cache_ttl_secs),
            ));
            let web_auth = match (
                &config.firebase_project_id,
                &config.firebase_web_api_key,
                &config.firebase_auth_domain,
            ) {
                (Some(project_id), Some(api_key), Some(auth_domain)) => Some(BootstrapAuthConfig {
                    enabled: true,
                    project_id: project_id.clone(),
                    api_key: api_key.clone(),
                    auth_domain: auth_domain.clone(),
                    providers: vec!["apple".to_string(), "google".to_string()],
                }),
                (None, _, _) => Some(BootstrapAuthConfig {
                    enabled: true,
                    project_id: String::new(),
                    api_key: String::new(),
                    auth_domain: String::new(),
                    providers: vec!["dev".to_string()],
                }),
                _ => None,
            };
            (Some(verifier), Some(service), web_auth)
        }
        _ => (None, None, None),
    };

    let report_sink: Option<Arc<dyn ReportSink>> = if let Some(token) = &config.github_issues_token
    {
        Some(Arc::new(GitHubIssuesReportSink::new(
            token.clone(),
            config.github_repository.clone(),
        )?))
    } else if backend == "memory" {
        Some(Arc::new(InMemoryReportSink::new()))
    } else {
        None
    };

    let bootstrap = BootstrapData::new(
        &config.site_url,
        snapshot.catalog_version,
        snapshot.counts.clone(),
    )
    .with_engagement(
        engagement_service.is_some(),
        report_sink.is_some() && token_verifier.is_some(),
        auth_config,
    );

    let fetcher = Arc::new(TxdotHttpFetcher::new()?);
    let manual_advisories = Arc::new(snapshot.manual_advisories);
    let conditions = Arc::new(
        ConditionsService::new(
            Arc::new(snapshot.matcher),
            fetcher,
            Duration::from_secs(config.conditions_cache_ttl_secs),
            config.match_threshold_m,
            Duration::from_secs(config.upstream_failure_cooldown_secs),
        )
        .with_manual_advisories(manual_advisories.clone()),
    );

    let max_daily_egress_bytes = config.max_daily_egress_mb.saturating_mul(1024 * 1024);
    let abuse_guard = Arc::new(AbuseGuard::new(AbuseGuardConfig {
        per_ip: RateLimitConfig {
            per_minute: config.rate_limit_per_min,
            burst: config.rate_limit_burst,
            max_buckets: config.rate_limit_max_buckets,
        },
        global: RateLimitConfig {
            per_minute: config.global_rate_limit_per_min,
            burst: config.global_rate_limit_burst,
            max_buckets: 1,
        },
        health: RateLimitConfig {
            per_minute: 120,
            burst: 30,
            max_buckets: 2048,
        },
        user_write: RateLimitConfig {
            per_minute: config.user_write_rate_limit_per_min,
            burst: config.user_write_rate_limit_burst,
            max_buckets: 10_000,
        },
        user_report_per_hour: config.user_report_rate_limit_per_hour,
        user_report_burst: config.user_report_rate_limit_burst,
        max_in_flight: config.max_in_flight_requests,
        request_timeout: Duration::from_secs(config.request_timeout_secs),
        trusted_proxy_hops: config.trusted_proxy_hops,
        max_daily_egress_bytes,
        max_daily_firestore_writes: config.max_daily_firestore_writes,
        max_daily_reports: config.max_daily_reports,
    }));

    let app_state = AppState::new(conditions, bootstrap, routes_indexed, abuse_guard)
        .with_community(
            catalog_ids,
            token_verifier,
            engagement_service,
            report_sink.clone(),
        );

    let app = build_router(app_state, &config.cors_allowed_origins);

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;

    tracing::info!(
        port = config.port,
        routes_indexed = routes_indexed,
        places = snapshot.counts.places,
        posts = snapshot.counts.posts,
        engagement_backend = backend,
        reports_enabled = report_sink.is_some(),
        trusted_proxy_hops = config.trusted_proxy_hops,
        rate_limit_per_min = config.rate_limit_per_min,
        global_rate_limit_per_min = config.global_rate_limit_per_min,
        max_daily_egress_mb = config.max_daily_egress_mb,
        max_daily_firestore_writes = config.max_daily_firestore_writes,
        max_daily_reports = config.max_daily_reports,
        "ride-atlas-api listening"
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("HTTP server failed")?;

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
