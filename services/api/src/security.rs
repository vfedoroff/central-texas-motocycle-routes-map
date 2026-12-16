use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const IDLE_BUCKET_EVICT_SECS: u64 = 120;
const EGRESS_WINDOW_SECS: u64 = 86_400;
pub const MAX_URI_LEN: usize = 512;

#[derive(Clone, Debug)]
pub struct RateLimitConfig {
    pub per_minute: u32,
    pub burst: u32,
    pub max_buckets: usize,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            per_minute: 60,
            burst: 20,
            max_buckets: 10_000,
        }
    }
}

#[derive(Clone, Debug)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
    last_seen: Instant,
}

#[derive(Debug)]
pub struct RateLimiter {
    config: RateLimitConfig,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            config,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let max_tokens = f64::from(self.config.burst.max(1));
        let rate_per_sec = f64::from(self.config.per_minute) / 60.0;
        let max_buckets = self.config.max_buckets.max(1);

        let mut buckets = self.buckets.lock().expect("rate limiter mutex");

        if !buckets.contains_key(key) && buckets.len() >= max_buckets {
            buckets
                .retain(|_, b| now.duration_since(b.last_seen).as_secs() <= IDLE_BUCKET_EVICT_SECS);
            if buckets.len() >= max_buckets
                && let Some(oldest_key) = buckets
                    .iter()
                    .min_by_key(|(_, b)| b.last_seen)
                    .map(|(k, _)| k.clone())
            {
                buckets.remove(&oldest_key);
            }
        }

        let bucket = buckets.entry(key.to_string()).or_insert_with(|| Bucket {
            tokens: max_tokens,
            last_refill: now,
            last_seen: now,
        });

        let elapsed = now.duration_since(bucket.last_refill).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * rate_per_sec).min(max_tokens);
        bucket.last_refill = now;
        bucket.last_seen = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let retry_after = if rate_per_sec > 0.0 {
                ((1.0 - bucket.tokens) / rate_per_sec).ceil().max(1.0) as u64
            } else {
                60
            };
            Err(retry_after)
        }
    }

    pub fn bucket_count(&self) -> usize {
        self.buckets.lock().expect("rate limiter mutex").len()
    }
}

#[derive(Debug)]
pub struct EgressBudgetGuard {
    max_daily_bytes: u64,
    bytes_sent: AtomicU64,
    window_started: Mutex<Instant>,
}

impl EgressBudgetGuard {
    pub fn new(max_daily_bytes: u64) -> Self {
        Self {
            max_daily_bytes,
            bytes_sent: AtomicU64::new(0),
            window_started: Mutex::new(Instant::now()),
        }
    }

    fn refresh_window_if_expired(&self) {
        let mut started = self.window_started.lock().expect("egress window mutex");
        if started.elapsed().as_secs() >= EGRESS_WINDOW_SECS {
            *started = Instant::now();
            self.bytes_sent.store(0, Ordering::Relaxed);
        }
    }

    pub fn is_exceeded(&self) -> bool {
        if self.max_daily_bytes == 0 {
            return true;
        }
        self.refresh_window_if_expired();
        self.bytes_sent.load(Ordering::Relaxed) >= self.max_daily_bytes
    }

