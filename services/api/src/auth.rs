use crate::conditions::BoxFuture;
use axum::http::{HeaderMap, header};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

pub const FIREBASE_JWKS_URL: &str =
    "https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount.com";

const DEFAULT_JWKS_TTL_SECS: u64 = 3600;
const MIN_JWKS_TTL_SECS: u64 = 60;
const MAX_JWKS_TTL_SECS: u64 = 21_600;
const JWKS_REFRESH_COOLDOWN_SECS: u64 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticatedUser {
    pub uid: String,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    MissingToken,
    InvalidToken(String),
    VerifierUnavailable(String),
}

pub trait TokenVerifier: Send + Sync {
    fn verify_id_token<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, Result<AuthenticatedUser, AuthError>>;
}

pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() || token.len() > 8192 {
        return None;
    }
    Some(token)
}

pub fn is_safe_uid(uid: &str) -> bool {
    !uid.is_empty()
        && uid.len() <= 128
        && uid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

#[derive(Debug, Deserialize)]
struct FirebaseClaims {
    sub: String,
    #[serde(default)]
    name: Option<String>,
}

struct CachedJwks {
    jwks: JwkSet,
    expires_at: Instant,
    fetched_at: Instant,
}

pub struct FirebaseJwtVerifier {
    project_id: String,
    issuer: String,
    jwks_url: String,
    client: reqwest::Client,
    cache: RwLock<Option<CachedJwks>>,
}

impl FirebaseJwtVerifier {
    pub fn new(project_id: String) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self::with_client_and_url(
            project_id,
            client,
            FIREBASE_JWKS_URL.to_string(),
        ))
    }

    pub fn with_client_and_url(
        project_id: String,
        client: reqwest::Client,
        jwks_url: String,
    ) -> Self {
        let issuer = format!("https://securetoken.google.com/{project_id}");
        Self {
            project_id,
            issuer,
            jwks_url,
            client,
            cache: RwLock::new(None),
        }
    }

    async fn fetch_jwks(&self) -> Result<CachedJwks, AuthError> {
        let resp = self
            .client
            .get(&self.jwks_url)
            .send()
            .await
            .map_err(|e| AuthError::VerifierUnavailable(format!("JWKS fetch failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(AuthError::VerifierUnavailable(format!(
                "JWKS endpoint returned HTTP {}",
                resp.status()
            )));
        }

        let ttl_secs = parse_max_age_secs(resp.headers())
            .unwrap_or(DEFAULT_JWKS_TTL_SECS)
            .clamp(MIN_JWKS_TTL_SECS, MAX_JWKS_TTL_SECS);

        let jwks: JwkSet = resp
            .json()
            .await
            .map_err(|e| AuthError::VerifierUnavailable(format!("invalid JWKS JSON: {e}")))?;

        let now = Instant::now();
        Ok(CachedJwks {
            jwks,
            expires_at: now + Duration::from_secs(ttl_secs),
            fetched_at: now,
        })
    }

    async fn get_decoding_key(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        let now = Instant::now();
        let needs_refresh = {
            let guard = self.cache.read().await;
            match guard.as_ref() {
                None => true,
                Some(cached) => {
                    if let Some(jwk) = cached.jwks.find(kid) {
                        if cached.expires_at > now {
                            return DecodingKey::from_jwk(jwk).map_err(|e| {
                                AuthError::InvalidToken(format!("unsupported signing key: {e}"))
                            });
                        }
                        true
                    } else {
                        cached.fetched_at.elapsed().as_secs() >= JWKS_REFRESH_COOLDOWN_SECS
                    }
                }
            }
        };

        if needs_refresh {
            match self.fetch_jwks().await {
                Ok(fresh) => {
                    let mut guard = self.cache.write().await;
                    *guard = Some(fresh);
                }
                Err(err) => {
                    // If we still have a cached key matching `kid`, fall back briefly.
                    let guard = self.cache.read().await;
                    if let Some(cached) = guard.as_ref()
                        && let Some(jwk) = cached.jwks.find(kid)
                    {
                        return DecodingKey::from_jwk(jwk).map_err(|e| {
                            AuthError::InvalidToken(format!("unsupported signing key: {e}"))
                        });
                    }
                    return Err(err);
                }
            }
        }

        let guard = self.cache.read().await;
        let Some(cached) = guard.as_ref() else {
            return Err(AuthError::VerifierUnavailable("JWKS cache empty".into()));
        };
        let Some(jwk) = cached.jwks.find(kid) else {
            return Err(AuthError::InvalidToken("unknown token key id".into()));
        };
        DecodingKey::from_jwk(jwk)
            .map_err(|e| AuthError::InvalidToken(format!("unsupported signing key: {e}")))
    }
}

