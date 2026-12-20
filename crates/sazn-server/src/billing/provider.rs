//! Stripe API abstraction: one trait, a deterministic fake and an HTTP
//! client.
//!
//! Billing code depends on [`StripeClient`], never on a concrete transport.
//! Tests use [`FakeStripe`] with scripted replies, so the whole flow is
//! deterministic and offline. The real [`HttpStripeClient`] talks to
//! [`STRIPE_API_BASE`]; its secret key comes from environment configuration,
//! is held as a [`Redacted`] value and is never logged.
//!
//! Every amount that crosses this boundary is an integer number of cents
//! owned by Stripe: SAZN never stores or derives money from floats (RS-04).

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;

use crate::config::Redacted;

/// Documented Stripe API base.
pub const STRIPE_API_BASE: &str = "https://api.stripe.com";
/// Longest provider id accepted from configuration or the wire.
pub const MAX_PROVIDER_ID_LEN: usize = 128;

/// Boxed provider future keeping [`StripeClient`] object-safe.
pub type StripeFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BillingError>> + Send + 'a>>;

/// Stripe operations SAZN needs: manage the customer link, open a checkout,
/// open the billing portal and read back a subscription.
///
/// Implementations must be shareable across tasks and must never log the
/// secret key.
pub trait StripeClient: Send + Sync {
    /// Creates one billing customer for `uid`.
    fn create_customer(&self, uid: String) -> StripeFuture<'_, StripeCustomer>;

    /// Creates one hosted checkout session.
    fn create_checkout_session(
        &self,
        request: CheckoutSessionRequest,
    ) -> StripeFuture<'_, CheckoutSession>;

    /// Creates one billing portal session.
    fn create_portal_session(
        &self,
        request: PortalSessionRequest,
    ) -> StripeFuture<'_, PortalSession>;

    /// Reads the current state of one subscription.
    fn retrieve_subscription(
        &self,
        subscription_id: String,
    ) -> StripeFuture<'_, StripeSubscription>;
}

/// Stripe customer created for one SAZN account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripeCustomer {
    /// Provider customer id (`cus_...`).
    pub id: String,
}

/// Parameters of one checkout session. Prices come from configuration, never
/// from the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutSessionRequest {
    /// Owning account, echoed back by Stripe as `client_reference_id`.
    pub uid: String,
    /// Stripe customer.
    pub customer_id: String,
    /// Configured Stripe price.
    pub price_id: String,
    /// Where Stripe sends the browser after payment.
    pub success_url: String,
    /// Where Stripe sends the browser after cancellation.
    pub cancel_url: String,
}

/// Hosted checkout session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutSession {
    /// Provider session id (`cs_...`).
    pub id: String,
    /// Hosted page to redirect to.
    pub url: String,
}

/// Parameters of one billing portal session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalSessionRequest {
    /// Stripe customer.
    pub customer_id: String,
    /// Where Stripe sends the browser back.
    pub return_url: String,
}

/// Hosted billing portal session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalSession {
    /// Provider session id.
    pub id: String,
    /// Hosted page to redirect to.
    pub url: String,
}

/// Subscription payload as Stripe sends it in the API and in webhook
/// events. Unknown fields are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StripeSubscription {
    /// Provider subscription id (`sub_...`).
    pub id: String,
    /// Stripe customer the subscription bills.
    pub customer: String,
    /// Raw Stripe status (`active`, `past_due`, `canceled`, ...).
    pub status: String,
    /// End of the current period, when the API version exposes it at the
    /// top level.
    #[serde(default)]
    pub current_period_end: Option<i64>,
    /// Whether it ends at the period end instead of renewing.
    #[serde(default)]
    pub cancel_at_period_end: bool,
    /// Subscribed items.
    #[serde(default)]
    pub items: SubscriptionItems,
}

impl StripeSubscription {
    /// Price of the first item, when present.
    #[must_use]
    pub fn price_id(&self) -> Option<&str> {
        self.items.data.first().map(|item| item.price.id.as_str())
    }