    pub fn record_bytes(&self, bytes: u64) {
        self.refresh_window_if_expired();
        self.bytes_sent.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn bytes_used(&self) -> u64 {
        self.bytes_sent.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
pub struct AbuseGuardConfig {
    pub per_ip: RateLimitConfig,
    pub global: RateLimitConfig,
    pub health: RateLimitConfig,
    pub max_in_flight: usize,
    pub request_timeout: Duration,
    pub trusted_proxy_hops: usize,
    pub max_daily_egress_bytes: u64,
}

impl Default for AbuseGuardConfig {
    fn default() -> Self {
        Self {
            per_ip: RateLimitConfig::default(),
            global: RateLimitConfig {
                per_minute: 300,
                burst: 100,
                max_buckets: 1,
            },
            health: RateLimitConfig {
                per_minute: 120,
                burst: 30,
                max_buckets: 2048,
            },
            max_in_flight: 64,
            request_timeout: Duration::from_secs(15),
            trusted_proxy_hops: 1,
            max_daily_egress_bytes: 250 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AbuseGuard {
    pub rate_limiter: Arc<RateLimiter>,
    pub global_limiter: Arc<RateLimiter>,
    pub health_limiter: Arc<RateLimiter>,
    pub egress_budget: Arc<EgressBudgetGuard>,
    pub in_flight: Arc<Semaphore>,
    pub request_timeout: Duration,
    pub trusted_proxy_hops: usize,
}

impl AbuseGuard {
    pub fn new(config: AbuseGuardConfig) -> Self {
        Self {
            rate_limiter: Arc::new(RateLimiter::new(config.per_ip)),
            global_limiter: Arc::new(RateLimiter::new(RateLimitConfig {
                max_buckets: 1,
                ..config.global
            })),
            health_limiter: Arc::new(RateLimiter::new(config.health)),
            egress_budget: Arc::new(EgressBudgetGuard::new(config.max_daily_egress_bytes)),
            in_flight: Arc::new(Semaphore::new(config.max_in_flight.max(1))),
            request_timeout: config.request_timeout,
            trusted_proxy_hops: config.trusted_proxy_hops.max(1),
        }
    }

    pub fn record_egress_bytes(&self, bytes: u64) {
        self.egress_budget.record_bytes(bytes);
    }
}

#[derive(Serialize)]
struct SecurityErrorBody<'a> {
    error: &'a str,
    message: &'a str,
}

/// Extracts the real client IP using the right-most `trusted_proxy_hops`
/// entries of `X-Forwarded-For` so forged left-hand values cannot spoof identity.
pub fn extract_client_ip(
    headers: &HeaderMap,
    peer_ip: Option<IpAddr>,
    trusted_proxy_hops: usize,
) -> String {
    let hops = trusted_proxy_hops.max(1);
    if let Some(raw) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        let ips: Vec<IpAddr> = raw
            .split(',')
            .filter_map(|part| part.trim().parse::<IpAddr>().ok())
            .collect();
        if !ips.is_empty() {
            let idx = ips.len().saturating_sub(hops);
            return ips[idx].to_string();
        }
    }

    if let Some(ip) = peer_ip {
        return ip.to_string();
    }

    if let Some(raw) = headers.get("x-real-ip").and_then(|v| v.to_str().ok())
        && let Ok(ip) = raw.trim().parse::<IpAddr>()
    {
        return ip.to_string();
    }

    "unknown".to_string()
}

pub fn with_security_headers(mut resp: Response) -> Response {
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), payment=(), usb=()"),
    );
    resp
}

fn rate_limited_response(error: &'static str, retry_after: u64) -> Response {
    let mut resp = (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::CACHE_CONTROL, "no-store")],
        Json(SecurityErrorBody {
            error,
            message: "Too many requests. Please retry later.",
        }),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
        resp.headers_mut().insert(header::RETRY_AFTER, val);
    }
    with_security_headers(resp)
}

fn service_unavailable_response(
    error: &'static str,
    message: &'static str,
    retry_after: &'static str,
) -> Response {
    let mut resp = (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CACHE_CONTROL, "no-store")],
        Json(SecurityErrorBody { error, message }),
    )
        .into_response();
    resp.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static(retry_after));
    with_security_headers(resp)
}