impl TokenVerifier for FirebaseJwtVerifier {
    fn verify_id_token<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, Result<AuthenticatedUser, AuthError>> {
        Box::pin(async move {
            let header = decode_header(token)
                .map_err(|e| AuthError::InvalidToken(format!("invalid JWT header: {e}")))?;
            if header.alg != Algorithm::RS256 {
                return Err(AuthError::InvalidToken(
                    "unsupported JWT signing algorithm".into(),
                ));
            }
            let kid = header
                .kid
                .as_deref()
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| AuthError::InvalidToken("missing JWT kid header".into()))?;

            let decoding_key = self.get_decoding_key(kid).await?;

            let mut validation = Validation::new(Algorithm::RS256);
            validation.set_audience(&[self.project_id.as_str()]);
            validation.set_issuer(&[self.issuer.as_str()]);
            validation.validate_exp = true;
            validation.leeway = 30;

            let data = decode::<FirebaseClaims>(token, &decoding_key, &validation)
                .map_err(|e| AuthError::InvalidToken(format!("JWT verification failed: {e}")))?;

            let uid = data.claims.sub.trim().to_string();
            if !is_safe_uid(&uid) {
                return Err(AuthError::InvalidToken("invalid subject claim".into()));
            }

            let display_name = data
                .claims
                .name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            Ok(AuthenticatedUser { uid, display_name })
        })
    }
}

/// Development-only token verifier for `ENGAGEMENT_BACKEND=memory` when Firebase is not configured.
/// Accepts tokens formatted as `dev:<uid>` or `dev:<uid>:<display_name>`.
pub struct DevMemoryTokenVerifier;

impl TokenVerifier for DevMemoryTokenVerifier {
    fn verify_id_token<'a>(
        &'a self,
        token: &'a str,
    ) -> BoxFuture<'a, Result<AuthenticatedUser, AuthError>> {
        Box::pin(async move {
            let rest = token
                .strip_prefix("dev:")
                .ok_or_else(|| AuthError::InvalidToken("invalid dev token".into()))?;
            let (uid, name) = match rest.split_once(':') {
                Some((u, n)) => (
                    u.trim(),
                    Some(n.trim().to_string()).filter(|s| !s.is_empty()),
                ),
                None => (rest.trim(), None),
            };
            if !is_safe_uid(uid) {
                return Err(AuthError::InvalidToken("invalid dev uid".into()));
            }
            Ok(AuthenticatedUser {
                uid: uid.to_string(),
                display_name: name,
            })
        })
    }
}

fn parse_max_age_secs(headers: &HeaderMap) -> Option<u64> {
    let raw = headers.get(header::CACHE_CONTROL)?.to_str().ok()?;
    for part in raw.split(',') {
        let part = part.trim();
        if let Some(val) = part
            .strip_prefix("max-age=")
            .or_else(|| part.strip_prefix("MAX-AGE="))
            && let Ok(secs) = val.trim().parse::<u64>()
        {
            return Some(secs);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn extracts_bearer_token_strictly() {
        let mut headers = HeaderMap::new();
        assert_eq!(extract_bearer_token(&headers), None);

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Basic dXNlcjpwYXNz"),
        );
        assert_eq!(extract_bearer_token(&headers), None);

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc.def.ghi"),
        );
        assert_eq!(extract_bearer_token(&headers), Some("abc.def.ghi"));
    }

    #[test]
    fn validates_safe_uids() {
        assert!(is_safe_uid("user_123-abc"));
        assert!(!is_safe_uid(""));
        assert!(!is_safe_uid("../admin"));
        assert!(!is_safe_uid("a/b"));
        assert!(!is_safe_uid("user with space"));
    }
}
