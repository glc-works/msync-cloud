use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
pub struct ActorIdentity {
    pub sub: String,
    pub handle: String,
}

#[derive(Debug, Clone)]
pub struct OidcConfig {
    pub jwks_url: Option<String>,
    pub issuer: Option<String>,
    pub audience: Option<String>,
    pub allow_dev_bearer: bool,
}

impl OidcConfig {
    pub fn from_env() -> Self {
        let jwks_url = std::env::var("GLC_OIDC_JWKS_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let issuer = std::env::var("GLC_OIDC_ISSUER")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let audience = std::env::var("GLC_OIDC_AUDIENCE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let allow_dev_bearer = match std::env::var("ALLOW_DEV_BEARER_AUTH") {
            Ok(v) => matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"),
            Err(_) => jwks_url.is_none(),
        };
        Self {
            jwks_url,
            issuer,
            audience,
            allow_dev_bearer,
        }
    }

    #[cfg(test)]
    pub fn dev_only() -> Self {
        Self {
            jwks_url: None,
            issuer: None,
            audience: None,
            allow_dev_bearer: true,
        }
    }
}

struct CachedJwks {
    jwks: JwkSet,
    fetched_at: Instant,
}

#[derive(Clone)]
pub struct AuthVerifier {
    config: OidcConfig,
    http: reqwest::Client,
    cache: Arc<RwLock<Option<CachedJwks>>>,
}

#[derive(Debug, Deserialize)]
struct OidcClaims {
    sub: String,
    #[serde(default)]
    preferred_username: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

impl AuthVerifier {
    pub fn new(config: OidcConfig) -> Self {
        Self {
            config,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(8))
                .build()
                .expect("reqwest client"),
            cache: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn authenticate(&self, headers: &HeaderMap) -> Option<ActorIdentity> {
        let auth = headers.get("authorization")?.to_str().ok()?;
        let token = auth.strip_prefix("Bearer ")?.trim();
        if token.len() < 8 {
            return None;
        }

        if let Some(jwks_url) = self.config.jwks_url.as_deref() {
            return self.verify_oidc_jwt(token, jwks_url).await;
        }

        if self.config.allow_dev_bearer {
            return Some(dev_actor_from_token(token));
        }

        None
    }

    async fn verify_oidc_jwt(&self, token: &str, jwks_url: &str) -> Option<ActorIdentity> {
        let header = decode_header(token).ok()?;
        let kid = header.kid.as_deref();
        let jwk = self.find_jwk(jwks_url, kid).await?;
        let decoding_key = DecodingKey::from_jwk(&jwk).ok()?;

        let alg = match header.alg {
            Algorithm::RS256
            | Algorithm::RS384
            | Algorithm::RS512
            | Algorithm::ES256
            | Algorithm::ES384
            | Algorithm::EdDSA => header.alg,
            _ => return None,
        };

        let mut validation = Validation::new(alg);
        if let Some(iss) = self.config.issuer.as_deref() {
            validation.set_issuer(&[iss]);
        }
        if let Some(aud) = self.config.audience.as_deref() {
            validation.set_audience(&[aud]);
        } else {
            validation.validate_aud = false;
        }

        let data = decode::<OidcClaims>(token, &decoding_key, &validation).ok()?;
        let sub = data.claims.sub.trim().to_string();
        if sub.is_empty() {
            return None;
        }
        let raw_handle = data
            .claims
            .preferred_username
            .or(data.claims.name)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("reader_{}", &sub[..sub.len().min(8)]));
        let safe_handle: String = raw_handle
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .take(32)
            .collect();
        let handle = if safe_handle.is_empty() {
            format!("reader_{}", &sub[..sub.len().min(8)])
        } else {
            safe_handle
        };
        Some(ActorIdentity { sub, handle })
    }

    async fn find_jwk(&self, jwks_url: &str, kid: Option<&str>) -> Option<jsonwebtoken::jwk::Jwk> {
        const TTL: Duration = Duration::from_secs(900);
        {
            let guard = self.cache.read().await;
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < TTL {
                    if let Some(found) = select_jwk(&cached.jwks, kid) {
                        return Some(found);
                    }
                }
            }
        }

        let resp = self.http.get(jwks_url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let jwks: JwkSet = resp.json().await.ok()?;
        let found = select_jwk(&jwks, kid);
        let mut guard = self.cache.write().await;
        *guard = Some(CachedJwks {
            jwks,
            fetched_at: Instant::now(),
        });
        found
    }
}

fn select_jwk(set: &JwkSet, kid: Option<&str>) -> Option<jsonwebtoken::jwk::Jwk> {
    if let Some(k) = kid {
        set.find(k).cloned()
    } else {
        set.keys.first().cloned()
    }
}

fn dev_actor_from_token(token: &str) -> ActorIdentity {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in token.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let sub = format!("{hash:016x}");
    let handle = format!("reader_{}", &sub[..8]);
    ActorIdentity { sub, handle }
}