pub async fn abuse_protection_middleware(
    State(guard): State<Arc<AbuseGuard>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if req.uri().to_string().len() > MAX_URI_LEN {
        return with_security_headers(
            (
                StatusCode::URI_TOO_LONG,
                [(header::CACHE_CONTROL, "no-store")],
                Json(SecurityErrorBody {
                    error: "uri_too_long",
                    message: "Request URI exceeds maximum allowed length.",
                }),
            )
                .into_response(),
        );
    }

    if !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        let mut resp = (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::CACHE_CONTROL, "no-store")],
            Json(SecurityErrorBody {
                error: "method_not_allowed",
                message: "Only GET, HEAD, and OPTIONS are supported.",
            }),
        )
            .into_response();
        resp.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static("GET, HEAD, OPTIONS"),
        );
        return with_security_headers(resp);
    }

    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let client_ip = extract_client_ip(req.headers(), peer_ip, guard.trusted_proxy_hops);

    let mut _permit = None;
    if matches!(req.uri().path(), "/api/v1/health" | "/api/v1/health/") {
        let is_gcp_probe = req
            .headers()
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ua| ua.starts_with("GoogleHC/"));
        if !is_gcp_probe && let Err(retry_after) = guard.health_limiter.check(&client_ip) {
            return rate_limited_response("rate_limited", retry_after);
        }
    } else {
        if guard.egress_budget.is_exceeded() {
            return service_unavailable_response(
                "budget_guard_active",
                "Daily API bandwidth budget reached; clients should fall back to direct sources.",
                "300",
            );
        }

        match guard.in_flight.clone().try_acquire_owned() {
            Ok(permit) => _permit = Some(permit),
            Err(_) => {
                return service_unavailable_response(
                    "server_busy",
                    "Server is busy; please retry shortly.",
                    "5",
                );
            }
        }

        if let Err(retry_after) = guard.rate_limiter.check(&client_ip) {
            return rate_limited_response("rate_limited", retry_after);
        }

        if let Err(retry_after) = guard.global_limiter.check("global") {
            return rate_limited_response("global_rate_limited", retry_after);
        }
    }

    match tokio::time::timeout(guard.request_timeout, next.run(req)).await {
        Ok(resp) => with_security_headers(resp),
        Err(_) => with_security_headers(
            (
                StatusCode::GATEWAY_TIMEOUT,
                [(header::CACHE_CONTROL, "no-store")],
                Json(SecurityErrorBody {
                    error: "request_timeout",
                    message: "Request timed out.",
                }),
            )
                .into_response(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn rate_limiter_enforces_burst_and_returns_retry_after() {
        let limiter = RateLimiter::new(RateLimitConfig {
            per_minute: 6,
            burst: 3,
            max_buckets: 100,
        });

        assert!(limiter.check("203.0.113.10").is_ok());
        assert!(limiter.check("203.0.113.10").is_ok());
        assert!(limiter.check("203.0.113.10").is_ok());
        let err = limiter
            .check("203.0.113.10")
            .expect_err("4th burst request should be limited");
        assert!(err >= 1);

        assert!(limiter.check("203.0.113.11").is_ok());
    }

    #[test]
    fn rate_limiter_evicts_oldest_when_max_buckets_reached() {
        let limiter = RateLimiter::new(RateLimitConfig {
            per_minute: 60,
            burst: 5,
            max_buckets: 3,
        });

        for i in 1..=5 {
            assert!(limiter.check(&format!("10.0.0.{i}")).is_ok());
        }
        assert_eq!(limiter.bucket_count(), 3);
    }

    #[test]
    fn extracts_right_side_proxy_ip_to_defeat_xff_spoofing() {
        let mut h1 = HeaderMap::new();
        h1.insert(
            "x-forwarded-for",
            HeaderValue::from_static("spoofed, 1.1.1.1, 198.51.100.7"),
        );
        // 1 trusted proxy hop (Cloud Run GFE) selects right-most valid IP
        assert_eq!(extract_client_ip(&h1, None, 1), "198.51.100.7");

        // 2 trusted proxy hops (Firebase Hosting + Cloud Run GFE) selects client before CDN
        let mut h2 = HeaderMap::new();
        h2.insert(
            "x-forwarded-for",
            HeaderValue::from_static("9.9.9.9, 198.51.100.7, 35.190.1.1"),
        );
        assert_eq!(extract_client_ip(&h2, None, 2), "198.51.100.7");

        // Falls back to socket peer IP when proxy headers absent
        let peer = Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 42)));
        assert_eq!(extract_client_ip(&HeaderMap::new(), peer, 1), "192.0.2.42");
    }

    #[test]
    fn egress_budget_guard_trips_at_limit() {
        let guard = EgressBudgetGuard::new(1000);
        assert!(!guard.is_exceeded());
        guard.record_bytes(600);
        assert!(!guard.is_exceeded());
        guard.record_bytes(400);
        assert!(guard.is_exceeded());
        assert_eq!(guard.bytes_used(), 1000);
    }
}
