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

    use chrono::{DateTime, Duration as ChronoDuration, Utc};
    use openidconnect::core::{
        CoreIdToken, CoreIdTokenClaims, CoreJsonWebKeySet, CoreJwsSigningAlgorithm,
        CoreRsaPrivateSigningKey,
    };
    use openidconnect::{
        Audience, EmptyAdditionalClaims, IssuerUrl, JsonWebKeyId, PrivateSigningKey,
        StandardClaims, SubjectIdentifier,
    };

    use super::OidcVerifier;
    use crate::auth::jwks::{Clock, JwksCache, JwksFuture, JwksSource};
    use crate::auth::{AuthError, TokenVerifier};

    const ISSUER: &str = "https://issuer.example";
    const AUDIENCE: &str = "sazn-api";
    const KEY_ID: &str = "test-key";
    const SUBJECT: &str = "user-123";

    /// Throwaway RSA key used only by these tests to sign golden tokens.
    ///
    /// It guards nothing and must never be reused outside this module.
    const RSA_PRIVATE_KEY_PEM: &str = r"-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEA6uWvpCWzQTzmWy1F4/SAvMId8KefbyYWbWenbjI1yxJGwQ6F
ZbrVOHaYBfii9qNPodH/cDb+cNax4VAGnMv7tQkL6ElUFFhI4fgaFteZ3pPR0Gx4
C2XfjEE9Tcvoh11D6N+TvwP1VOLgqzQe4cPDVy4YXBYSDY2DPpF/SgCk7z0vlUoB
sWmb/sqUIgddwRLLLh3wSvcaoFWIxDr4pXra4xaM5+wbYfpA9L43mD16u097NVFm
egXu8x9pGnOVgjeHIhBsabfUVC+bSGLKHZtTUg06AF/WhiePDbVBlogVubbCP4T4
/bod2IvlSWiguHx+fVfGtiPwLIeGU4SN2sYxgwIDAQABAoIBAFOZeGfuxPvgbUmg
9MFbCSBk49v9BFi+EPhSDjxBYXTLJeRawy5ADtfAGX3yjilCWTqJ7yPkZq0JNBiw
7xGJ5aT6OcMrqeFtxE6sCrj7dbdKG7/Wgujnkmar52ITQsg+cMdmHwK6KWvTLUux
SpZmIlUaQjAv6K/rH/06MjfHv+umx+5dLDTLp05KssU/6TsLQQnv7QyJL1T+T/U0
ovdfvxXY9CISaSvoyYMcDtPnM8PAS/bwwdgl0Liv3ZvcFxNdLxxIGqVKzVEw5/QV
U2gSm9/40QPTYZaqU8is9sTJum3/Eoy5ZtGAAaLJoC9Qcfl/Yus82FREwMW+Dq1p
USkOB6UCgYEA/Vn95FYZtaYUdowrjOdfGfUw3ACr5vYTwJLK2EIuKymd3OQKI2NS
DmIsB6yvkM+aWrlMfKT1V++bsMoVEkBanYlshObTswhi+dZm6nyl9xCGJ6wV7nX3
QOQQXCha8Lw8Iah9Qn+FntJxm3ru4sAwQrX5W1F8pjYvOGJyyIFPvL0CgYEA7VpO
xR5rzdmBG7nAl1KG3JF+c3W88BCCaCJ19UliRTX+lwMzpA+akRWc/kthwGwtEjl8
/oAXD7qJc5OuJZNgMRSicgTQr4SNN7ZK+B3LaCLasHEjn+X0oEr9n5nXvbfqbfkJ
gcRx+tut3y3txGyXUun40VroACEsbMn1PpvvKz8CgYEA10/w32pxJRiFUY6kwHYu
M7BWmtKTRZEijknyzEHKXPJccEr5dsPFC+ZRByCygH5+7tWF9HR48gf3qBLGP6Gj
oTkWmghWKFRbUXruMiBHKCbJ7NNqPCPTQznP0ZKWXvuKmwxHkAkydRziYkHi3aB6
I2fmCL7DEbsA/IlmhZKoQn0CgYBxLFtc0DmVCL3wC20Sek5Fw7YotZ4mVajooG3g
TGJoH+vJ88Pe2XXY8hZOhoEQsEP5aaH48/iLDmXVzzf9QL1gCbe/aB5dYnW3d9td
XU+M0vm1oezbpFk1SSyPulpNYvGMCHAJCTNT6wWH4i16OFEbPubeZFs1HJxDLzUZ
6l5rHwKBgHW/fJI/VAyXWvlhR7n01+Cu+0c/oggdsZXzGa3bEKJboEWu+Qq+Z080
QxabpZtS33MSINd6Sbccy5V1EuEfv6PyuihoOPLdqOkYXULkCByiXwvO2EVM6tyA
ISNmaqKNZLrsxs5coeekzUi4fy876N9uMY4rk7A8jxrrtML5kYyR
-----END RSA PRIVATE KEY-----";

    /// Second throwaway RSA key: signs tokens the first key's JWKS must reject.
    const OTHER_RSA_PRIVATE_KEY_PEM: &str = r"-----BEGIN RSA PRIVATE KEY-----
