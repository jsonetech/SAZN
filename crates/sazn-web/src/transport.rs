//! HTTP transports of the authenticated server calls (R18).
//!
//! Three client seams reach the server, each behind a trait so tests can
//! script it:
//!
//! - [`SpeechClient`] -> `POST /api/tts/speech` (`sazn-server::tts`)
//! - [`LiveTokenClient`] -> `POST /api/voice/live-token` (`sazn-server::voice`)
//! - [`BillingClient`] -> `POST /api/billing/checkout` and `POST /api/billing/portal`
//!   (`sazn-server::billing`)
//!
//! [`HttpTransports`] implements all three with the browser `fetch` API. The
//! credential is read from the [`AuthTokenStore`] on every call, attached as
//! the `Authorization` header, and never logged, rendered or kept in the
//! request description ([`Bearer`] prints redacted).
//!
//! Everything except the fetch call itself is plain host code, so the request
//! shape ([`speech_request`], [`live_token_request`], [`checkout_request`],
//! [`portal_request`]) and the status mapping ([`speech_outcome`],
//! [`token_outcome`], [`checkout_outcome`], [`portal_outcome`]) are unit-tested
//! without a browser. Outside the browser (SSR, host tests) the transports
//! describe the request but send nothing: every call answers with its
//! documented failure instead of pretending to have reached the server.

use std::fmt;
use std::sync::Arc;

use leptos::prelude::{Callable, Callback};
use sazn_proto::billing::{CheckoutCreated, CheckoutRequest, PortalCreated};
use sazn_proto::{
    CookSessionFeedbackRequest, CookSessionProgressRequest, CookSessionTimer, LiveVoiceToken,
    TimerPhase, TtsRequest, TtsSpeech, VoiceSessionRequest,
};

use crate::auth::{AuthTokenStore, SessionToken};
use crate::components::billing::{
    BillingCallback, BillingClient, BillingError, BillingInterval, BillingOutcome,
};
use crate::cook::live_voice::{LiveTokenClient, LiveVoiceError, TokenCallback, TokenOutcome};
use crate::cook::session::CookSession;
use crate::cook::speak::{SpeechCallback, SpeechClient, SpeechError, SpeechOutcome};
use crate::cook::store::{CookSync, CookSyncEvent};
use crate::cook::timer::{CookTimer, TimerState};

/// Path of the speech synthesis endpoint.
pub const SPEECH_PATH: &str = "/api/tts/speech";
/// Path of the Live API token endpoint.
pub const LIVE_TOKEN_PATH: &str = "/api/voice/live-token";
/// Path of the Plus checkout endpoint.
pub const CHECKOUT_PATH: &str = "/api/billing/checkout";
/// Path of the billing portal endpoint.
pub const PORTAL_PATH: &str = "/api/billing/portal";

/// Absolute URL of `path` under `base_url`, with a single separating slash.
#[must_use]
pub fn endpoint_url(base_url: &str, path: &str) -> String {
    let base = base_url.trim_end_matches('/');
    format!("{base}{path}")
}

/// `Authorization` header value of the session.
///
/// The credential is a secret: its [`fmt::Debug`] is redacted and
/// [`Self::expose`] is the only way to read it, for the request header.
#[derive(Clone, PartialEq, Eq)]
pub struct Bearer(String);

impl Bearer {
    /// Header value for `token`.
    #[must_use]
    pub fn new(token: &SessionToken) -> Self {
        Self(format!("Bearer {}", token.expose()))
    }

    /// The raw header value, for the request headers only.
    ///
    /// Callers must never pass it to a log, a rendered attribute or a URL.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Bearer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Bearer(<redacted>)")
    }
}

/// Bearer of the current session, `None` when signed out.
#[must_use]
pub fn bearer_of(store: &dyn AuthTokenStore) -> Option<Bearer> {
    store.load().as_ref().map(Bearer::new)
}

/// HTTP method of a transport request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    /// Create or submit (`POST`).
    Post,
    /// Replace (`PUT`).
    Put,
}

impl HttpMethod {
    /// Token sent on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Put => "PUT",
        }
    }
}

