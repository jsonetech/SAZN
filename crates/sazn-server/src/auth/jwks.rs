//! JWKS fetching and caching.
//!
//! The OIDC provider publishes its signing keys as a JSON Web Key Set. They
//! are cached for a bounded TTL so token verification stays offline between
//! refreshes; a failed refresh never serves stale keys past the TTL.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openidconnect::core::CoreJsonWebKeySet;
use tokio::sync::RwLock;
use url::Url;

use crate::auth::AuthError;

/// Monotonic millisecond clock, injectable so TTL behaviour is testable.
pub trait Clock: Send + Sync {
    /// Milliseconds since an arbitrary monotonic origin.
    fn now_millis(&self) -> u64;
}

/// Wall-clock implementation for production.
#[derive(Debug, Clone)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// Captures the current instant as the monotonic origin.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_millis(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Source of the provider's signing keys.
pub trait JwksSource: Send + Sync {
    /// Fetches the current key set.
    fn fetch(&self) -> JwksFuture<'_>;
}

/// Boxed JWKS future keeping [`JwksSource`] object-friendly.
pub type JwksFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CoreJsonWebKeySet, AuthError>> + Send + 'a>>;

/// HTTP source for a provider's `jwks_uri`.
#[derive(Debug, Clone)]
pub struct HttpJwksSource {
    client: reqwest::Client,
    url: Url,
}

impl HttpJwksSource {
    /// Builds an HTTP JWKS source.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidConfiguration`] when the HTTP client or the
    /// URL cannot be built.
    pub fn new(url: Url) -> Result<Self, AuthError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|error| AuthError::InvalidConfiguration(format!("http client: {error}")))?;
        Ok(Self { client, url })
    }
}

impl JwksSource for HttpJwksSource {
    fn fetch(&self) -> JwksFuture<'_> {
        Box::pin(async move {
            let response = self
                .client
                .get(self.url.as_str())
                .send()
                .await
                .map_err(|error| AuthError::JwksUnavailable(error.to_string()))?;
            let keys = response
                .json::<CoreJsonWebKeySet>()
                .await
                .map_err(|error| AuthError::JwksUnavailable(error.to_string()))?;
            Ok(keys)
        })
    }
}

struct CachedJwks {
    keys: Arc<CoreJsonWebKeySet>,
    fetched_at_millis: u64,
}

/// TTL cache in front of a [`JwksSource`].
pub struct JwksCache<S: JwksSource> {
    source: S,
    ttl_millis: u64,
    state: RwLock<Option<CachedJwks>>,
    clock: Arc<dyn Clock>,
}

impl<S: JwksSource> JwksCache<S> {
    /// Builds a cache with an explicit TTL and clock.
    #[must_use]
    pub fn new(source: S, ttl: Duration, clock: Arc<dyn Clock>) -> Self {
        Self {
            source,
            ttl_millis: u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX),
            state: RwLock::new(None),
            clock,
        }
    }

    /// Returns the cached key set, refreshing it when the TTL elapsed.
    ///
    /// # Errors
    ///
    /// Propagates [`AuthError::JwksUnavailable`] from the source. A failed
    /// refresh leaves the cache untouched.
    pub async fn keys(&self) -> Result<Arc<CoreJsonWebKeySet>, AuthError> {
        {
            let guard = self.state.read().await;
            if let Some(cached) = guard.as_ref() {
                if self.is_fresh(cached) {
                    return Ok(Arc::clone(&cached.keys));
                }
            }
        }
        let mut guard = self.state.write().await;
        // Another task may have refreshed while this one waited for the lock.
        if let Some(cached) = guard.as_ref() {
            if self.is_fresh(cached) {
                return Ok(Arc::clone(&cached.keys));
            }
        }
        let keys = Arc::new(self.source.fetch().await?);
        *guard = Some(CachedJwks {
            keys: Arc::clone(&keys),
            fetched_at_millis: self.clock.now_millis(),
        });
        Ok(keys)
    }

    fn is_fresh(&self, cached: &CachedJwks) -> bool {
        self.clock
            .now_millis()
            .saturating_sub(cached.fetched_at_millis)
            < self.ttl_millis
    }
}

impl<S: JwksSource> std::fmt::Debug for JwksCache<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JwksCache")
            .field("ttl_millis", &self.ttl_millis)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use openidconnect::core::CoreJsonWebKeySet;

    use super::{Clock, JwksCache, JwksFuture, JwksSource};
    use crate::auth::AuthError;

    #[derive(Default)]
    struct FakeClock {
        millis: AtomicU64,
    }

    impl FakeClock {
        fn advance(&self, millis: u64) {
            self.millis.fetch_add(millis, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now_millis(&self) -> u64 {
            self.millis.load(Ordering::SeqCst)
        }
    }

    struct FakeSource {
        calls: AtomicUsize,
        fail: bool,
    }

    impl JwksSource for FakeSource {
        fn fetch(&self) -> JwksFuture<'_> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(AuthError::JwksUnavailable("fixture failure".to_owned()));
                }
                serde_json::from_str::<CoreJsonWebKeySet>(r#"{"keys":[]}"#)
                    .map_err(|error| AuthError::JwksUnavailable(error.to_string()))
            })
        }
    }

    #[tokio::test]
    async fn caches_until_ttl_then_refreshes() -> Result<(), Box<dyn Error>> {
        let clock = Arc::new(FakeClock::default());
        let cache = JwksCache::new(
            FakeSource {
                calls: AtomicUsize::new(0),
                fail: false,
            },
            Duration::from_secs(60),
            clock.clone(),
        );
        cache.keys().await?;
        cache.keys().await?;
        assert_eq!(cache.source.calls.load(Ordering::SeqCst), 1);
        clock.advance(60_000);
        cache.keys().await?;
        assert_eq!(cache.source.calls.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[tokio::test]
    async fn failed_refresh_is_not_cached() -> Result<(), Box<dyn Error>> {
        let clock = Arc::new(FakeClock::default());
        let cache = JwksCache::new(
            FakeSource {
                calls: AtomicUsize::new(0),
                fail: true,
            },
            Duration::from_secs(60),
            clock,
        );
        assert!(cache.keys().await.is_err());
        assert!(cache.keys().await.is_err());
        assert_eq!(cache.source.calls.load(Ordering::SeqCst), 2);
        Ok(())
    }
}
