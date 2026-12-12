use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use flanforge_config_model::OidcConfig;
use jsonwebtoken::{
    DecodingKey,
    jwk::{AlgorithmParameters, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse},
};
use tokio::sync::Mutex;

use crate::error::{AuthError, ProviderFailure, TokenRejection};

const MINIMUM_REFRESH_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct OidcVerifier {
    pub(super) config: Arc<OidcConfig>,
    client: reqwest::Client,
    cache: Arc<Mutex<Option<CachedKeys>>>,
    refresh: Arc<Mutex<()>>,
    last_refresh_attempt: Arc<Mutex<Option<Instant>>>,
}

#[derive(Debug)]
struct CachedKeys {
    keys: JwkSet,
    fetched_at: Instant,
}

impl CachedKeys {
    fn is_fresh(&self, lifetime: Duration) -> bool {
        self.fetched_at.elapsed() < lifetime
    }
}

impl std::fmt::Debug for OidcVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OidcVerifier")
            .field("issuer", &self.config.issuer)
            .finish_non_exhaustive()
    }
}

impl OidcVerifier {
    /// Builds a verifier with bounded network requests.
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP client cannot be configured.
    pub fn new(config: Arc<OidcConfig>) -> Result<Self, AuthError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| AuthError::Unavailable(ProviderFailure::Client))?;
        Ok(Self {
            config,
            client,
            cache: Arc::new(Mutex::new(None)),
            refresh: Arc::new(Mutex::new(())),
            last_refresh_attempt: Arc::new(Mutex::new(None)),
        })
    }

    async fn keys(&self, force_refresh: bool) -> Result<JwkSet, AuthError> {
        if let Some(keys) = self.cached_keys(force_refresh).await {
            return Ok(keys);
        }
        let _refresh = self.refresh.lock().await;
        if let Some(keys) = self.cached_keys(force_refresh).await {
            return Ok(keys);
        }
        let mut last_attempt = self.last_refresh_attempt.lock().await;
        if last_attempt.is_some_and(|attempt| attempt.elapsed() < MINIMUM_REFRESH_INTERVAL) {
            // The cooldown bounds the fetch rate; it never extends a key set
            // beyond its configured lifetime. A refusal here reaches an
            // operator as `reason="cooldown"` at the rejection log site.
            return self
                .cache
                .lock()
                .await
                .as_ref()
                .filter(|cached| cached.is_fresh(self.key_lifetime()))
                .map(|cached| cached.keys.clone())
                .ok_or(AuthError::Unavailable(ProviderFailure::Cooldown));
        }
        *last_attempt = Some(Instant::now());
        drop(last_attempt);
        tracing::debug!(forced = force_refresh, "refreshing OIDC verification keys");
        let keys = self.fetch_keys().await?;
        tracing::info!(keys = keys.keys.len(), "OIDC verification keys refreshed");
        *self.cache.lock().await = Some(CachedKeys {
            keys: keys.clone(),
            fetched_at: Instant::now(),
        });
        Ok(keys)
    }

    async fn cached_keys(&self, force_refresh: bool) -> Option<JwkSet> {
        let cache = self.cache.lock().await;
        let cached = cache.as_ref()?;
        if cached.is_fresh(self.key_lifetime())
            && (!force_refresh || cached.is_fresh(MINIMUM_REFRESH_INTERVAL))
        {
            return Some(cached.keys.clone());
        }
        None
    }

    fn key_lifetime(&self) -> Duration {
        Duration::from_secs(self.config.jwks_cache_seconds)
    }

    /// Ages the cached key set and the last refresh attempt so tests can reach
    /// lifetime and cooldown boundaries without waiting.
    #[cfg(test)]
    pub(crate) async fn age_cache_for_tests(&self, cache_age: Duration, attempt_age: Duration) {
        let now = Instant::now();
        if let Some(cached) = self.cache.lock().await.as_mut() {
            cached.fetched_at = now.checked_sub(cache_age).unwrap_or(now);
        }
        *self.last_refresh_attempt.lock().await = Some(now.checked_sub(attempt_age).unwrap_or(now));
    }

    /// One key-set download from the provider, as a client span.
    async fn fetch_keys(&self) -> Result<JwkSet, AuthError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::OidcJwks,
            self.download_keys(),
        )
        .await
    }

    async fn download_keys(&self) -> Result<JwkSet, AuthError> {
        if let Some(host) = self.config.jwks_url.host_str() {
            flanforge_trace_context::note_peer(host, Some(self.config.jwks_url.path()));
        }
        let response = self
            .client
            .get(self.config.jwks_url.clone())
            .send()
            .await
            .map_err(|_| AuthError::Unavailable(ProviderFailure::Connect))?;
        flanforge_trace_context::note_status(response.status().as_u16());
        let mut response = response
            .error_for_status()
            .map_err(|_| AuthError::Unavailable(ProviderFailure::Status))?;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| AuthError::Unavailable(ProviderFailure::Connect))?
        {
            if body.len().saturating_add(chunk.len()) > 262_144 {
                return Err(AuthError::Unavailable(ProviderFailure::Oversize));
            }
            body.extend_from_slice(&chunk);
        }
        let keys = serde_json::from_slice::<JwkSet>(&body)
            .map_err(|_| AuthError::Unavailable(ProviderFailure::Malformed))?;
        if keys.keys.is_empty() {
            return Err(AuthError::Unavailable(ProviderFailure::EmptyKeySet));
        }
        Ok(keys)
    }

    pub(super) async fn decoding_key(&self, key_id: &str) -> Result<DecodingKey, AuthError> {
        for force_refresh in [false, true] {
            let keys = self.keys(force_refresh).await?;
            let mut matching = keys
                .keys
                .iter()
                .filter(|jwk| jwk.common.key_id.as_deref() == Some(key_id));
            if let Some(jwk) = matching.next() {
                if matching.next().is_some() {
                    return Err(AuthError::InvalidToken(TokenRejection::AmbiguousKey));
                }
                let is_rsa = matches!(jwk.algorithm, AlgorithmParameters::RSA(_));
                let is_rs256 = jwk.common.key_algorithm == Some(KeyAlgorithm::RS256);
                let is_signature = jwk
                    .common
                    .public_key_use
                    .as_ref()
                    .is_none_or(|usage| *usage == PublicKeyUse::Signature);
                let can_verify = jwk
                    .common
                    .key_operations
                    .as_ref()
                    .is_none_or(|operations| operations.contains(&KeyOperations::Verify));
                if !is_rsa || !is_rs256 || !is_signature || !can_verify {
                    return Err(AuthError::InvalidToken(TokenRejection::KeyUnusable));
                }
                return DecodingKey::from_jwk(jwk)
                    .map_err(|_| AuthError::InvalidToken(TokenRejection::KeyUnusable));
            }
        }
        Err(AuthError::InvalidToken(TokenRejection::UnknownKey))
    }
}
