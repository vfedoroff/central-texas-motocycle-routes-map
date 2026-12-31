pub mod auth;
pub mod conditions;
pub mod engagement;
pub mod matcher;
pub mod reports;
pub mod routes;
pub mod security;

use std::path::PathBuf;

pub const DEFAULT_CORS_ALLOWED_ORIGINS: &str = "https://ride.v79tx.com";
pub const DEFAULT_GITHUB_REPOSITORY: &str = "vfedoroff/central-texas-motocycle-routes-map";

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
    pub firebase_project_id: Option<String>,
    pub firebase_web_api_key: Option<String>,
    pub firebase_auth_domain: Option<String>,
    pub engagement_backend: String,
    pub engagement_cache_ttl_secs: u64,
    pub max_daily_firestore_writes: u64,
    pub user_write_rate_limit_per_min: u32,
    pub user_write_rate_limit_burst: u32,
    pub github_issues_token: Option<String>,
    pub github_repository: String,
    pub max_daily_reports: u64,
    pub user_report_rate_limit_per_hour: u32,
    pub user_report_rate_limit_burst: u32,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let firebase_project_id = env_non_empty("FIREBASE_PROJECT_ID");
        let firebase_web_api_key = env_non_empty("FIREBASE_WEB_API_KEY");
        let firebase_auth_domain = env_non_empty("FIREBASE_AUTH_DOMAIN");
        let engagement_backend = env_non_empty("ENGAGEMENT_BACKEND")
            .map(|v| v.to_ascii_lowercase())
            .unwrap_or_else(|| "auto".to_string());

        Self {
            port: env_or("PORT", 8080),
            content_root: std::env::var("CONTENT_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from(".")),
            site_url: env_non_empty("SITE_URL")
                .unwrap_or_else(|| "https://ride.v79tx.com".to_string()),
            conditions_cache_ttl_secs: env_or("CONDITIONS_CACHE_TTL_SECS", 600),
            match_threshold_m: env_or("MATCH_THRESHOLD_M", 150.0),
            cors_allowed_origins: env_non_empty("CORS_ALLOWED_ORIGINS")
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
            firebase_project_id,
            firebase_web_api_key,
            firebase_auth_domain,
            engagement_backend,
            engagement_cache_ttl_secs: env_or("ENGAGEMENT_CACHE_TTL_SECS", 30),
            max_daily_firestore_writes: env_or("MAX_DAILY_FIRESTORE_WRITES", 5_000),
            user_write_rate_limit_per_min: env_or("USER_WRITE_RATE_LIMIT_PER_MIN", 30),
            user_write_rate_limit_burst: env_or("USER_WRITE_RATE_LIMIT_BURST", 10),
            github_issues_token: env_non_empty("GITHUB_ISSUES_TOKEN"),
            github_repository: env_non_empty("GITHUB_REPOSITORY")
                .unwrap_or_else(|| DEFAULT_GITHUB_REPOSITORY.to_string()),
            max_daily_reports: env_or("MAX_DAILY_REPORTS", 50),
            user_report_rate_limit_per_hour: env_or("USER_REPORT_RATE_LIMIT_PER_HOUR", 5),
            user_report_rate_limit_burst: env_or("USER_REPORT_RATE_LIMIT_BURST", 3),
        }
    }

    pub fn resolved_engagement_backend(&self) -> &str {
        match self.engagement_backend.as_str() {
            "memory" => "memory",
            "firestore" => "firestore",
            "disabled" | "none" => "disabled",
            _ => {
                if self.firebase_project_id.is_some() {
                    "firestore"
                } else {
                    "disabled"
                }
            }
        }
    }
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
