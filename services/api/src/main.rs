use anyhow::{Context, Result};
use ride_atlas_api::{
    AppConfig,
    conditions::{ConditionsService, TxdotHttpFetcher},
    matcher::CatalogSnapshot,
    routes::{AppState, BootstrapData, build_router},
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
    let bootstrap = BootstrapData::new(
        &config.site_url,
        snapshot.catalog_version,
        snapshot.counts.clone(),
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
        max_in_flight: config.max_in_flight_requests,
        request_timeout: Duration::from_secs(config.request_timeout_secs),
        trusted_proxy_hops: config.trusted_proxy_hops,
        max_daily_egress_bytes,
    }));

    let app = build_router(
        AppState::new(conditions, bootstrap, routes_indexed, abuse_guard),
        &config.cors_allowed_origins,
    );

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;

    tracing::info!(
        port = config.port,
        routes_indexed = routes_indexed,
        places = snapshot.counts.places,
        posts = snapshot.counts.posts,
        trusted_proxy_hops = config.trusted_proxy_hops,
        rate_limit_per_min = config.rate_limit_per_min,
        global_rate_limit_per_min = config.global_rate_limit_per_min,
        max_daily_egress_mb = config.max_daily_egress_mb,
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