MIIEogIBAAKCAQEAxEZN2ZoB1u6PIXe3HF1abMbNQfz1rfSWUkryMz0N/cEhsib7
6OmWS7wmotN8iEspeTIESGxfnXUdSEx5u6+OJB6buXKc/Ov6LORW8LA8Tz1FI1Px
yA5iW3IeSYQ+5PdybuccufVwK4A7GWgcSTeIYshN7KtoeAp8pO6QAKCR1iwIaAqq
ZVSWZLRpg1QzhpeeQornAf6478xgC1rW/uFsxztp3AxiSX0b5nrY7055njDfuwim
GiKC5ojinh9NfrwcP3aE/pOQlbDAV2f4QM4FNJEwZGbZf31Ax3fZFwqWO+Tkt7/b
6b6ZKrje9KNDMG152gzKadqG45ErWMF036ClYwIDAQABAoIBACuWWU+LrgDnNY3/
IgEAkkY51/dhj8Wz3XYlAqhyVJsXur3vfl35EdF71TCvuqYh2vH5M45J0uoKyhf2
M8qEcBKBYZ/LXiWk2ggCJXSKDrqiJqpzx+vfleQs8aDt53G9qgIK/Qwm/2QJtBYu
UqnH1Vfql7OJVUfjPE78U6pv/jMLbH1SXNH5MKF6HRzKITu3sAvt0ZdwGv8+WfWT
aEDxyN9Q7Fo0MMQWwBtwqnX+qbQO6PWxWu+kvLa3ZiR1uocUWgbimMZXu3GKU3cD
MwvtbPlqCqNY4YAQlJbY/YUNnRbaIjBTp6AyEtNcNiL89BAC41DxXo9QOp2h7RIq
o5zuK9ECgYEA8FMQdX8Pb36X0AuKN4NJ/uyjuZdte++ex8+1xq9lRRkoKWAxfkwi
892r46nJn47+YfjKS6f31ArTaEiVeTtTLq2y8eZSx/m2Sozuu5Y6mfcSE5hTL0vL
TmP6IDkIeu76HgBZNN9O+15TCtePDcYYPcbvu+OzAlzXTVb0jy1TUN8CgYEA0ROy
KCieQCVZ3xtr4Rp4XpPALAWtp9EMnEem7mQ0dnZaz/7jdRB2iuuPkRG3F9tVBPo+
V50yYYsuccm87Wb+8soTOgEPm0+krNuzJCBiFOU2tmagyhfL5c3zfv8XkEN3r7N2
sfLxBfBwNx9Pra0xMAvawJ//TxdfubNJA4lAZ/0CgYBZx343lr8KdO178EOzV122
WWsUs0hYa30SwjrzPaUEelBxnJkAyKqqFd7YDx7ed8n6ibnxJ4/C7ERsCemlP49k
uclG6zdzs4rxMNMiyw2bZRygq2AwJA2QfHL9xLCxVEOmH5Uz1lSoPWWigELV73Iw
6fe3ZmoCcPKR1vFH57PfWwKBgEa/1Hy0agCo4wWVgOb2jx7p/pCnB0GPgyXrNTjc
XchseoSB6zR08rhFyBo+FWgUR2vcxnXdcuwBLiFBNBZd0Q4VhXYOX9qdk8sOuUsT
Tj1l5yLIDcb1UIEeNTSXW8Dso7aoExVacWciGsb8aHkL72YjzM18FugLr8/mNGHm
8w19AoGAVTh+W0Q83MP2SbAomBOq+g+D82DphDEHBDBa5M720dAjG7uc/xwfl34G
NDCZ+g2+bEzp2Kz5oTPyNzZB0zXmVrBM2sH3keHHpF1PYKFuhdWhe7vbHPNJ/1t0
AydXfKh0f/TE1oNzpZqY7ncApjdXeOidaIQqG06aOUG+hB3JSYQ=
-----END RSA PRIVATE KEY-----";

    struct StaticJwks(CoreJsonWebKeySet);

    impl JwksSource for StaticJwks {
        fn fetch(&self) -> JwksFuture<'_> {
            let keys = self.0.clone();
            Box::pin(async move { Ok(keys) })
        }
    }

    struct FixedClock;

    impl Clock for FixedClock {
        fn now_millis(&self) -> u64 {
            0
        }
    }

    fn signing_key(pem: &str) -> Result<CoreRsaPrivateSigningKey, Box<dyn Error>> {
        Ok(CoreRsaPrivateSigningKey::from_pem(
            pem,
            Some(JsonWebKeyId::new(KEY_ID.to_owned())),
        )?)
    }

    fn jwks(key: &CoreRsaPrivateSigningKey) -> CoreJsonWebKeySet {
        CoreJsonWebKeySet::new(vec![key.as_verification_key()])
    }

    fn verifier(keys: CoreJsonWebKeySet) -> Result<OidcVerifier<StaticJwks>, AuthError> {
        OidcVerifier::new(
            ISSUER,
            AUDIENCE,
            JwksCache::new(
                StaticJwks(keys),
                Duration::from_secs(60),
                Arc::new(FixedClock),
            ),
        )
    }

    fn signed_token(
        key: &CoreRsaPrivateSigningKey,
        issuer: &str,
        audience: &str,
        expiry: DateTime<Utc>,
    ) -> Result<String, Box<dyn Error>> {
        let claims = CoreIdTokenClaims::new(
            IssuerUrl::new(issuer.to_owned())?,
            vec![Audience::new(audience.to_owned())],
            expiry,
            Utc::now(),
            StandardClaims::new(SubjectIdentifier::new(SUBJECT.to_owned())),
            EmptyAdditionalClaims {},
        );
        let token = CoreIdToken::new(
            claims,
            key,
            CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
            None,
            None,
        )?;
        serde_json::to_value(&token)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "serialized ID token is not a string".into())
    }

    #[test]
    fn rejects_invalid_issuer() {
        let result = OidcVerifier::new(
            "not a url",
            AUDIENCE,
            JwksCache::new(
                StaticJwks(CoreJsonWebKeySet::new(Vec::new())),
                Duration::from_secs(60),
                Arc::new(FixedClock),
            ),
        );
        assert!(matches!(result, Err(AuthError::InvalidConfiguration(_))));
    }

    #[tokio::test]
    async fn rejects_malformed_token_offline() -> Result<(), Box<dyn Error>> {
        let verifier = verifier(CoreJsonWebKeySet::new(Vec::new()))?;
        let result = verifier.verify("not-a-jwt").await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }

    #[tokio::test]
    async fn accepts_valid_signed_token() -> Result<(), Box<dyn Error>> {
        let key = signing_key(RSA_PRIVATE_KEY_PEM)?;
        let verifier = verifier(jwks(&key))?;
        let token = signed_token(
            &key,
            ISSUER,
            AUDIENCE,
            Utc::now() + ChronoDuration::hours(1),
        )?;
        let claims = verifier.verify(&token).await?;
        assert_eq!(claims.subject, SUBJECT);
        Ok(())
    }

    #[tokio::test]
    async fn rejects_token_from_another_signing_key() -> Result<(), Box<dyn Error>> {
        let trusted = signing_key(RSA_PRIVATE_KEY_PEM)?;
        let attacker = signing_key(OTHER_RSA_PRIVATE_KEY_PEM)?;
        let verifier = verifier(jwks(&trusted))?;
        let token = signed_token(
            &attacker,
            ISSUER,
            AUDIENCE,
            Utc::now() + ChronoDuration::hours(1),
        )?;
        let result = verifier.verify(&token).await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }

    #[tokio::test]
    async fn rejects_expired_token() -> Result<(), Box<dyn Error>> {
        let key = signing_key(RSA_PRIVATE_KEY_PEM)?;
        let verifier = verifier(jwks(&key))?;
        let token = signed_token(
            &key,
            ISSUER,
            AUDIENCE,
            Utc::now() - ChronoDuration::hours(1),
        )?;
        let result = verifier.verify(&token).await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }

    #[tokio::test]
    async fn rejects_token_with_wrong_issuer() -> Result<(), Box<dyn Error>> {
        let key = signing_key(RSA_PRIVATE_KEY_PEM)?;
        let verifier = verifier(jwks(&key))?;
        let token = signed_token(
            &key,
            "https://evil.example",
            AUDIENCE,
            Utc::now() + ChronoDuration::hours(1),
        )?;
        let result = verifier.verify(&token).await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }

    #[tokio::test]
    async fn rejects_token_with_wrong_audience() -> Result<(), Box<dyn Error>> {
        let key = signing_key(RSA_PRIVATE_KEY_PEM)?;
        let verifier = verifier(jwks(&key))?;
        let token = signed_token(
            &key,
            ISSUER,
            "another-api",
            Utc::now() + ChronoDuration::hours(1),
        )?;
        let result = verifier.verify(&token).await;
        assert!(matches!(result, Err(AuthError::InvalidToken(_))));
        Ok(())
    }
}
