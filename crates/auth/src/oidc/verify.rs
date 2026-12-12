use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use flanforge_core::ForgejoClaims;
use jsonwebtoken::{Algorithm, Validation, decode, decode_header};
use validator::Validate;

use super::OidcVerifier;
use crate::error::{AuthError, TokenRejection};

#[async_trait]
pub trait TokenVerifier: std::fmt::Debug + Send + Sync {
    async fn verify(&self, token: &str) -> Result<ForgejoClaims, AuthError>;
}

#[async_trait]
impl TokenVerifier for OidcVerifier {
    async fn verify(&self, token: &str) -> Result<ForgejoClaims, AuthError> {
        if token.len() > 16_384 {
            return Err(AuthError::InvalidToken(TokenRejection::Oversize));
        }
        if token.bytes().any(|byte| byte.is_ascii_whitespace()) {
            return Err(AuthError::InvalidToken(TokenRejection::CompactShape));
        }
        let header =
            decode_header(token).map_err(|_| AuthError::InvalidToken(TokenRejection::Header))?;
        if header.alg != Algorithm::RS256 {
            return Err(AuthError::InvalidToken(TokenRejection::Algorithm));
        }
        let key_id = header
            .kid
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or(AuthError::InvalidToken(TokenRejection::KeyId))?;
        let key = self.decoding_key(key_id).await?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[&self.config.audience]);
        validation.set_issuer(&[self.config.issuer.as_str()]);
        validation.set_required_spec_claims(&["exp", "iat", "iss", "aud", "nbf", "sub"]);
        validation.validate_nbf = true;
        validation.leeway = self.config.clock_skew_seconds;
        // Normalisation precedes validation: a scheduled run carries a short
        // ref that `validate` would otherwise reject before policy is reached.
        let claims = decode::<ForgejoClaims>(token, &key, &validation)
            .map_err(|error| AuthError::InvalidToken(TokenRejection::from_jwt(error.kind())))?
            .claims
            .normalized();
        claims.validate().map_err(|errors| {
            let (field, code) = flanforge_core::first_field_error(&errors);
            AuthError::InvalidToken(TokenRejection::ClaimShape { field, code })
        })?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| AuthError::InvalidToken(TokenRejection::Clock))?
            .as_secs();
        let skew = self.config.clock_skew_seconds;
        if claims.iat > now.saturating_add(skew) {
            return Err(AuthError::InvalidToken(TokenRejection::IssuedInFuture));
        }
        if claims.exp <= claims.iat || claims.exp.saturating_sub(claims.iat) > 7_200 {
            return Err(AuthError::InvalidToken(TokenRejection::LifetimeCap));
        }
        tracing::debug!(
            repository = %claims.repository,
            run_id = %claims.run_id,
            run_attempt = %claims.run_attempt,
            event = %claims.event_name,
            "OIDC identity verified"
        );
        Ok(claims)
    }
}
