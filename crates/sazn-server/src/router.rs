//! Axum router assembly and HTTP-layer configuration.
//!
//! Layers, outermost first: request id, rate limit, tracing, timeout, body
//! limit, request-id propagation. The body limit and timeout values come from
//! [`crate::config::AppConfig`].

use std::sync::Arc;
use std::time::Duration;

use axum::http::header::HeaderName;
use axum::http::Request;
use axum::middleware;
use axum::routing::{delete, get, post, put};
use axum::Router;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId, SetRequestIdLayer,
};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::handlers;
use crate::health;
use crate::layers::rate_limit::rate_limit_middleware;
use crate::state::AppState;

/// Header carrying the correlation id.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Generates a UUID v4 request id.
#[derive(Debug, Clone, Copy, Default)]
pub struct MakeUuid;

impl MakeRequestId for MakeUuid {
    fn make_request_id<B>(&mut self, _request: &Request<B>) -> Option<RequestId> {
        let id = uuid::Uuid::new_v4();
        axum::http::HeaderValue::from_str(&id.to_string())
            .ok()
            .map(RequestId::new)
    }
}

/// Builds the application router with every layer applied.
pub fn router(state: Arc<AppState>) -> Router {
    let request_id_header = HeaderName::from_static(REQUEST_ID_HEADER);
    let propagate_header = request_id_header.clone();
    let body_limit = state.config.request_body_limit_bytes;
    let timeout = Duration::from_secs(state.config.request_timeout_secs);

    let routes = Router::new()
        .route("/health", get(health::liveness))
        .route("/health/ready", get(health::readiness))
        .route("/api/entitlements", get(handlers::entitlements))
        .route("/api/usage", get(handlers::usage))
        .route("/api/account/export", get(handlers::account_export))
        .route("/api/account", delete(handlers::account_delete))
        .route("/api/households", post(crate::households::create))
        .route(
            "/api/households/members",
            get(crate::households::list_members).post(crate::households::add_member),
        )
        .route(
            "/api/households/members/{uid}",
            delete(crate::households::remove_member),
        )
        .route(
            "/api/households/members/{uid}/constraints",
            get(crate::constraints::list).put(crate::constraints::set),
        )
        .route("/api/safety/evaluate", post(handlers::safety_evaluate))
        .route("/api/import/url", post(handlers::import_url))
        .route("/api/import/text", post(handlers::import_text))
        .route("/api/voice/live-token", post(handlers::voice_live_token))
        .route("/api/tts/speech", post(handlers::tts_speech))
        .route("/api/reviews", post(crate::reviews::create_review))
        .route("/api/cook-sessions", post(crate::cook_sessions::start))
        .route(
            "/api/cook-sessions/{recipe_id}/progress",
            put(crate::cook_sessions::update_progress),
        )
        .route(
            "/api/cook-sessions/{recipe_id}/feedback",
            post(crate::cook_sessions::submit_feedback),
        )
        .route(
            "/api/cook-sessions/{recipe_id}/complete",
            post(crate::cook_sessions::complete),
        )
        .route(
            "/api/verified-cooks",
            post(crate::verified_cooks::create_verified_cook),
        )
        .route("/api/stripe/webhook", post(handlers::stripe_webhook))
        .route("/api/billing/checkout", post(handlers::billing_checkout))
        .route("/api/billing/portal", post(handlers::billing_portal))
        .route(
            "/api/shopping/{list_id}/events",
            get(handlers::shopping_events),
        )
        .with_state(state.clone());

    routes
        // Applied inside-out: the last call is the outermost layer.
        .layer(PropagateRequestIdLayer::new(propagate_header))
        .layer(RequestBodyLimitLayer::new(body_limit))
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            timeout,
        ))
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(state, rate_limit_middleware))
        .layer(SetRequestIdLayer::new(request_id_header, MakeUuid))
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU32;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use axum::body::{to_bytes, Body};
    use axum::http::{header, Request, StatusCode};
    use axum::response::Response;
    use axum::Router;
    use sazn_core::num::Seconds;
    use sazn_nexus::SealedReceipt;
    use sazn_receipt::kinds::ReceiptKind;
    use tower::Service;

    use super::router;
    use crate::auth::{AuthError, TokenVerifier, VerifiedClaims, VerifyFuture};
    use crate::billing::provider::{FakeStripe, FakeStripeReply};
    use crate::billing::webhook::signature_header;
    use crate::billing::{BillingService, BillingSettings, PriceCatalog};
    use crate::config::{AppConfig, Redacted};
    use crate::db;
    use crate::layers::rate_limit::{RateLimitConfig, RateLimitState};
    use crate::policy::PolicyEngine;
    use crate::realtime::{DbEvent, Notifier};
    use crate::ssrf::{
        HickoryHostResolver, ReqwestTransport, SafeFetcher, SsrfPolicy, FETCH_TIMEOUT,
        MAX_BODY_BYTES,
    };
    use crate::state::AppState;
    use crate::tts::provider::{FakeSpeechReply, FakeTtsProvider, SpeechAudio};
    use crate::tts::TtsService;
    use crate::verified_cook_receipt::{ReceiptSealer, SealFuture};
    use crate::voice::provider::{EphemeralToken, FakeLiveProvider, FakeTokenReply};
    use crate::voice::{VoiceService, VoiceSettings};

    const UNREACHABLE: &str = "postgres://sazn:secret@127.0.0.1:1/sazn";
    const LIST_ID: &str = "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60";

    struct FakeVerifier {
        fail: bool,
    }

    impl TokenVerifier for FakeVerifier {
        fn verify<'a>(&'a self, token: &'a str) -> VerifyFuture<'a> {
            let fail = self.fail;
            Box::pin(async move {
                if fail || token.is_empty() {
                    return Err(AuthError::InvalidToken("fixture".to_owned()));
                }
                Ok(VerifiedClaims {
                    subject: "user-1".to_owned(),
                })
            })
        }
    }

    fn permissive_rate_limit() -> RateLimitConfig {
        RateLimitConfig {
            requests_per_second: NonZeroU32::new(1_000).unwrap_or(NonZeroU32::MIN),
            burst: NonZeroU32::new(1_000).unwrap_or(NonZeroU32::MIN),
        }
    }

    fn test_state(
        auth: Option<Arc<dyn TokenVerifier>>,
        window_ms: u64,
        rate_limit: RateLimitConfig,
    ) -> Result<Arc<AppState>, Box<dyn Error>> {
        let config = AppConfig {
            sse_batch_window_ms: window_ms,
            db_acquire_timeout_ms: 100,
            rate_limit,
            ..AppConfig::default()
        };
        let db = db::lazy_pool(UNREACHABLE, Duration::from_millis(100))?;
        Ok(Arc::new(AppState {
            db,
            policy: Arc::new(PolicyEngine::new()),
            auth,
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(config.rate_limit),
            fetcher: Arc::new(SafeFetcher::new(
                SsrfPolicy::standard(),
                HickoryHostResolver::from_system()?,
                ReqwestTransport::new(FETCH_TIMEOUT, MAX_BODY_BYTES),
            )),
            ai: None,
            voice: None,
            tts: None,
            billing: None,
            sealer: None,
            config,
        }))
    }

    fn verifier(fail: bool) -> Arc<dyn TokenVerifier> {
        Arc::new(FakeVerifier { fail })
    }

    const WEBHOOK_SECRET: &str = "whsec_test_secret";

    fn billing_service(replies: Vec<FakeStripeReply>) -> BillingService {
        BillingService::new(
            Arc::new(FakeStripe::new(replies)),
            BillingSettings {
                prices: PriceCatalog {
                    plus_monthly: Some("price_plus_monthly".to_owned()),
                    plus_yearly: Some("price_plus_yearly".to_owned()),
                },
                success_url: "https://sazn.example/plus?ok=1".to_owned(),
                cancel_url: "https://sazn.example/plus?cancel=1".to_owned(),
                portal_return_url: "https://sazn.example/account".to_owned(),
                webhook_tolerance_s: 300,
            },
            Redacted::new(WEBHOOK_SECRET.to_owned()),
        )
    }

    fn with_billing(base: &Arc<AppState>, billing: BillingService) -> Arc<AppState> {
        Arc::new(AppState {
            db: base.db.clone(),
            config: base.config.clone(),
            policy: Arc::clone(&base.policy),
            auth: base.auth.clone(),
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(base.config.rate_limit),
            fetcher: Arc::clone(&base.fetcher),
            ai: base.ai.clone(),
            voice: base.voice.clone(),
            tts: base.tts.clone(),
            billing: Some(Arc::new(billing)),
            sealer: base.sealer.clone(),
        })
    }

    /// Sealer that replays one canned receipt and counts how often it was
    /// asked to seal.
    struct CountingSealer {
        calls: Arc<AtomicUsize>,
    }

    impl ReceiptSealer for CountingSealer {
        fn seal<'a>(
            &'a self,
            _kind: ReceiptKind,
            _payload: &'a serde_json::Value,
        ) -> SealFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                Ok(SealedReceipt {
                    receipt_id: [7; 32],
                    leaf_index: 0,
                    tree_size: 1,
                    signature: vec![9; 64],
                    prev_hash: [8; 32],
                })
            })
        }
    }

    /// The state of `base` with a configured receipt sealer.
    fn with_sealer(base: &Arc<AppState>, sealer: Arc<dyn ReceiptSealer>) -> Arc<AppState> {
        Arc::new(AppState {
            db: base.db.clone(),
            config: base.config.clone(),
            policy: Arc::clone(&base.policy),
            auth: base.auth.clone(),
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(base.config.rate_limit),
            fetcher: Arc::clone(&base.fetcher),
            ai: base.ai.clone(),
            voice: base.voice.clone(),
            tts: base.tts.clone(),
            billing: base.billing.clone(),
            sealer: Some(sealer),
        })
    }

    fn post_webhook(body: &str, signature: Option<&str>) -> Result<Request<Body>, Box<dyn Error>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/stripe/webhook")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, body.len());
        if let Some(signature) = signature {
            builder = builder.header("Stripe-Signature", signature);
        }
        Ok(builder.body(Body::from(body.to_owned()))?)
    }

    async fn send(app: &mut Router, request: Request<Body>) -> Response {
        match std::future::poll_fn(|cx| <Router as Service<Request<Body>>>::poll_ready(app, cx))
            .await
        {
            Ok(()) => {}
            Err(never) => match never {},
        }
        match app.call(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        }
    }

    fn get(path: &str) -> Result<Request<Body>, Box<dyn Error>> {
        Ok(Request::builder().uri(path).body(Body::empty())?)
    }

    fn bearer(mut request: Request<Body>) -> Request<Body> {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            header::HeaderValue::from_static("Bearer test-token"),
        );
        request
    }

    fn post_json(path: &str, body: &str) -> Result<Request<Body>, Box<dyn Error>> {
        Ok(Request::builder()
            .method("POST")
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, body.len())
            .body(Body::from(body.to_owned()))?)
    }

    async fn body_string(response: Response) -> Result<String, Box<dyn Error>> {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
        Ok(String::from_utf8(bytes.to_vec())?)
    }

    fn header(response: &Response, name: header::HeaderName) -> String {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned()
    }

    #[tokio::test]
    async fn health_is_public_and_gets_a_request_id() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(None, 50, permissive_rate_limit())?);
        let response = send(&mut app, get("/health")?).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header(&response, header::HeaderName::from_static("x-request-id")).len(),
            36
        );
        assert!(body_string(response).await?.contains("ok"));
        Ok(())
    }

    #[tokio::test]
    async fn ready_without_database_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(None, 50, permissive_rate_limit())?);
        let response = send(&mut app, get("/health/ready")?).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn protected_route_without_token_is_401() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let response = send(&mut app, get("/api/entitlements")?).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            header(&response, header::CONTENT_TYPE),
            "application/problem+json"
        );
        Ok(())
    }

    #[tokio::test]
    async fn auth_not_configured_fails_closed() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(None, 50, permissive_rate_limit())?);
        let response = send(&mut app, bearer(get("/api/entitlements")?)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response).await?.contains("AUTH_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn invalid_token_is_401() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(true)),
            50,
            permissive_rate_limit(),
        )?);
        let response = send(&mut app, bearer(get("/api/entitlements")?)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn authenticated_without_database_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let response = send(&mut app, bearer(get("/api/entitlements")?)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn shopping_events_streams_a_notification() -> Result<(), Box<dyn Error>> {
        let state = test_state(Some(verifier(false)), 100, permissive_rate_limit())?;
        let notifier = state.realtime.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = notifier.publish(DbEvent {
                channel: format!("shopping_{LIST_ID}"),
                payload: "{\"rev\":2}".to_owned(),
            });
        });
        let mut app = router(state);
        let response = send(
            &mut app,
            bearer(get(&format!("/api/shopping/{LIST_ID}/events"))?),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, header::CONTENT_TYPE), "text/event-stream");
        let body = body_string(response).await?;
        assert!(body.contains("event: shopping"));
        assert!(body.contains("{\"rev\":2}"));
        Ok(())
    }

    #[tokio::test]
    async fn shopping_events_rejects_non_uuid() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let response = send(&mut app, bearer(get("/api/shopping/not-a-uuid/events")?)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn import_url_rejects_http_before_the_database() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/import/url",
            "{\"url\":\"http://example.com/recipe\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = body_string(response).await?;
        assert!(body.contains("SSRF_BLOCKED"));
        Ok(())
    }

    #[tokio::test]
    async fn import_text_rejects_unsupported_content_type_before_the_database(
    ) -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/import/text",
            "{\"text\":\"<html></html>\",\"content_type\":\"image/png\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert!(body_string(response)
            .await?
            .contains("IMPORT_UNSUPPORTED_CONTENT_TYPE"));
        Ok(())
    }

    #[tokio::test]
    async fn import_text_rejects_oversized_text_before_the_database() -> Result<(), Box<dyn Error>>
    {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let text = "a".repeat(MAX_BODY_BYTES + 1);
        let body = format!("{{\"text\":\"{text}\"}}");
        let request = bearer(post_json("/api/import/text", &body)?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn import_text_with_a_valid_request_reaches_the_database() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/import/text",
            "{\"text\":\"<html></html>\"}",
        )?);
        let response = send(&mut app, request).await;
        // Reaches the database (503) rather than being rejected earlier.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn safety_evaluate_is_authenticated_but_never_entitlement_gated(
    ) -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/safety/evaluate",
            &format!("{{\"recipe_id\":\"{LIST_ID}\"}}"),
        )?);
        let response = send(&mut app, request).await;
        // Reaches the database (503) rather than a 403: RS-09.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn account_export_requires_auth_and_reaches_the_database() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        // Without a token: 401, the export never runs.
        let response = send(&mut app, get("/api/account/export")?).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        // With a token: authenticated, then the database is the only blocker.
        let response = send(&mut app, bearer(get("/api/account/export")?)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn account_delete_is_delete_only_and_requires_auth() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let response = send(&mut app, get("/api/account")?).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let request = bearer(
            Request::builder()
                .method("DELETE")
                .uri("/api/account")
                .body(Body::empty())?,
        );
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn household_routes_require_auth_and_reach_the_database() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let requests = || -> Result<Vec<Request<Body>>, Box<dyn Error>> {
            Ok(vec![
                post_json("/api/households", "")?,
                get("/api/households/members")?,
                post_json("/api/households/members", "{\"uid\":\"other\"}")?,
                Request::builder()
                    .method("DELETE")
                    .uri("/api/households/members/other")
                    .body(Body::empty())?,
                get("/api/households/members/other/constraints")?,
                Request::builder()
                    .method("PUT")
                    .uri("/api/households/members/other/constraints")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{\"constraints\":[]}"))?,
            ])
        };
        // No token: a problem document, never an anonymous household.
        for request in requests()? {
            let response = send(&mut app, request).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(
                header(&response, header::CONTENT_TYPE),
                "application/problem+json"
            );
        }
        // With a token: authenticated, so the database is the only blocker.
        for request in requests()? {
            let response = send(&mut app, bearer(request)).await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
        // A malformed add-member body is rejected before the database.
        let response = send(
            &mut app,
            bearer(post_json("/api/households/members", "{ not json")?),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn rate_limit_returns_429_with_retry_after() -> Result<(), Box<dyn Error>> {
        let tight = RateLimitConfig {
            requests_per_second: NonZeroU32::new(1).unwrap_or(NonZeroU32::MIN),
            burst: NonZeroU32::new(2).unwrap_or(NonZeroU32::MIN),
        };
        let mut app = router(test_state(None, 50, tight)?);
        assert_eq!(
            send(&mut app, get("/health")?).await.status(),
            StatusCode::OK
        );
        assert_eq!(
            send(&mut app, get("/health")?).await.status(),
            StatusCode::OK
        );
        let response = send(&mut app, get("/health")?).await;
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_ne!(header(&response, header::RETRY_AFTER), "");
        Ok(())
    }

    #[tokio::test]
    async fn oversized_body_is_413() -> Result<(), Box<dyn Error>> {
        let state = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let config = AppConfig {
            request_body_limit_bytes: 64,
            ..state.config.clone()
        };
        let state = Arc::new(AppState {
            db: state.db.clone(),
            config,
            policy: Arc::clone(&state.policy),
            auth: Some(verifier(false)),
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(permissive_rate_limit()),
            fetcher: Arc::clone(&state.fetcher),
            ai: None,
            voice: None,
            tts: None,
            billing: None,
            sealer: None,
        });
        let mut app = router(state);
        let body = format!("{{\"url\":\"https://example.com/{}\"}}", "a".repeat(200));
        let response = send(&mut app, bearer(post_json("/api/import/url", &body)?)).await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_requires_auth() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = post_json("/api/voice/live-token", "{\"locale\":\"es\"}")?;
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_without_provider_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json("/api/voice/live-token", "{\"locale\":\"es\"}")?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("VOICE_NOT_CONFIGURED"));
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_rejects_an_unknown_locale() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json("/api/voice/live-token", "{\"locale\":\"fr\"}")?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("VOICE_LOCALE_UNSUPPORTED"));
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_rejects_an_oversized_locale() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let oversized = "e".repeat(crate::voice::provider::MAX_LOCALE_LEN.saturating_add(1));
        let body = format!("{{\"locale\":\"{oversized}\"}}");
        let request = bearer(post_json("/api/voice/live-token", &body)?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body_string(response)
            .await?
            .contains("VOICE_INPUT_TOO_LARGE"));
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_rejects_a_malformed_body() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json("/api/voice/live-token", "{ not json")?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn voice_live_token_with_a_provider_reaches_the_policy_database(
    ) -> Result<(), Box<dyn Error>> {
        let base = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let voice = Arc::new(VoiceService::new(
            Arc::new(FakeLiveProvider::new(vec![FakeTokenReply::Token(
                EphemeralToken {
                    token: "eph-test".to_owned(),
                    expires_at_epoch_s: 1_700_000_120,
                    model: "sazn-live-1".to_owned(),
                },
            )])),
            VoiceSettings::default(),
        ));
        let state = Arc::new(AppState {
            db: base.db.clone(),
            config: base.config.clone(),
            policy: Arc::clone(&base.policy),
            auth: Some(verifier(false)),
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(permissive_rate_limit()),
            fetcher: Arc::clone(&base.fetcher),
            ai: None,
            voice: Some(voice),
            tts: None,
            billing: None,
            sealer: None,
        });
        let mut app = router(state);
        let request = bearer(post_json("/api/voice/live-token", "{\"locale\":\"ca\"}")?);
        let response = send(&mut app, request).await;
        // The plan lookup is the only remaining blocker: the provider is not
        // reached without entitlement and credits.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_requires_auth() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = post_json("/api/tts/speech", "{\"text\":\"Hola\",\"locale\":\"es\"}")?;
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_without_provider_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/tts/speech",
            "{\"text\":\"Hola\",\"locale\":\"es\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response).await?.contains("TTS_NOT_CONFIGURED"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_rejects_an_unknown_locale() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/tts/speech",
            "{\"text\":\"Hola\",\"locale\":\"fr\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("TTS_LOCALE_UNSUPPORTED"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_rejects_an_oversized_locale() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let oversized = "e".repeat(crate::tts::provider::MAX_LOCALE_LEN.saturating_add(1));
        let body = format!("{{\"text\":\"Hola\",\"locale\":\"{oversized}\"}}");
        let request = bearer(post_json("/api/tts/speech", &body)?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body_string(response).await?.contains("TTS_INPUT_TOO_LARGE"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_rejects_empty_text() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/tts/speech",
            "{\"text\":\"   \",\"locale\":\"es\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response).await?.contains("TTS_EMPTY_TEXT"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_rejects_oversized_text() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let text = "a".repeat(crate::tts::provider::MAX_SPEECH_BYTES.saturating_add(1));
        let body = format!("{{\"text\":\"{text}\",\"locale\":\"es\"}}");
        let request = bearer(post_json("/api/tts/speech", &body)?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body_string(response).await?.contains("TTS_INPUT_TOO_LARGE"));
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_rejects_a_malformed_body() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json("/api/tts/speech", "{ not json")?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn tts_speech_with_a_provider_reaches_the_policy_database() -> Result<(), Box<dyn Error>>
    {
        let base = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let audio = SpeechAudio::new("QUJD".to_owned(), "audio/mpeg".to_owned(), Seconds::new(2))?;
        let tts = Arc::new(TtsService::new(Arc::new(FakeTtsProvider::new(vec![
            FakeSpeechReply::Audio(audio),
        ]))));
        let state = Arc::new(AppState {
            db: base.db.clone(),
            config: base.config.clone(),
            policy: Arc::clone(&base.policy),
            auth: Some(verifier(false)),
            realtime: Notifier::new(16),
            rate_limit: RateLimitState::new(permissive_rate_limit()),
            fetcher: Arc::clone(&base.fetcher),
            ai: None,
            voice: None,
            tts: Some(tts),
            billing: None,
            sealer: None,
        });
        let mut app = router(state);
        let request = bearer(post_json(
            "/api/tts/speech",
            "{\"text\":\"Sofríe la cebolla\",\"locale\":\"ca\"}",
        )?);
        let response = send(&mut app, request).await;
        // The plan lookup is the only remaining blocker: the provider is not
        // reached without entitlement and credits.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn reviews_requires_auth_and_reaches_the_database() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let form = || {
            Request::builder()
                .method("POST")
                .uri("/api/reviews")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("recipe_id=42&rating=300&text=Bien"))
        };
        // No token: a problem document, never an anonymous review.
        let response = send(&mut app, form()?).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            header(&response, header::CONTENT_TYPE),
            "application/problem+json"
        );
        // With a token: authenticated, so the database is the only blocker.
        let response = send(&mut app, bearer(form()?)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        // A body format the endpoint cannot read is rejected first.
        let plain = Request::builder()
            .method("POST")
            .uri("/api/reviews")
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from("recipe_id=42"))?;
        let response = send(&mut app, bearer(plain)).await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        Ok(())
    }

    #[tokio::test]
    async fn cook_session_routes_require_auth_and_reach_the_database() -> Result<(), Box<dyn Error>>
    {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let start_body = format!("{{\"recipe_id\":\"{LIST_ID}\"}}");
        // No token: a problem document, never an anonymous session.
        let response = send(&mut app, post_json("/api/cook-sessions", &start_body)?).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            header(&response, header::CONTENT_TYPE),
            "application/problem+json"
        );
        // With a token: authenticated, so the database is the only blocker.
        let response = send(
            &mut app,
            bearer(post_json("/api/cook-sessions", &start_body)?),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let progress_body = "{\"step_index\":1}";
        for (method, path, body) in [
            (
                "PUT",
                format!("/api/cook-sessions/{LIST_ID}/progress"),
                progress_body,
            ),
            (
                "POST",
                format!("/api/cook-sessions/{LIST_ID}/feedback"),
                "{\"rating_centi\":450}",
            ),
            ("POST", format!("/api/cook-sessions/{LIST_ID}/complete"), ""),
        ] {
            let mut builder = Request::builder()
                .method(method)
                .uri(&path)
                .header(header::AUTHORIZATION, "Bearer test-token");
            if !body.is_empty() {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
            }
            let response = send(&mut app, builder.body(Body::from(body.to_owned()))?).await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
        }

        // A reference that is not a UUID is rejected before the database.
        let request = Request::builder()
            .method("PUT")
            .uri("/api/cook-sessions/not-a-uuid/progress")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(progress_body))?;
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn verified_cook_without_a_sealer_keeps_the_unsealed_path() -> Result<(), Box<dyn Error>>
    {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/verified-cooks",
            &format!(
                "{{\"recipe_id\":\"{LIST_ID}\",\"cook_session_id\":\"{LIST_ID}\",\
                  \"rating_centi\":450}}"
            ),
        )?);
        let response = send(&mut app, request).await;
        // No sealer configured: the endpoint records the row, and the
        // unreachable database is the only blocker (the documented
        // degradation).
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn a_configured_sealer_is_never_reached_without_the_stored_facts(
    ) -> Result<(), Box<dyn Error>> {
        let base = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let calls = Arc::new(AtomicUsize::new(0));
        let mut app = router(with_sealer(
            &base,
            Arc::new(CountingSealer {
                calls: Arc::clone(&calls),
            }),
        ));
        let request = bearer(post_json(
            "/api/verified-cooks",
            &format!(
                "{{\"recipe_id\":\"{LIST_ID}\",\"cook_session_id\":\"{LIST_ID}\",\
                  \"rating_centi\":450}}"
            ),
        )?);
        let response = send(&mut app, request).await;
        // issue() reads and validates the stored rows before sealing; with
        // the database unreachable nothing is sealed.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_without_configuration_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(None, 50, permissive_rate_limit())?);
        let response = send(&mut app, post_webhook("{}", None)?).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("BILLING_NOT_CONFIGURED"));
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_requires_a_signature() -> Result<(), Box<dyn Error>> {
        let base = test_state(None, 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        // No auth header: the signature is the only credential.
        let response = send(&mut app, post_webhook("{}", None)?).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("BILLING_WEBHOOK_INVALID_SIGNATURE"));
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_rejects_a_forged_signature() -> Result<(), Box<dyn Error>> {
        let base = test_state(None, 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let timestamp = chrono::Utc::now().timestamp();
        let signature = format!("t={timestamp},v1=deadbeef");
        let response = send(
            &mut app,
            post_webhook("{\"id\":\"evt_1\"}", Some(&signature))?,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("BILLING_WEBHOOK_INVALID_SIGNATURE"));
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_rejects_an_expired_timestamp() -> Result<(), Box<dyn Error>> {
        let body = "{\"id\":\"evt_1\",\"type\":\"invoice.paid\",\"data\":{\"object\":{}}}";
        let stale = chrono::Utc::now().timestamp() - 3_600;
        let signature = signature_header(WEBHOOK_SECRET, body.as_bytes(), stale);
        let base = test_state(None, 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let response = send(&mut app, post_webhook(body, Some(&signature))?).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("BILLING_WEBHOOK_EXPIRED_TIMESTAMP"));
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_rejects_a_malformed_event_after_verification(
    ) -> Result<(), Box<dyn Error>> {
        let body = "{ not json";
        let timestamp = chrono::Utc::now().timestamp();
        let signature = signature_header(WEBHOOK_SECRET, body.as_bytes(), timestamp);
        let base = test_state(None, 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let response = send(&mut app, post_webhook(body, Some(&signature))?).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(body_string(response)
            .await?
            .contains("BILLING_WEBHOOK_MALFORMED"));
        Ok(())
    }

    #[tokio::test]
    async fn stripe_webhook_with_a_valid_signature_reaches_the_database(
    ) -> Result<(), Box<dyn Error>> {
        let body = "{\"id\":\"evt_test_1\",\"type\":\"invoice.paid\",\"data\":{\"object\":{}}}";
        let timestamp = chrono::Utc::now().timestamp();
        let signature = signature_header(WEBHOOK_SECRET, body.as_bytes(), timestamp);
        let base = test_state(None, 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let response = send(&mut app, post_webhook(body, Some(&signature))?).await;
        // Signature accepted: the unreachable database is the only blocker.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn billing_checkout_requires_auth() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = post_json("/api/billing/checkout", "{\"interval\":\"monthly\"}")?;
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn billing_checkout_validates_the_interval_first() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/billing/checkout",
            "{\"interval\":\"weekly\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn billing_checkout_without_configuration_is_503() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let request = bearer(post_json(
            "/api/billing/checkout",
            "{\"interval\":\"monthly\"}",
        )?);
        let response = send(&mut app, request).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("BILLING_NOT_CONFIGURED"));
        Ok(())
    }

    #[tokio::test]
    async fn billing_checkout_with_configuration_reaches_the_policy_database(
    ) -> Result<(), Box<dyn Error>> {
        let base = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let request = bearer(post_json(
            "/api/billing/checkout",
            "{\"interval\":\"monthly\"}",
        )?);
        let response = send(&mut app, request).await;
        // The plan lookup is the only remaining blocker: no session is
        // created without knowing the caller's plan.
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }

    #[tokio::test]
    async fn billing_portal_requires_auth_and_configuration() -> Result<(), Box<dyn Error>> {
        let mut app = router(test_state(
            Some(verifier(false)),
            50,
            permissive_rate_limit(),
        )?);
        let portal = || {
            Request::builder()
                .method("POST")
                .uri("/api/billing/portal")
                .body(Body::empty())
        };
        let response = send(&mut app, portal()?).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let response = send(&mut app, bearer(portal()?)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("BILLING_NOT_CONFIGURED"));
        Ok(())
    }

    #[tokio::test]
    async fn billing_portal_with_configuration_reaches_the_database() -> Result<(), Box<dyn Error>>
    {
        let base = test_state(Some(verifier(false)), 50, permissive_rate_limit())?;
        let mut app = router(with_billing(&base, billing_service(Vec::new())));
        let request = Request::builder()
            .method("POST")
            .uri("/api/billing/portal")
            .body(Body::empty())?;
        let response = send(&mut app, bearer(request)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body_string(response)
            .await?
            .contains("DATABASE_UNAVAILABLE"));
        Ok(())
    }
}
