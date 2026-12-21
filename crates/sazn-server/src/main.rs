//! `sazn-server` binary: the Axum HTTP API.
#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use sazn_server::ai::AiService;
use sazn_server::auth::jwks::{HttpJwksSource, JwksCache, SystemClock};
use sazn_server::auth::oidc::OidcVerifier;
use sazn_server::auth::TokenVerifier;
use sazn_server::billing::BillingService;
use sazn_server::config::{AppConfig, ProcessEnv};
use sazn_server::layers::rate_limit::RateLimitState;
use sazn_server::policy::PolicyEngine;
use sazn_server::realtime::Notifier;
use sazn_server::router::router;
use sazn_server::ssrf::{
    HickoryHostResolver, ReqwestTransport, SafeFetcher, SsrfPolicy, FETCH_TIMEOUT, MAX_BODY_BYTES,
};
use sazn_server::state::AppState;
use sazn_server::tts::TtsService;
use sazn_server::verified_cook_receipt;
use sazn_server::voice::VoiceService;
use sazn_server::{db, telemetry};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = AppConfig::from_env(&ProcessEnv)?;
    telemetry::init(false)?;
    let database_url = config
        .database_url
        .as_ref()
        .ok_or("DATABASE_URL is required to start the server")?;
    let pool = db::connect(
        database_url.expose(),
        config.db_max_connections,
        Duration::from_millis(config.db_acquire_timeout_ms),
    )
    .await?;
    db::migrate(&pool).await?;

    let auth: Option<Arc<dyn TokenVerifier>> = if let Some(oidc) = &config.oidc {
        let jwks_uri = oidc
            .jwks_uri
            .as_deref()
            .ok_or("SAZN_OIDC_JWKS_URI is required for offline token verification")?;
        let url = url::Url::parse(jwks_uri)?;
        let source = HttpJwksSource::new(url)?;
        let cache = JwksCache::new(
            source,
            Duration::from_secs(config.jwks_cache_ttl_secs),
            Arc::new(SystemClock::new()),
        );
        let verifier = OidcVerifier::new(&oidc.issuer, &oidc.audience, cache)?;
        Some(Arc::new(verifier))
    } else {
        tracing::warn!("OIDC is not configured: protected routes will answer 503");
        None
    };

    let realtime = Notifier::with_listener(pool.clone(), 1_024)?;
    let rate_limit = RateLimitState::new(config.rate_limit);
    let fetcher = Arc::new(SafeFetcher::new(
        SsrfPolicy::standard(),
        HickoryHostResolver::from_system()?,
        ReqwestTransport::new(FETCH_TIMEOUT, MAX_BODY_BYTES),
    ));
    let ai = AiService::from_config(&config)?.map(Arc::new);
    if ai.is_none() {
        tracing::info!("AI is not configured: import stays deterministic");
    }
    let voice = VoiceService::from_config(&config)?.map(Arc::new);
    if voice.is_none() {
        tracing::info!("voice is not configured: Cook Mode keeps local commands only");
    }
    let tts = TtsService::from_config(&config)?.map(Arc::new);
    if tts.is_none() {
        tracing::info!("TTS is not configured: Cook Mode keeps browser synthesis only");
    }
    let billing = BillingService::from_config(&config)?.map(Arc::new);
    if billing.is_none() {
        tracing::info!("Stripe is not configured: checkout, portal and webhooks answer 503");
    }
    let sealer = verified_cook_receipt::sealer_from_config(&config)?;
    if sealer.is_none() {
        tracing::info!(
            "NexusZT sealing is not configured: verified cooks are recorded without a sealed receipt"
        );
    }
    let bind_addr = config.bind_addr;
    let state = Arc::new(AppState {
        db: pool,
        config,
        policy: Arc::new(PolicyEngine::new()),
        auth,
        realtime,
        rate_limit,
        fetcher,
        ai,
        voice,
        tts,
        billing,
        sealer,
    });

    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    tracing::info!(%bind_addr, "sazn-server listening");
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

/// Waits for Ctrl+C.
async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!(%error, "failed to listen for shutdown signal");
    }
}