/// One request as described before any browser call.
///
/// [`fmt::Debug`] prints the URL only: the body carries user text and the
/// bearer is a credential, so neither ever reaches a log.
#[derive(Clone, PartialEq, Eq)]
pub struct TransportRequest {
    /// Absolute request URL.
    pub url: String,
    /// HTTP method.
    pub method: HttpMethod,
    /// JSON body, when the endpoint takes one.
    pub body: Option<String>,
    /// Session credential, when the tab is signed in.
    pub bearer: Option<Bearer>,
}

impl fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransportRequest")
            .field("url", &self.url)
            .field("method", &self.method)
            .field("body", &self.body.as_ref().map(|_| "<redacted>"))
            .field("bearer", &self.bearer)
            .finish()
    }
}

/// Request of one speech synthesis, `None` when the body cannot serialize.
#[must_use]
pub fn speech_request(
    base_url: &str,
    bearer: Option<Bearer>,
    request: &TtsRequest,
) -> Option<TransportRequest> {
    let body = serde_json::to_string(request).ok()?;
    Some(TransportRequest {
        url: endpoint_url(base_url, SPEECH_PATH),
        method: HttpMethod::Post,
        body: Some(body),
        bearer,
    })
}

/// Request of one Live API token, `None` when the body cannot serialize.
#[must_use]
pub fn live_token_request(
    base_url: &str,
    bearer: Option<Bearer>,
    request: &VoiceSessionRequest,
) -> Option<TransportRequest> {
    let body = serde_json::to_string(request).ok()?;
    Some(TransportRequest {
        url: endpoint_url(base_url, LIVE_TOKEN_PATH),
        method: HttpMethod::Post,
        body: Some(body),
        bearer,
    })
}

/// Request of one Plus checkout, `None` when the body cannot serialize.
#[must_use]
pub fn checkout_request(
    base_url: &str,
    bearer: Option<Bearer>,
    request: &CheckoutRequest,
) -> Option<TransportRequest> {
    let body = serde_json::to_string(request).ok()?;
    Some(TransportRequest {
        url: endpoint_url(base_url, CHECKOUT_PATH),
        method: HttpMethod::Post,
        body: Some(body),
        bearer,
    })
}

/// Request of one billing portal session: the endpoint takes no body.
#[must_use]
pub fn portal_request(base_url: &str, bearer: Option<Bearer>) -> TransportRequest {
    TransportRequest {
        url: endpoint_url(base_url, PORTAL_PATH),
        method: HttpMethod::Post,
        body: None,
        bearer,
    }
}

/// Path of the cook-session endpoints.
pub const COOK_SESSIONS_PATH: &str = "/api/cook-sessions";

/// Checked checklist indexes of `session`, as the server stores them.
fn checked_steps(session: &CookSession) -> Vec<u32> {
    session
        .checked
        .iter()
        .enumerate()
        .filter(|(_, flag)| **flag)
        .filter_map(|(index, _)| u32::try_from(index).ok())
        .collect()
}

impl From<&CookTimer> for CookSessionTimer {
    fn from(timer: &CookTimer) -> Self {
        Self {
            id: timer.id,
            step_index: timer.step_index,
            duration_s: timer.duration_s,
            paused_remaining_s: timer.paused_remaining_s,
            ends_at_epoch_s: timer.ends_at_epoch_s,
            state: match timer.state {
                TimerState::Paused => TimerPhase::Paused,
                TimerState::Running => TimerPhase::Running,
                TimerState::Finished => TimerPhase::Finished,
            },
        }
    }
}

/// Request mirroring the progress of `session`.
///
/// `None` when the session carries no server recipe reference (the id spaces
/// have not converged) or when the body cannot serialize.
#[must_use]
pub fn cook_progress_request(
    base_url: &str,
    bearer: Option<Bearer>,
    session: &CookSession,
) -> Option<TransportRequest> {
    let recipe_ref = session.recipe_ref.as_deref()?;
    let request = CookSessionProgressRequest {
        step_index: session.step,
        checked_steps: checked_steps(session),
        timers: session.timers.iter().map(CookSessionTimer::from).collect(),
    };
    let body = serde_json::to_string(&request).ok()?;
    Some(TransportRequest {
        url: endpoint_url(
            base_url,
            &format!("{COOK_SESSIONS_PATH}/{recipe_ref}/progress"),
        ),
        method: HttpMethod::Put,
        body: Some(body),
        bearer,
    })
}

