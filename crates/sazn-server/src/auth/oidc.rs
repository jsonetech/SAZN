//! OIDC token verification built on `openidconnect` core types.
//!
//! Verification is fully offline once the provider's JWKS is cached: the
//! token's signature, issuer, audience and expiry are all checked locally.

use std::str::FromStr;

use openidconnect::core::{CoreIdToken, CoreIdTokenClaims, CoreIdTokenVerifier};
use openidconnect::{ClientId, IssuerUrl, Nonce};

use crate::auth::jwks::{JwksCache, JwksSource};
use crate::auth::{AuthError, TokenVerifier, VerifiedClaims, VerifyFuture};

/// Verifies bearer JWTs against a configured issuer, audience and JWKS cache.
pub struct OidcVerifier<S: JwksSource> {
    issuer: IssuerUrl,
    audience: ClientId,
    jwks: JwksCache<S>,
}

impl<S: JwksSource> OidcVerifier<S> {
    /// Builds a verifier.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidConfiguration`] when `issuer` is not a
    /// valid issuer URL.
    pub fn new(issuer: &str, audience: &str, jwks: JwksCache<S>) -> Result<Self, AuthError> {
        let issuer = IssuerUrl::new(issuer.to_owned())
            .map_err(|error| AuthError::InvalidConfiguration(format!("issuer: {error}")))?;
        Ok(Self {
            issuer,
            audience: ClientId::new(audience.to_owned()),
            jwks,
        })
    }
}

impl<S: JwksSource> TokenVerifier for OidcVerifier<S> {
    fn verify<'a>(&'a self, token: &'a str) -> VerifyFuture<'a> {
        Box::pin(async move {
            let keys = self.jwks.keys().await?;
            let id_token = CoreIdToken::from_str(token)
                .map_err(|error| AuthError::InvalidToken(error.to_string()))?;
            let verifier = CoreIdTokenVerifier::new_public_client(
                self.audience.clone(),
                self.issuer.clone(),
                (*keys).clone(),
            );
            // The nonce belongs to the authorization-code flow; API bearer
            // tokens have no session nonce to compare against. Replay is
            // bounded by short expiry plus TLS, checked below by the verifier.
            let claims: &CoreIdTokenClaims = id_token
                .claims(&verifier, |_: Option<&Nonce>| Ok(()))
                .map_err(|error| AuthError::InvalidToken(error.to_string()))?;
            let subject = claims.subject().to_string();
            Ok(VerifiedClaims { subject })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;
    use std::time::Duration;

    use openidconnect::core::CoreJsonWebKeySet;

    use super::OidcVerifier;
    use crate::auth::jwks::{Clock, JwksCache, JwksFuture, JwksSource};
    use crate::auth::{AuthError, TokenVerifier};

    struct EmptyJwks;

    impl JwksSource for EmptyJwks {
        fn fetch(&self) -> JwksFuture<'_> {
            Box::pin(async move {
                serde_json::from_str::<CoreJsonWebKeySet>(r#"{"keys":[]}"#)
                    .map_err(|error| AuthError::JwksUnavailable(error.to_string()))
            })
        }
    }

    struct FixedClock;

    impl Clock for FixedClock {
        fn now_millis(&self) -> u64 {
            0
        }
    }

    fn cache() -> JwksCache<EmptyJwks> {
        JwksCache::new(EmptyJwks, Duration::from_secs(60), Arc::new(FixedClock))
    }

    #[test]
    fn rejects_invalid_issuer() {
        let result = OidcVerifier::new("not a url", "sazn-api", cache());
        assert!(matches!(result, Err(AuthError::InvalidConfiguration(_))));
    }

    #[tokio::test]
    async fn rejects_malformed_token_offline() -> Result<(), Box<dyn Error>> {
        let verifier = OidcVerifier::new("https://issuer.example", "sazn-api", cache())?;
        let result = verifier.verify("not-a-jwt").await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }

    // A valid-signature test is pending: it needs a golden token signed by a
    // test key pair. The JWKS cache and the rejection paths are covered here
    // and in `auth::jwks`.
}
