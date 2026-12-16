pub mod conditions;
pub mod matcher;
pub mod routes;
pub mod security;

use std::path::PathBuf;

pub const DEFAULT_CORS_ALLOWED_ORIGINS: &str = "https://ride.v79tx.com";

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub port: u16,
    pub content_root: PathBuf,
    pub site_url: String,
    pub conditions_cache_ttl_secs: u64,
    pub match_threshold_m: f64,
    pub cors_allowed_origins: String,
    pub trusted_proxy_hops: usize,
    pub rate_limit_per_min: u32,
    pub rate_limit_burst: u32,
    pub rate_limit_max_buckets: usize,
    pub global_rate_limit_per_min: u32,
    pub global_rate_limit_burst: u32,
    pub max_in_flight_requests: usize,
    pub request_timeout_secs: u64,
    pub upstream_failure_cooldown_secs: u64,
    pub max_daily_egress_mb: u64,
}

impl AppConfig {
    pub fn from_env() -> Self {
        Self {
            port: env_or("PORT", 8080),
            content_root: std::env::var("CONTENT_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from(".")),
            site_url: std::env::var("SITE_URL")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "https://ride.v79tx.com".to_string()),
            conditions_cache_ttl_secs: env_or("CONDITIONS_CACHE_TTL_SECS", 600),
            match_threshold_m: env_or("MATCH_THRESHOLD_M", 150.0),
            cors_allowed_origins: std::env::var("CORS_ALLOWED_ORIGINS")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_CORS_ALLOWED_ORIGINS.to_string()),
            trusted_proxy_hops: env_or("TRUSTED_PROXY_HOPS", 1),
            rate_limit_per_min: env_or("RATE_LIMIT_PER_MIN", 60),
            rate_limit_burst: env_or("RATE_LIMIT_BURST", 20),
            rate_limit_max_buckets: env_or("RATE_LIMIT_MAX_BUCKETS", 10_000),
            global_rate_limit_per_min: env_or("GLOBAL_RATE_LIMIT_PER_MIN", 300),
            global_rate_limit_burst: env_or("GLOBAL_RATE_LIMIT_BURST", 100),
            max_in_flight_requests: env_or("MAX_IN_FLIGHT_REQUESTS", 64),
            request_timeout_secs: env_or("REQUEST_TIMEOUT_SECS", 15),
            upstream_failure_cooldown_secs: env_or("UPSTREAM_FAILURE_COOLDOWN_SECS", 30),
            max_daily_egress_mb: env_or("MAX_DAILY_EGRESS_MB", 250),
        }
    }
}

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