/// Request recording the feedback of a cook, `None` when the body cannot
/// serialize.
#[must_use]
pub fn cook_feedback_request(
    base_url: &str,
    bearer: Option<Bearer>,
    recipe_ref: &str,
    rating_centi: u16,
) -> Option<TransportRequest> {
    let body = serde_json::to_string(&CookSessionFeedbackRequest { rating_centi }).ok()?;
    Some(TransportRequest {
        url: endpoint_url(
            base_url,
            &format!("{COOK_SESSIONS_PATH}/{recipe_ref}/feedback"),
        ),
        method: HttpMethod::Post,
        body: Some(body),
        bearer,
    })
}

/// Request completing the cook of `recipe_ref`: the endpoint takes no body.
#[must_use]
pub fn cook_complete_request(
    base_url: &str,
    bearer: Option<Bearer>,
    recipe_ref: &str,
) -> TransportRequest {
    TransportRequest {
        url: endpoint_url(
            base_url,
            &format!("{COOK_SESSIONS_PATH}/{recipe_ref}/complete"),
        ),
        method: HttpMethod::Post,
        body: None,
        bearer,
    }
}

/// Answer of a speech request: the audio or the typed failure.
#[must_use]
pub fn speech_outcome(status: u16, body: &str) -> SpeechOutcome {
    if (200..300).contains(&status) {
        return match serde_json::from_str::<TtsSpeech>(body) {
            Ok(speech) => SpeechOutcome::Audio(speech),
            Err(_) => SpeechOutcome::Failed(SpeechError::InvalidResponse),
        };
    }
    SpeechOutcome::Failed(match status {
        401 => SpeechError::Unauthenticated,
        // 402 is the AI budget: the plan cannot use voice right now.
        402 | 403 => SpeechError::Forbidden,
        429 => SpeechError::RateLimited,
        500..=599 => SpeechError::Unavailable,
        _ => SpeechError::InvalidResponse,
    })
}

/// Answer of a Live API token request.
#[must_use]
pub fn token_outcome(status: u16, body: &str) -> TokenOutcome {
    if (200..300).contains(&status) {
        return match serde_json::from_str::<LiveVoiceToken>(body) {
            Ok(token) => TokenOutcome::Token(token),
            Err(_) => TokenOutcome::Failed(LiveVoiceError::RequestFailed),
        };
    }
    // The error set is deliberately small: the local grammar keeps working.
    TokenOutcome::Failed(LiveVoiceError::RequestFailed)
}

/// Typed failure shared by the two billing endpoints.
fn billing_error(status: u16) -> BillingError {
    match status {
        401 => BillingError::Unauthenticated,
        429 | 500..=599 => BillingError::Unavailable,
        _ => BillingError::InvalidResponse,
    }
}

/// Answer of a checkout request: the hosted page or the typed failure.
#[must_use]
pub fn checkout_outcome(status: u16, body: &str) -> BillingOutcome {
    if (200..300).contains(&status) {
        return match serde_json::from_str::<CheckoutCreated>(body) {
            Ok(created) => BillingOutcome::Redirect(created.url),
            Err(_) => BillingOutcome::Failed(BillingError::InvalidResponse),
        };
    }
    BillingOutcome::Failed(billing_error(status))
}

/// Answer of a portal request: the hosted page or the typed failure.
#[must_use]
pub fn portal_outcome(status: u16, body: &str) -> BillingOutcome {
    if (200..300).contains(&status) {
        return match serde_json::from_str::<PortalCreated>(body) {
            Ok(created) => BillingOutcome::Redirect(created.url),
            Err(_) => BillingOutcome::Failed(BillingError::InvalidResponse),
        };
    }
    BillingOutcome::Failed(billing_error(status))
}

/// `fetch`-based implementations of the three authenticated client traits.
///
/// Construct it with the tab's [`AuthTokenStore`] and share it as any of the
/// trait objects it implements. Outside the browser it answers every call with
/// the documented failure and never touches the network.
pub struct HttpTransports {
    base_url: String,
    auth: Arc<dyn AuthTokenStore>,
}

impl HttpTransports {
    /// Transports for `auth` against the configured backend URL.
    #[must_use]
    pub fn new(auth: Arc<dyn AuthTokenStore>) -> Self {
        Self::with_base_url(sazn_client::config::backend_base_url(), auth)
    }