    /// End of the current period: the top-level field when present, else the
    /// first item's (newer Stripe API versions moved it there).
    #[must_use]
    pub fn period_end_epoch_s(&self) -> Option<i64> {
        self.current_period_end.or_else(|| {
            self.items
                .data
                .first()
                .and_then(|item| item.current_period_end)
        })
    }
}

/// Items of a subscription.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SubscriptionItems {
    /// One entry per subscribed price.
    #[serde(default)]
    pub data: Vec<SubscriptionItem>,
}

/// One subscribed item.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SubscriptionItem {
    /// Price of this item.
    pub price: SubscriptionPrice,
    /// End of the current period for this item (newer Stripe API versions).
    #[serde(default)]
    pub current_period_end: Option<i64>,
}

/// One Stripe price.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SubscriptionPrice {
    /// Provider price id (`price_...`).
    pub id: String,
}

/// Failures of the billing path. Never carries the secret key, a customer
/// email or a card detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BillingError {
    /// No Stripe configuration exists for this deployment.
    #[error("billing is not configured")]
    NotConfigured,
    /// The provider did not answer in time.
    #[error("billing provider timed out")]
    Timeout,
    /// The provider asked the caller to slow down.
    #[error("billing provider is rate limited")]
    RateLimited,
    /// The provider is unreachable or errored.
    #[error("billing provider is unavailable")]
    Unavailable,
    /// The provider refused the request (bad key or bad payload).
    #[error("billing provider rejected the request")]
    Rejected,
    /// The provider answered with something unparseable or out of bounds.
    #[error("billing provider returned an invalid response")]
    InvalidResponse,
    /// The `Stripe-Signature` header is missing or malformed.
    #[error("webhook signature header is malformed")]
    MalformedSignature,
    /// The webhook signature does not match the payload.
    #[error("webhook signature is invalid")]
    InvalidSignature,
    /// The webhook timestamp is outside the tolerance window.
    #[error("webhook timestamp is outside the tolerance window")]
    ExpiredTimestamp,
    /// The webhook payload is not the event shape we accept.
    #[error("webhook payload is malformed")]
    MalformedEvent,
    /// No Stripe price is configured for the requested interval.
    #[error("no price is configured for this interval")]
    PriceNotConfigured,
    /// The account has no Stripe customer yet.
    #[error("the account has no billing customer")]
    NoCustomer,
}

impl BillingError {
    /// Stable machine-readable code for the problem document.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "BILLING_NOT_CONFIGURED",
            Self::Timeout => "BILLING_TIMEOUT",
            Self::RateLimited => "BILLING_RATE_LIMITED",
            Self::Unavailable => "BILLING_UNAVAILABLE",
            Self::Rejected => "BILLING_REJECTED",
            Self::InvalidResponse => "BILLING_INVALID_RESPONSE",
            Self::MalformedSignature | Self::InvalidSignature => {
                "BILLING_WEBHOOK_INVALID_SIGNATURE"
            }
            Self::ExpiredTimestamp => "BILLING_WEBHOOK_EXPIRED_TIMESTAMP",
            Self::MalformedEvent => "BILLING_WEBHOOK_MALFORMED",
            Self::PriceNotConfigured => "BILLING_PRICE_NOT_CONFIGURED",
            Self::NoCustomer => "BILLING_NO_CUSTOMER",
        }
    }

    /// Whether retrying the same request may succeed.
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Timeout | Self::RateLimited | Self::Unavailable)
    }
}

/// A scripted reply for [`FakeStripe`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeStripeReply {
    /// Answer to `create_customer`.
    Customer(Result<StripeCustomer, BillingError>),
    /// Answer to `create_checkout_session`.
    Checkout(Result<CheckoutSession, BillingError>),
    /// Answer to `create_portal_session`.
    Portal(Result<PortalSession, BillingError>),
    /// Answer to `retrieve_subscription`.
    Subscription(Result<StripeSubscription, BillingError>),
}

