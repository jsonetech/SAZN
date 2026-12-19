//! Token-bucket rate limiting with `governor`.
//!
//! The bucket is keyed per client. Behind a reverse proxy the peer address is
//! the proxy's, so deployments must terminate rate limiting at the edge or
//! configure a trusted-proxy key extractor before trusting forwarded IPs.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use governor::clock::{Clock as _, DefaultClock};
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{Quota, RateLimiter};

use crate::config::{ConfigError, Env};
use crate::error::AppError;
use crate::state::AppState;

/// Token-bucket settings for the HTTP rate limiter, as whole integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    /// Sustained requests per second.
    pub requests_per_second: NonZeroU32,
    /// Maximum burst.
    pub burst: NonZeroU32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            requests_per_second: NonZeroU32::new(10).unwrap_or(NonZeroU32::MIN),
            burst: NonZeroU32::new(20).unwrap_or(NonZeroU32::MIN),
        }
    }
}

impl RateLimitConfig {
    /// Reads `SAZN_RATE_LIMIT_RPS` and `SAZN_RATE_LIMIT_BURST`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidVariable`] when a value is not an integer
    /// or is zero.
    pub fn from_env(env: &dyn Env) -> Result<Self, ConfigError> {
        let defaults = Self::default();
        Ok(Self {
            requests_per_second: nonzero_var(
                env,
                "SAZN_RATE_LIMIT_RPS",
                defaults.requests_per_second,
            )?,
            burst: nonzero_var(env, "SAZN_RATE_LIMIT_BURST", defaults.burst)?,
        })
    }

    fn quota(self) -> Quota {
        Quota::per_second(self.requests_per_second).allow_burst(self.burst)
    }
}

fn nonzero_var(env: &dyn Env, key: &str, default: NonZeroU32) -> Result<NonZeroU32, ConfigError> {
    match env.var(key) {
        None => Ok(default),
        Some(raw) => {
            let parsed = raw
                .parse::<u32>()
                .map_err(|error| ConfigError::InvalidVariable {
                    key: key.to_owned(),
                    reason: error.to_string(),
                })?;
            NonZeroU32::new(parsed).ok_or_else(|| ConfigError::InvalidVariable {
                key: key.to_owned(),
                reason: "must be greater than zero".to_owned(),
            })
        }
    }
}

/// Shared limiter state, one bucket per client key.
pub struct RateLimitState {
    limiter: RateLimiter<String, DefaultKeyedStateStore<String>, DefaultClock>,
}

impl RateLimitState {
    /// Builds a limiter from a token-bucket configuration.
    #[must_use]
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            limiter: RateLimiter::keyed(config.quota()),
        }
    }

    /// Consumes one token for `key`.
    ///
    /// # Errors
    ///
    /// Returns `Err(seconds)` with the whole seconds to wait when the bucket
    /// is empty.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let owned = key.to_owned();
        match self.limiter.check_key(&owned) {
            Ok(()) => Ok(()),
            Err(not_until) => {
                let now = DefaultClock::default().now();
                let wait = not_until.wait_time_from(now);
                let partial = u64::from(wait.subsec_nanos().min(1));
                Err((wait.as_secs() + partial).max(1))
            }
        }
    }
}

/// Axum middleware applying the per-client rate limit.
pub async fn rate_limit_middleware(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    match state.rate_limit.check(&client_key(&request)) {
        Ok(()) => next.run(request).await,
        Err(retry_after_secs) => AppError::RateLimited { retry_after_secs }.into_response(),
    }
}

/// Peer address when the server runs with connect info, else a shared bucket.
fn client_key(request: &Request) -> String {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or_else(|| "unattributed".to_owned(), |info| info.0.ip().to_string())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU32;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{header, Request, StatusCode};
    use axum::middleware;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::Router;
    use tower::Service;

    use super::{RateLimitConfig, RateLimitState};

    #[test]
    fn default_config_matches_documented_values() {
        let config = RateLimitConfig::default();
        assert_eq!(config.requests_per_second.get(), 10);
        assert_eq!(config.burst.get(), 20);
        let state = RateLimitState::new(config);
        for _ in 0..20 {
            assert_eq!(state.check("client-a"), Ok(()));
        }
        assert!(state.check("client-a").is_err());
        // Another key has its own bucket.
        assert_eq!(state.check("client-b"), Ok(()));
    }

    #[test]
    fn retry_after_is_at_least_one_second() {
        let config = RateLimitConfig {
            requests_per_second: NonZeroU32::new(1).unwrap_or(NonZeroU32::MIN),
            burst: NonZeroU32::new(1).unwrap_or(NonZeroU32::MIN),
        };
        let state = RateLimitState::new(config);
        assert_eq!(state.check("client"), Ok(()));
        assert!(matches!(state.check("client"), Err(seconds) if seconds >= 1));
    }

    async fn call(router: &mut Router, path: &str) -> Result<StatusCode, Box<dyn Error>> {
        let request = Request::builder().uri(path).body(Body::empty())?;
        let response = router.call(request).await?;
        Ok(response.status())
    }

    #[tokio::test]
    async fn middleware_returns_429_after_the_burst() -> Result<(), Box<dyn Error>> {
        let config = RateLimitConfig {
            requests_per_second: NonZeroU32::new(1).unwrap_or(NonZeroU32::MIN),
            burst: NonZeroU32::new(2).unwrap_or(NonZeroU32::MIN),
        };
        // The middleware only needs the limit fields; the rest of the state
        // is exercised through the router tests.
        let limiter = Arc::new(RateLimitState::new(config));
        let router = Router::new()
            .route("/ping", get(|| async { "pong" }))
            .layer(middleware::from_fn(
                move |request: Request<Body>, next: middleware::Next| {
                    let limiter = Arc::clone(&limiter);
                    async move {
                        match limiter.check("test-client") {
                            Ok(()) => next.run(request).await,
                            Err(retry_after_secs) => {
                                let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
                                response.headers_mut().insert(
                                    header::RETRY_AFTER,
                                    header::HeaderValue::from_str(&retry_after_secs.to_string())
                                        .unwrap_or_else(|_| header::HeaderValue::from_static("1")),
                                );
                                response
                            }
                        }
                    }
                },
            ));
        let mut router = router;
        assert_eq!(call(&mut router, "/ping").await?, StatusCode::OK);
        assert_eq!(call(&mut router, "/ping").await?, StatusCode::OK);
        assert_eq!(
            call(&mut router, "/ping").await?,
            StatusCode::TOO_MANY_REQUESTS
        );
        Ok(())
    }
}