    /// Transports for `auth` against an explicit backend URL.
    #[must_use]
    pub fn with_base_url(base_url: impl Into<String>, auth: Arc<dyn AuthTokenStore>) -> Self {
        Self {
            base_url: base_url.into(),
            auth,
        }
    }

    /// Base URL every request is built from.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Bearer of the current session, `None` when signed out.
    fn bearer(&self) -> Option<Bearer> {
        bearer_of(self.auth.as_ref())
    }
}

impl SpeechClient for HttpTransports {
    fn synthesize(&self, request: TtsRequest, done: SpeechCallback) {
        let sent = speech_request(&self.base_url, self.bearer(), &request);
        dispatch(
            sent,
            done,
            speech_outcome,
            SpeechOutcome::Failed(SpeechError::Unavailable),
        );
    }
}

impl LiveTokenClient for HttpTransports {
    fn request(&self, request: VoiceSessionRequest, done: TokenCallback) {
        let sent = live_token_request(&self.base_url, self.bearer(), &request);
        dispatch(
            sent,
            done,
            token_outcome,
            TokenOutcome::Failed(LiveVoiceError::RequestFailed),
        );
    }
}

impl BillingClient for HttpTransports {
    fn checkout(&self, interval: BillingInterval, done: BillingCallback) {
        let sent = checkout_request(&self.base_url, self.bearer(), &interval.request());
        dispatch(
            sent,
            done,
            checkout_outcome,
            BillingOutcome::Failed(BillingError::Unavailable),
        );
    }

    fn portal(&self, done: BillingCallback) {
        let sent = portal_request(&self.base_url, self.bearer());
        dispatch(
            Some(sent),
            done,
            portal_outcome,
            BillingOutcome::Failed(BillingError::Unavailable),
        );
    }
}

impl CookSync for HttpTransports {
    fn send(&self, event: CookSyncEvent) {
        let sent = match &event {
            CookSyncEvent::Progress { session, .. } => {
                cook_progress_request(&self.base_url, self.bearer(), session)
            }
            CookSyncEvent::Feedback {
                recipe_ref,
                rating_centi,
            } => cook_feedback_request(&self.base_url, self.bearer(), recipe_ref, *rating_centi),
            CookSyncEvent::Completed { recipe_ref, .. } => Some(cook_complete_request(
                &self.base_url,
                self.bearer(),
                recipe_ref,
            )),
        };
        send_silent(sent);
    }
}

/// Sends `request` without waiting for the answer.
///
/// Cook Mode never blocks on the network (RS-08): the mirror is best-effort,
/// the local store already holds the session, so a failed send is silent.
fn send_silent(request: Option<TransportRequest>) {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        if let Some(request) = request {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = http::send(&request).await;
            });
        }
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        let _ = request;
    }
}

/// Sends `request` and delivers `map`'s answer to `done`.
///
/// In the browser the fetch runs on the local executor and `done` runs when
/// the answer arrives. Outside it nothing is sent: `done` receives `fallback`
/// right away, which is the documented failure of each trait.
fn dispatch<T, F>(request: Option<TransportRequest>, done: Callback<T>, map: F, fallback: T)
where
    T: 'static,
    F: Fn(u16, &str) -> T + 'static,
{
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        wasm_bindgen_futures::spawn_local(async move {
            let answer = match request {
                Some(request) => match http::send(&request).await {
                    Some((status, body)) => map(status, &body),
                    None => fallback,
                },
                None => fallback,
            };
            done.run(answer);
        });
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        let _ = (request, map);
        done.run(fallback);
    }
}