/// Deterministic client for tests: pops scripted replies in order and records
/// every request it received.
#[derive(Debug, Default)]
pub struct FakeStripe {
    replies: Mutex<VecDeque<FakeStripeReply>>,
    customers: Mutex<Vec<String>>,
    checkouts: Mutex<Vec<CheckoutSessionRequest>>,
    portals: Mutex<Vec<PortalSessionRequest>>,
    subscriptions: Mutex<Vec<String>>,
}

impl FakeStripe {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<FakeStripeReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            customers: Mutex::new(Vec::new()),
            checkouts: Mutex::new(Vec::new()),
            portals: Mutex::new(Vec::new()),
            subscriptions: Mutex::new(Vec::new()),
        }
    }

    /// Account ids passed to `create_customer`, in order.
    #[must_use]
    pub fn requested_customers(&self) -> Vec<String> {
        self.customers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Checkout requests received, in order.
    #[must_use]
    pub fn requested_checkouts(&self) -> Vec<CheckoutSessionRequest> {
        self.checkouts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Portal requests received, in order.
    #[must_use]
    pub fn requested_portals(&self) -> Vec<PortalSessionRequest> {
        self.portals
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Subscription ids read back, in order.
    #[must_use]
    pub fn requested_subscriptions(&self) -> Vec<String> {
        self.subscriptions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// How many scripted replies are left.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Pops the next reply, checking it answers the operation being called.
    fn next_reply(
        &self,
        expected: fn(&FakeStripeReply) -> bool,
    ) -> Result<FakeStripeReply, BillingError> {
        let reply = self
            .replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front();
        match reply {
            Some(reply) if expected(&reply) => Ok(reply),
            // A mismatched or exhausted script is a test bug, never a silent
            // success or a wrong answer attributed to the wrong call.
            _ => Err(BillingError::InvalidResponse),
        }
    }
}

impl StripeClient for FakeStripe {
    fn create_customer(&self, uid: String) -> StripeFuture<'_, StripeCustomer> {
        Box::pin(async move {
            {
                let mut customers = self
                    .customers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                customers.push(uid);
            }
            match self.next_reply(|reply| matches!(reply, FakeStripeReply::Customer(_)))? {
                FakeStripeReply::Customer(result) => result,
                _ => Err(BillingError::InvalidResponse),
            }
        })
    }

    fn create_checkout_session(
        &self,
        request: CheckoutSessionRequest,
    ) -> StripeFuture<'_, CheckoutSession> {
        Box::pin(async move {
            {
                let mut checkouts = self
                    .checkouts
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                checkouts.push(request);
            }
            match self.next_reply(|reply| matches!(reply, FakeStripeReply::Checkout(_)))? {
                FakeStripeReply::Checkout(result) => result,
                _ => Err(BillingError::InvalidResponse),
            }
        })
    }

    fn create_portal_session(
        &self,
        request: PortalSessionRequest,
    ) -> StripeFuture<'_, PortalSession> {
        Box::pin(async move {
            {
                let mut portals = self
                    .portals
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                portals.push(request);
            }
            match self.next_reply(|reply| matches!(reply, FakeStripeReply::Portal(_)))? {
                FakeStripeReply::Portal(result) => result,
                _ => Err(BillingError::InvalidResponse),
            }
        })
    }

    fn retrieve_subscription(
        &self,
        subscription_id: String,
    ) -> StripeFuture<'_, StripeSubscription> {
        Box::pin(async move {
            {
                let mut subscriptions = self
                    .subscriptions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                subscriptions.push(subscription_id);
            }
            match self.next_reply(|reply| matches!(reply, FakeStripeReply::Subscription(_)))? {
                FakeStripeReply::Subscription(result) => result,
                _ => Err(BillingError::InvalidResponse),
            }
        })
    }
}

/// HTTP client for the Stripe API.
///
/// The secret key lives in a [`Redacted`] wrapper: `Debug` prints
/// `Redacted(<set>)`, and no error path includes it.
pub struct HttpStripeClient {
    client: reqwest::Client,
    secret_key: Redacted,
}

