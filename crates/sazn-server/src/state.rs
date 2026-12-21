//! Shared application state handed to every handler.

use std::sync::Arc;

use sqlx::PgPool;

use crate::ai::AiService;
use crate::auth::TokenVerifier;
use crate::billing::BillingService;
use crate::config::AppConfig;
use crate::layers::rate_limit::RateLimitState;
use crate::policy::PolicyEngine;
use crate::realtime::Notifier;
use crate::ssrf::{HickoryHostResolver, ReqwestTransport, SafeFetcher};
use crate::tts::TtsService;
use crate::verified_cook_receipt::ReceiptSealer;
use crate::voice::VoiceService;

/// Concrete SSRF-guarded fetcher used by the router.
pub type AppFetcher = SafeFetcher<HickoryHostResolver, ReqwestTransport>;

/// Everything a handler may need, shared behind an `Arc`.
pub struct AppState {
    /// Postgres pool.
    pub db: PgPool,
    /// Loaded configuration.
    pub config: AppConfig,
    /// Authorization policy.
    pub policy: Arc<PolicyEngine>,
    /// Token verifier. Absent when OIDC is not configured: protected routes
    /// then fail closed with `503`.
    pub auth: Option<Arc<dyn TokenVerifier>>,
    /// Realtime `LISTEN`/`NOTIFY` bridge.
    pub realtime: Notifier,
    /// Per-client rate limiter.
    pub rate_limit: RateLimitState,
    /// SSRF-guarded outbound fetcher.
    pub fetcher: Arc<AppFetcher>,
    /// AI capabilities. `None` when no provider is configured: AI is optional
    /// and the import endpoints then stay deterministic.
    pub ai: Option<Arc<AiService>>,
    /// Voice token minting. `None` when no voice provider is configured:
    /// Cook Mode keeps working with local commands only.
    pub voice: Option<Arc<VoiceService>>,
    /// Server speech synthesis. `None` when no TTS provider is configured:
    /// Cook Mode keeps reading steps with the browser synthesizer.
    pub tts: Option<Arc<TtsService>>,
    /// Stripe billing. `None` when Stripe is not configured: checkout,
    /// portal and webhooks then answer `503` and plans stay as they are.
    pub billing: Option<Arc<BillingService>>,
    /// Verified Cook receipt sealing through `NexusZT`. `None` when
    /// `SAZN_NEXUS_TOKEN` is not configured: the cook is recorded without a
    /// sealed receipt (see [`crate::verified_cook_receipt`]).
    pub sealer: Option<Arc<dyn ReceiptSealer>>,
}

#[cfg(test)]
mod tests {
    use super::AppState;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn app_state_is_shareable_across_tasks() {
        assert_send_sync::<std::sync::Arc<AppState>>();
    }
}