/// Browser fetch glue: thin on purpose, so the shape stays host-testable.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod http {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Headers, Request, RequestInit, RequestMode, Response};

    use super::TransportRequest;

    /// Sends `request` and returns its status and text body.
    ///
    /// `None` when the browser refuses the request or the network fails; the
    /// caller maps that to its documented "unavailable" answer.
    pub async fn send(request: &TransportRequest) -> Option<(u16, String)> {
        let window = web_sys::window()?;
        let init = RequestInit::new();
        init.set_method(request.method.as_str());
        // Cross-origin only in development (the API may live on its own
        // port); same-origin requests are not subject to CORS checks.
        init.set_mode(RequestMode::Cors);
        if let Some(body) = request.body.as_deref() {
            init.set_body(&JsValue::from_str(body));
        }
        let headers = Headers::new().ok()?;
        headers.set("Content-Type", "application/json").ok()?;
        if let Some(bearer) = request.bearer.as_ref() {
            // The credential goes straight into the header: never logged.
            headers.set("Authorization", bearer.expose()).ok()?;
        }
        init.set_headers(&headers);
        let sent = Request::new_with_str_and_init(&request.url, &init).ok()?;
        let response = JsFuture::from(window.fetch_with_request(&sent))
            .await
            .ok()?;
        let response: Response = response.dyn_into().ok()?;
        let status = response.status();
        let body = JsFuture::from(response.text().ok()?).await.ok()?;
        Some((status, body.as_string()?))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use leptos::prelude::{Callback, Owner};
    use sazn_core::num::Seconds;
    use sazn_proto::billing::CheckoutRequest;
    use sazn_proto::{LiveVoiceToken, TtsRequest, TtsSpeech, VoiceSessionRequest};

    use super::{
        bearer_of, checkout_outcome, checkout_request, cook_complete_request,
        cook_feedback_request, cook_progress_request, endpoint_url, live_token_request,
        portal_outcome, portal_request, speech_outcome, speech_request, token_outcome, Bearer,
        HttpMethod, HttpTransports,
    };
    use crate::auth::{AuthTokenStore, MemoryAuthTokenStore, SessionToken};
    use crate::components::billing::{
        BillingClient, BillingError, BillingInterval, BillingOutcome,
    };
    use crate::cook::live_voice::{LiveTokenClient, LiveVoiceError, TokenOutcome};
    use crate::cook::session::CookSession;
    use crate::cook::speak::{SpeechClient, SpeechError, SpeechOutcome};
    use crate::cook::store::CookSync;
    use sazn_core::ids::RecipeId;
    use sazn_proto::Step;

    const BASE: &str = "http://127.0.0.1:3000";
    const TOKEN: &str = "jwt-header.payload.signature";
    const RECIPE_REF: &str = "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60";

    fn session() -> Arc<dyn AuthTokenStore> {
        let store = MemoryAuthTokenStore::new();
        if let Some(token) = SessionToken::new(TOKEN) {
            store.save(&token);
        }
        Arc::new(store)
    }

    fn bearer() -> Option<Bearer> {
        bearer_of(session().as_ref())
    }

    #[test]
    fn endpoints_join_the_base_and_the_path_with_one_slash() {
        assert_eq!(
            endpoint_url(BASE, "/api/reviews"),
            "http://127.0.0.1:3000/api/reviews"
        );
        assert_eq!(
            endpoint_url("http://127.0.0.1:3000/", "/api/reviews"),
            "http://127.0.0.1:3000/api/reviews"
        );
        assert_eq!(endpoint_url("", "/api/reviews"), "/api/reviews");
    }

    #[test]
    fn the_bearer_comes_from_the_store_and_is_redacted() {
        let signed_out = MemoryAuthTokenStore::new();
        assert_eq!(bearer_of(&signed_out), None);

        let store = session();
        let Some(bearer) = bearer_of(store.as_ref()) else {
            return;
        };
        assert_eq!(bearer.expose(), format!("Bearer {TOKEN}"));
        let rendered = format!("{bearer:?}");
        assert_eq!(rendered, "Bearer(<redacted>)");
        assert!(!rendered.contains("jwt-header"));
    }

    #[test]
    fn speech_request_matches_the_proto_shape() {
        let request = TtsRequest {
            text: "Sofríe la cebolla".to_owned(),
            locale: "ca".to_owned(),
        };
        let Some(sent) = speech_request(BASE, bearer(), &request) else {
            return;
        };
        assert_eq!(sent.url, "http://127.0.0.1:3000/api/tts/speech");
        assert_eq!(
            sent.body.as_deref(),
            Some(r#"{"text":"Sofríe la cebolla","locale":"ca"}"#)
        );
        assert!(sent.bearer.is_some());
        // Debug never prints the credential nor the spoken text.
        let rendered = format!("{sent:?}");
        assert!(!rendered.contains("jwt-header"), "{rendered}");
        assert!(!rendered.contains("cebolla"), "{rendered}");
        assert!(rendered.contains("/api/tts/speech"), "{rendered}");
    }

    #[test]
    fn live_token_request_matches_the_proto_shape() {
        let request = VoiceSessionRequest {
            locale: "es".to_owned(),
        };
        let Some(sent) = live_token_request(BASE, bearer(), &request) else {
            return;
        };
        assert_eq!(sent.url, "http://127.0.0.1:3000/api/voice/live-token");
        assert_eq!(sent.body.as_deref(), Some(r#"{"locale":"es"}"#));
    }

    #[test]
    fn billing_requests_match_the_proto_shape() {
        let request = CheckoutRequest {
            interval: "yearly".to_owned(),
        };
        let Some(checkout) = checkout_request(BASE, bearer(), &request) else {
            return;
        };
        assert_eq!(checkout.url, "http://127.0.0.1:3000/api/billing/checkout");
        assert_eq!(checkout.body.as_deref(), Some(r#"{"interval":"yearly"}"#));

        let portal = portal_request(BASE, None);
        assert_eq!(portal.url, "http://127.0.0.1:3000/api/billing/portal");
        assert_eq!(portal.body, None);
        assert_eq!(portal.bearer, None);
    }

    #[test]
    fn speech_statuses_map_to_the_typed_errors() {
        let spoken = r#"{"audio_base64":"QUJD","mime_type":"audio/mpeg","duration_s":2}"#;
        assert_eq!(
            speech_outcome(200, spoken),
            SpeechOutcome::Audio(TtsSpeech {
                audio_base64: "QUJD".to_owned(),
                mime_type: "audio/mpeg".to_owned(),
                duration_s: Seconds::new(2),
            })
        );
        for (status, expected) in [
            (401, SpeechError::Unauthenticated),
            (402, SpeechError::Forbidden),
            (403, SpeechError::Forbidden),
            (429, SpeechError::RateLimited),
            (500, SpeechError::Unavailable),
            (503, SpeechError::Unavailable),
            (400, SpeechError::InvalidResponse),
            (413, SpeechError::InvalidResponse),
        ] {
            assert_eq!(
                speech_outcome(status, ""),
                SpeechOutcome::Failed(expected),
                "status {status}"
            );
        }
        assert_eq!(
            speech_outcome(200, "{ not json"),
            SpeechOutcome::Failed(SpeechError::InvalidResponse)
        );
    }

    #[test]
    fn token_statuses_map_to_the_typed_errors() {
        let minted = r#"{"token":"eph-123","expires_at_epoch_s":1700000120,"model":"sazn-live-1"}"#;
        assert_eq!(
            token_outcome(200, minted),
            TokenOutcome::Token(LiveVoiceToken {
                token: "eph-123".to_owned(),
                expires_at_epoch_s: 1_700_000_120,
                model: "sazn-live-1".to_owned(),
            })
        );
        for status in [400, 401, 403, 429, 500, 503] {
            assert_eq!(
                token_outcome(status, ""),
                TokenOutcome::Failed(LiveVoiceError::RequestFailed),
                "status {status}"
            );
        }
        assert_eq!(
            token_outcome(200, "{ not json"),
            TokenOutcome::Failed(LiveVoiceError::RequestFailed)
        );
    }

    #[test]
    fn billing_statuses_map_to_the_typed_errors() {
        assert_eq!(
            checkout_outcome(
                200,
                r#"{"session_id":"cs_1","url":"https://pay.example/cs_1"}"#
            ),
            BillingOutcome::Redirect("https://pay.example/cs_1".to_owned())
        );
        assert_eq!(
            portal_outcome(200, r#"{"url":"https://pay.example/portal"}"#),
            BillingOutcome::Redirect("https://pay.example/portal".to_owned())
        );
        for (status, expected) in [
            (401, BillingError::Unauthenticated),
            (429, BillingError::Unavailable),
            (503, BillingError::Unavailable),
            (404, BillingError::InvalidResponse),
            (400, BillingError::InvalidResponse),
        ] {
            assert_eq!(
                checkout_outcome(status, ""),
                BillingOutcome::Failed(expected),
                "checkout {status}"
            );
            assert_eq!(
                portal_outcome(status, ""),
                BillingOutcome::Failed(expected),
                "portal {status}"
            );
        }
        assert_eq!(
            checkout_outcome(200, "{ not json"),
            BillingOutcome::Failed(BillingError::InvalidResponse)
        );
        assert_eq!(
            portal_outcome(200, "{ not json"),
            BillingOutcome::Failed(BillingError::InvalidResponse)
        );
    }

    #[test]
    fn cook_session_requests_match_the_server_routes() {
        let steps = vec![Step {
            text: "Cuece".into(),
            timer: Some(Seconds::new(300)),
            temperature: None,
        }];
        let mut session = CookSession::start(RecipeId(7), "Sopa".into(), 4, &steps, 3, 1_000);
        // Without a server recipe reference nothing is mirrored: the id
        // spaces have not converged.
        assert_eq!(cook_progress_request(BASE, bearer(), &session), None);

        session.set_recipe_ref(RECIPE_REF);
        session.toggle_checked(1);
        session.toggle_timer(0, 2_000);
        let Some(progress) = cook_progress_request(BASE, bearer(), &session) else {
            return;
        };
        assert_eq!(
            progress.url,
            format!("http://127.0.0.1:3000/api/cook-sessions/{RECIPE_REF}/progress")
        );
        assert_eq!(progress.method, HttpMethod::Put);
        let body = progress.body.as_deref().unwrap_or_default();
        // Integer-only wire (RS-04), with the absolute timer instant.
        assert!(!body.contains('.'), "{body}");
        assert!(body.contains("\"checked_steps\":[1]"), "{body}");
        assert!(body.contains("\"step_index\":0"), "{body}");
        assert!(body.contains("\"ends_at_epoch_s\":2300"), "{body}");
        assert!(body.contains("\"state\":\"running\""), "{body}");

        let Some(feedback) = cook_feedback_request(BASE, bearer(), RECIPE_REF, 450) else {
            return;
        };
        assert_eq!(
            feedback.url,
            format!("http://127.0.0.1:3000/api/cook-sessions/{RECIPE_REF}/feedback")
        );
        assert_eq!(feedback.body.as_deref(), Some("{\"rating_centi\":450}"));
        let complete = cook_complete_request(BASE, bearer(), RECIPE_REF);
        assert_eq!(
            complete.url,
            format!("http://127.0.0.1:3000/api/cook-sessions/{RECIPE_REF}/complete")
        );
        assert_eq!(complete.method, HttpMethod::Post);
        assert_eq!(complete.body, None);
    }

    #[test]
    fn outside_the_browser_cook_sync_sends_nothing() {
        Owner::new().with(|| {
            let transports = HttpTransports::with_base_url(BASE, session());
            // Silent by contract: the local store already holds the session.
            transports.send(crate::cook::store::CookSyncEvent::Feedback {
                recipe_ref: RECIPE_REF.to_owned(),
                rating_centi: 450,
            });
        });
    }

    #[test]
    fn outside_the_browser_calls_answer_with_the_documented_failure() {
        Owner::new().with(|| {
            let transports = HttpTransports::with_base_url(BASE, session());
            assert_eq!(transports.base_url(), BASE);

            let speech = Arc::new(Mutex::new(None));
            let answer = Arc::clone(&speech);
            transports.synthesize(
                TtsRequest {
                    text: "Hola".to_owned(),
                    locale: "es".to_owned(),
                },
                Callback::new(move |outcome| {
                    let mut speech = answer
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *speech = Some(outcome);
                }),
            );
            let speech = speech
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *speech,
                Some(SpeechOutcome::Failed(SpeechError::Unavailable))
            );

            let token = Arc::new(Mutex::new(None));
            let answer = Arc::clone(&token);
            transports.request(
                VoiceSessionRequest {
                    locale: "ca".to_owned(),
                },
                Callback::new(move |outcome| {
                    let mut token = answer
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *token = Some(outcome);
                }),
            );
            let token = token
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *token,
                Some(TokenOutcome::Failed(LiveVoiceError::RequestFailed))
            );

            let billing = Arc::new(Mutex::new(Vec::new()));
            let answers = Arc::clone(&billing);
            let done = Callback::new(move |outcome| {
                let mut billing = answers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                billing.push(outcome);
            });
            transports.checkout(BillingInterval::Monthly, done);
            transports.portal(done);
            let billing = billing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *billing,
                vec![
                    BillingOutcome::Failed(BillingError::Unavailable),
                    BillingOutcome::Failed(BillingError::Unavailable),
                ]
            );
        });
    }
}