impl std::fmt::Debug for HttpStripeClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpStripeClient")
            .field("api_base", &STRIPE_API_BASE)
            .field("secret_key", &self.secret_key)
            .finish_non_exhaustive()
    }
}

impl HttpStripeClient {
    /// Builds the client with a bounded timeout.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError::Unavailable`] when the TLS client cannot be
    /// constructed.
    pub fn new(secret_key: Redacted, timeout_ms: u64) -> Result<Self, BillingError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms))
            .build()
            .map_err(|_| BillingError::Unavailable)?;
        Ok(Self { client, secret_key })
    }

    /// Absolute URL of one API path.
    #[must_use]
    pub fn endpoint(path: &str) -> String {
        format!("{STRIPE_API_BASE}{path}")
    }

    /// Sends one request, maps transport and status failures and parses the
    /// JSON answer. Error bodies are never surfaced: they can echo payment
    /// details.
    async fn execute<T: serde::de::DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, BillingError> {
        let response = request
            .bearer_auth(self.secret_key.expose())
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    BillingError::Timeout
                } else {
                    BillingError::Unavailable
                }
            })?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(BillingError::RateLimited);
        }
        if status.is_server_error() {
            return Err(BillingError::Unavailable);
        }
        if !status.is_success() {
            return Err(BillingError::Rejected);
        }
        response
            .json()
            .await
            .map_err(|_| BillingError::InvalidResponse)
    }
}

/// Wire answer of `POST /v1/customers`.
#[derive(Debug, Deserialize)]
struct WireCustomer {
    id: String,
}

/// Wire answer of `POST /v1/checkout/sessions`.
#[derive(Debug, Deserialize)]
struct WireCheckoutSession {
    id: String,
    #[serde(default)]
    url: Option<String>,
}

/// Wire answer of `POST /v1/billing_portal/sessions`.
#[derive(Debug, Deserialize)]
struct WirePortalSession {
    id: String,
    url: String,
}

/// Form body for `POST /v1/customers`: only the account id, never an email.
fn customer_form(uid: &str) -> String {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("metadata[uid]", uid);
    form.finish()
}

/// Form body for `POST /v1/checkout/sessions`.
fn checkout_form(request: &CheckoutSessionRequest) -> String {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("mode", "subscription");
    form.append_pair("customer", &request.customer_id);
    form.append_pair("line_items[0][price]", &request.price_id);
    form.append_pair("line_items[0][quantity]", "1");
    form.append_pair("success_url", &request.success_url);
    form.append_pair("cancel_url", &request.cancel_url);
    form.append_pair("client_reference_id", &request.uid);
    form.finish()
}

/// Form body for `POST /v1/billing_portal/sessions`.
fn portal_form(request: &PortalSessionRequest) -> String {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("customer", &request.customer_id);
    form.append_pair("return_url", &request.return_url);
    form.finish()
}

/// Whether `value` has the shape of a Stripe object id. Checked before an id
/// is interpolated into a URL path.
#[must_use]
pub fn is_valid_provider_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PROVIDER_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

impl StripeClient for HttpStripeClient {
    fn create_customer(&self, uid: String) -> StripeFuture<'_, StripeCustomer> {
        Box::pin(async move {
            let request = self
                .client
                .post(Self::endpoint("/v1/customers"))
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(customer_form(&uid));
            let customer: WireCustomer = self.execute(request).await?;
            Ok(StripeCustomer { id: customer.id })
        })
    }

    fn create_checkout_session(
        &self,
        request: CheckoutSessionRequest,
    ) -> StripeFuture<'_, CheckoutSession> {
        Box::pin(async move {
            let form = checkout_form(&request);
            let response = self
                .client
                .post(Self::endpoint("/v1/checkout/sessions"))
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(form);
            let session: WireCheckoutSession = self.execute(response).await?;
            Ok(CheckoutSession {
                id: session.id,
                url: session.url.ok_or(BillingError::InvalidResponse)?,
            })
        })
    }

    fn create_portal_session(
        &self,
        request: PortalSessionRequest,
    ) -> StripeFuture<'_, PortalSession> {
        Box::pin(async move {
            let form = portal_form(&request);
            let response = self
                .client
                .post(Self::endpoint("/v1/billing_portal/sessions"))
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(form);
            let session: WirePortalSession = self.execute(response).await?;
            Ok(PortalSession {
                id: session.id,
                url: session.url,
            })
        })
    }

    fn retrieve_subscription(
        &self,
        subscription_id: String,
    ) -> StripeFuture<'_, StripeSubscription> {
        Box::pin(async move {
            if !is_valid_provider_id(&subscription_id) {
                return Err(BillingError::InvalidResponse);
            }
            let request = self.client.get(Self::endpoint(&format!(
                "/v1/subscriptions/{subscription_id}"
            )));
            self.execute(request).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        checkout_form, customer_form, is_valid_provider_id, portal_form, CheckoutSessionRequest,
        HttpStripeClient, PortalSessionRequest, STRIPE_API_BASE,
    };
    use crate::config::Redacted;

    fn checkout() -> CheckoutSessionRequest {
        CheckoutSessionRequest {
            uid: "user-1".to_owned(),
            customer_id: "cus_123".to_owned(),
            price_id: "price_plus_monthly".to_owned(),
            success_url: "https://sazn.example/plus?ok=1".to_owned(),
            cancel_url: "https://sazn.example/plus?cancel=1".to_owned(),
        }
    }

    #[test]
    fn checkout_form_uses_the_documented_subscription_fields() {
        let form = checkout_form(&checkout());
        for expected in [
            "mode=subscription",
            "customer=cus_123",
            "line_items%5B0%5D%5Bprice%5D=price_plus_monthly",
            "line_items%5B0%5D%5Bquantity%5D=1",
            "client_reference_id=user-1",
            "success_url=https%3A%2F%2Fsazn.example%2Fplus%3Fok%3D1",
            "cancel_url=https%3A%2F%2Fsazn.example%2Fplus%3Fcancel%3D1",
        ] {
            assert!(form.contains(expected), "{expected} missing from {form}");
        }
        // No amount is ever sent: the price id alone decides what is bought.
        assert!(!form.contains("amount"));
    }

    #[test]
    fn customer_and_portal_forms_carry_no_contact_data() {
        assert_eq!(customer_form("user-1"), "metadata%5Buid%5D=user-1");
        let portal = portal_form(&PortalSessionRequest {
            customer_id: "cus_123".to_owned(),
            return_url: "https://sazn.example/account".to_owned(),
        });
        assert!(portal.contains("customer=cus_123"));
        assert!(portal.contains("return_url=https%3A%2F%2Fsazn.example%2Faccount"));
    }

    #[test]
    fn endpoints_are_built_on_the_documented_api_base() {
        assert_eq!(STRIPE_API_BASE, "https://api.stripe.com");
        assert_eq!(
            HttpStripeClient::endpoint("/v1/checkout/sessions"),
            "https://api.stripe.com/v1/checkout/sessions"
        );
    }

    #[test]
    fn provider_ids_are_restricted_before_url_interpolation() {
        for valid in ["cus_123", "sub_ABCdef012", "price_1Mo4xyz"] {
            assert!(is_valid_provider_id(valid), "{valid}");
        }
        for invalid in ["", "sub/../x", "sub 1", "sub?x=1", "sub#fragment"] {
            assert!(!is_valid_provider_id(invalid), "{invalid}");
        }
        let oversized = "a".repeat(super::MAX_PROVIDER_ID_LEN.saturating_add(1));
        assert!(!is_valid_provider_id(&oversized));
    }

    #[test]
    fn http_client_debug_never_prints_the_key() {
        let client = HttpStripeClient::new(Redacted::new("sk_live_super_secret".to_owned()), 1_000);
        assert!(client.is_ok());
        let Ok(client) = client else { return };
        let rendered = format!("{client:?}");
        assert!(!rendered.contains("sk_live_super_secret"));
        assert!(rendered.contains("Redacted"));
        assert!(rendered.contains(STRIPE_API_BASE));
    }
}
