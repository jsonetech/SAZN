//! Stripe billing and the Plus entitlement (BLUEPRINT §7.1 R16, §8).
//!
//! The server is the only place that decides a plan (BLUEPRINT §8.1): the
//! client shows what `/api/entitlements` returns and can never grant Plus by
//! itself. The chain is:
//!
//! 1. Stripe owns the money. Price ids come from server configuration
//!    (`SAZN_STRIPE_PRICE_PLUS_MONTHLY`, ...), never from the client and never
//!    from this repository: what Plus costs is a product decision.
//! 2. A checkout or portal request goes through [`StripeClient`] (fake in
//!    tests, HTTP against `https://api.stripe.com` in production).
//! 3. Signed webhooks keep the local state in sync. Every event id is stored
//!    so a replay is a no-op.
//! 4. `users.entitlement_plan` is recomputed from the stored subscriptions:
//!    an active subscription whose price is a configured Plus price grants
//!    Plus, anything else grants Free. Amounts never enter the decision.
//!
//! Billing is optional: without `SAZN_STRIPE_*` configuration the endpoints
//! answer `503` and the rest of the product is unaffected.

pub mod provider;
pub mod store;
pub mod webhook;

use std::sync::Arc;

use sqlx::PgConnection;

use crate::config::{AppConfig, Redacted};
use crate::policy::Plan;
use provider::{
    BillingError, CheckoutSession, CheckoutSessionRequest, HttpStripeClient, PortalSession,
    PortalSessionRequest, StripeClient, StripeCustomer, StripeSubscription,
};

/// Normalized subscription state stored in `stripe_subscriptions.state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubscriptionState {
    /// No usable subscription (unknown or incomplete status).
    None,
    /// Paying and entitled.
    Active,
    /// Payment failed; the subscription still exists but does not grant Plus.
    PastDue,
    /// Canceled for good.
    Canceled,
}

impl SubscriptionState {
    /// Database representation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Active => "active",
            Self::PastDue => "past_due",
            Self::Canceled => "canceled",
        }
    }

    /// Parses the database representation, `None` when unknown.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "none" => Some(Self::None),
            "active" => Some(Self::Active),
            "past_due" => Some(Self::PastDue),
            "canceled" => Some(Self::Canceled),
            _ => None,
        }
    }

    /// Normalizes a raw Stripe status.
    ///
    /// Only `active` (and its trial period) grants entitlement. `past_due`
    /// and `unpaid` keep the subscription visible without granting Plus;
    /// whether a grace period should is a product decision, so the strict
    /// reading is implemented. Unknown statuses map to [`Self::None`]: an
    /// unrecognized value can never grant anything.
    #[must_use]
    pub fn from_stripe_status(raw: &str) -> Self {
        match raw {
            "active" | "trialing" => Self::Active,
            "past_due" | "unpaid" | "incomplete" | "paused" => Self::PastDue,
            "canceled" | "incomplete_expired" => Self::Canceled,
            _ => Self::None,
        }
    }
}

/// Billing interval of a subscription price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceInterval {
    /// Billed every month.
    Monthly,
    /// Billed every year.
    Yearly,
}

impl PriceInterval {
    /// Parses the client-facing name (`monthly` or `yearly`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "monthly" => Some(Self::Monthly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }

    /// Stable machine-readable name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }
}

/// Configured Stripe price ids. Empty fields are valid: the matching interval
/// then answers `503 BILLING_PRICE_NOT_CONFIGURED` instead of inventing a
/// price.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriceCatalog {
    /// Price id of the monthly Plus plan.
    pub plus_monthly: Option<String>,
    /// Price id of the yearly Plus plan.
    pub plus_yearly: Option<String>,
}

impl PriceCatalog {
    /// Price id for `interval`, when configured.
    #[must_use]
    pub fn price_for(&self, interval: PriceInterval) -> Option<&str> {
        match interval {
            PriceInterval::Monthly => self.plus_monthly.as_deref(),
            PriceInterval::Yearly => self.plus_yearly.as_deref(),
        }
    }

    /// Plan one price id buys, `None` when it is not a configured price.
    #[must_use]
    pub fn plan_for_price(&self, price_id: &str) -> Option<Plan> {
        let matches = |configured: &Option<String>| configured.as_deref() == Some(price_id);
        if matches(&self.plus_monthly) || matches(&self.plus_yearly) {
            Some(Plan::Plus)
        } else {
            None
        }
    }
}

/// One stored subscription as entitlement sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionRow {
    /// Normalized state.
    pub state: SubscriptionState,
    /// Resolved price, if Stripe reported one.
    pub price_id: Option<String>,
    /// End of the paid period, Unix seconds.
    pub current_period_end_epoch_s: Option<i64>,
}

/// Plan granted by one subscription. Entitlement is decided by the state and
/// the resolved price id only: an amount can never promote a plan.
#[must_use]
pub fn plan_for_subscription(
    state: SubscriptionState,
    price_id: Option<&str>,
    catalog: &PriceCatalog,
) -> Plan {
    if state != SubscriptionState::Active {
        return Plan::Free;
    }
    price_id
        .and_then(|id| catalog.plan_for_price(id))
        .unwrap_or(Plan::Free)
}

/// Plan and renewal instant for every stored subscription of one account.
///
/// The highest granted plan wins (a stale canceled row cannot downgrade a
/// live one), and the renewal is the latest period end among the rows that
/// actually grant that plan. A Free account has no renewal.
#[must_use]
pub fn effective_entitlement(
    rows: &[SubscriptionRow],
    catalog: &PriceCatalog,
) -> (Plan, Option<i64>) {
    let mut plan = Plan::Free;
    for row in rows {
        let row_plan = plan_for_subscription(row.state, row.price_id.as_deref(), catalog);
        plan = plan.max(row_plan);
    }
    if plan == Plan::Free {
        return (plan, None);
    }
    let expires = rows
        .iter()
        .filter(|row| plan_for_subscription(row.state, row.price_id.as_deref(), catalog) == plan)
        .filter_map(|row| row.current_period_end_epoch_s)
        .max();
    (plan, expires)
}

/// Non-secret billing settings, all sourced from server configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingSettings {
    /// Configured price ids.
    pub prices: PriceCatalog,
    /// Redirect after a successful checkout.
    pub success_url: String,
    /// Redirect after a canceled checkout.
    pub cancel_url: String,
    /// Redirect back from the billing portal.
    pub portal_return_url: String,
    /// Accepted age of a webhook timestamp, seconds.
    pub webhook_tolerance_s: i64,
}

/// Billing orchestration: one provider behind a trait plus the settings and
/// the webhook secret.
///
/// The webhook secret is held as a [`Redacted`] value and only ever leaves
/// this type inside signature verification.
pub struct BillingService {
    client: Arc<dyn StripeClient>,
    settings: BillingSettings,
    webhook_secret: Redacted,
}

impl BillingService {
    /// Builds a service from its parts.
    #[must_use]
    pub fn new(
        client: Arc<dyn StripeClient>,
        settings: BillingSettings,
        webhook_secret: Redacted,
    ) -> Self {
        Self {
            client,
            settings,
            webhook_secret,
        }
    }

    /// Builds the service from configuration, or `None` when Stripe is not
    /// configured: billing is optional and every other feature keeps
    /// working.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError::Unavailable`] when the HTTP client cannot be
    /// built.
    pub fn from_config(config: &AppConfig) -> Result<Option<Self>, BillingError> {
        let Some(stripe) = &config.stripe else {
            return Ok(None);
        };
        let client = HttpStripeClient::new(stripe.secret_key.clone(), config.stripe_timeout_ms)?;
        Ok(Some(Self::new(
            Arc::new(client),
            BillingSettings {
                prices: PriceCatalog {
                    plus_monthly: stripe.price_plus_monthly.clone(),
                    plus_yearly: stripe.price_plus_yearly.clone(),
                },
                success_url: stripe.success_url.clone(),
                cancel_url: stripe.cancel_url.clone(),
                portal_return_url: stripe.portal_return_url.clone(),
                webhook_tolerance_s: i64::try_from(config.stripe_webhook_tolerance_secs)
                    .unwrap_or(webhook::DEFAULT_TOLERANCE_S),
            },
            stripe.webhook_secret.clone(),
        )))
    }

    /// Configured settings.
    #[must_use]
    pub fn settings(&self) -> &BillingSettings {
        &self.settings
    }

    /// Creates one provider customer for `uid`.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError`] when the provider fails.
    pub async fn create_customer(&self, uid: &str) -> Result<StripeCustomer, BillingError> {
        self.client.create_customer(uid.to_owned()).await
    }

    /// Opens one checkout session for a Plus interval.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError::PriceNotConfigured`] when the interval has no
    /// configured price, and [`BillingError`] when the provider fails.
    pub async fn create_checkout(
        &self,
        uid: &str,
        customer_id: &str,
        interval: PriceInterval,
    ) -> Result<CheckoutSession, BillingError> {
        let price_id = self
            .settings
            .prices
            .price_for(interval)
            .ok_or(BillingError::PriceNotConfigured)?;
        self.client
            .create_checkout_session(CheckoutSessionRequest {
                uid: uid.to_owned(),
                customer_id: customer_id.to_owned(),
                price_id: price_id.to_owned(),
                success_url: self.settings.success_url.clone(),
                cancel_url: self.settings.cancel_url.clone(),
            })
            .await
    }

    /// Opens one billing portal session for a customer.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError`] when the provider fails.
    pub async fn create_portal(&self, customer_id: &str) -> Result<PortalSession, BillingError> {
        self.client
            .create_portal_session(PortalSessionRequest {
                customer_id: customer_id.to_owned(),
                return_url: self.settings.portal_return_url.clone(),
            })
            .await
    }

    /// Reads back one subscription from the provider.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError`] when the provider fails.
    pub async fn retrieve_subscription(
        &self,
        subscription_id: &str,
    ) -> Result<StripeSubscription, BillingError> {
        self.client
            .retrieve_subscription(subscription_id.to_owned())
            .await
    }

    /// Verifies one webhook request: signature plus timestamp window.
    ///
    /// # Errors
    ///
    /// Returns [`BillingError::MalformedSignature`],
    /// [`BillingError::ExpiredTimestamp`] or [`BillingError::InvalidSignature`]
    /// as described by [`webhook::verify_signature`].
    pub fn verify_webhook(
        &self,
        header: &str,
        payload: &[u8],
        now_epoch_s: i64,
    ) -> Result<(), BillingError> {
        webhook::verify_signature(
            self.webhook_secret.expose(),
            payload,
            header,
            now_epoch_s,
            self.settings.webhook_tolerance_s,
        )
    }
}

impl std::fmt::Debug for BillingService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BillingService")
            .field("settings", &self.settings)
            .field("webhook_secret", &self.webhook_secret)
            .finish_non_exhaustive()
    }
}

/// Applies one subscription object to the stored state of its owner and
/// recomputes the entitlement.
///
/// Returns `None` when no account is linked to the customer yet (the event is
/// still recorded by the caller, so Stripe is not asked to retry forever).
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails; the caller's transaction rolls
/// back and Stripe retries.
pub async fn apply_subscription(
    conn: &mut PgConnection,
    subscription: &StripeSubscription,
    catalog: &PriceCatalog,
) -> Result<Option<Plan>, sqlx::Error> {
    let Some(uid) = store::uid_for_customer(&mut *conn, &subscription.customer).await? else {
        tracing::warn!(
            subscription_id = %subscription.id,
            "billing event for an unlinked customer"
        );
        return Ok(None);
    };
    store::upsert_subscription(&mut *conn, &uid, subscription).await?;
    let plan = store::apply_entitlement(&mut *conn, &uid, catalog).await?;
    tracing::info!(
        uid = %uid,
        subscription_id = %subscription.id,
        status = %subscription.status,
        plan = plan.as_str(),
        "billing subscription applied"
    );
    Ok(Some(plan))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sazn_core::num::MicroUsd;

    use super::provider::{
        BillingError, CheckoutSession, FakeStripe, FakeStripeReply, StripeCustomer,
    };
    use super::{
        effective_entitlement, plan_for_subscription, BillingService, BillingSettings,
        PriceCatalog, PriceInterval, SubscriptionRow, SubscriptionState,
    };
    use crate::config::{AppConfig, Redacted};
    use crate::policy::{Capability, Plan, PolicyDecision, PolicyEngine, Usage};

    fn catalog() -> PriceCatalog {
        PriceCatalog {
            plus_monthly: Some("price_plus_monthly".to_owned()),
            plus_yearly: Some("price_plus_yearly".to_owned()),
        }
    }

    fn settings() -> BillingSettings {
        BillingSettings {
            prices: catalog(),
            success_url: "https://sazn.example/plus?ok=1".to_owned(),
            cancel_url: "https://sazn.example/plus?cancel=1".to_owned(),
            portal_return_url: "https://sazn.example/account".to_owned(),
            webhook_tolerance_s: super::webhook::DEFAULT_TOLERANCE_S,
        }
    }

    fn service(replies: Vec<FakeStripeReply>) -> (BillingService, Arc<FakeStripe>) {
        let fake = Arc::new(FakeStripe::new(replies));
        let service = BillingService::new(
            fake.clone(),
            settings(),
            Redacted::new("whsec_test".to_owned()),
        );
        (service, fake)
    }

    #[test]
    fn subscription_states_round_trip_and_normalize_stripe_status() {
        for state in [
            SubscriptionState::None,
            SubscriptionState::Active,
            SubscriptionState::PastDue,
            SubscriptionState::Canceled,
        ] {
            assert_eq!(SubscriptionState::parse(state.as_str()), Some(state));
        }
        assert_eq!(SubscriptionState::parse("trialing"), None);
        assert_eq!(
            SubscriptionState::from_stripe_status("active"),
            SubscriptionState::Active
        );
        assert_eq!(
            SubscriptionState::from_stripe_status("trialing"),
            SubscriptionState::Active
        );
        assert_eq!(
            SubscriptionState::from_stripe_status("past_due"),
            SubscriptionState::PastDue
        );
        assert_eq!(
            SubscriptionState::from_stripe_status("unpaid"),
            SubscriptionState::PastDue
        );
        assert_eq!(
            SubscriptionState::from_stripe_status("canceled"),
            SubscriptionState::Canceled
        );
        assert_eq!(
            SubscriptionState::from_stripe_status("incomplete_expired"),
            SubscriptionState::Canceled
        );
        // Unknown statuses never grant anything.
        assert_eq!(
            SubscriptionState::from_stripe_status("mystery"),
            SubscriptionState::None
        );
        assert_eq!(
            SubscriptionState::from_stripe_status(""),
            SubscriptionState::None
        );
    }

    #[test]
    fn prices_map_to_plans_only_when_configured() {
        let catalog = catalog();
        assert_eq!(
            catalog.price_for(PriceInterval::Monthly),
            Some("price_plus_monthly")
        );
        assert_eq!(
            catalog.price_for(PriceInterval::Yearly),
            Some("price_plus_yearly")
        );
        assert_eq!(
            catalog.plan_for_price("price_plus_monthly"),
            Some(Plan::Plus)
        );
        assert_eq!(
            catalog.plan_for_price("price_plus_yearly"),
            Some(Plan::Plus)
        );
        assert_eq!(catalog.plan_for_price("price_invented"), None);
        // An empty catalog maps nothing: no price is ever invented.
        let empty = PriceCatalog::default();
        assert_eq!(empty.price_for(PriceInterval::Monthly), None);
        assert_eq!(empty.plan_for_price("price_plus_monthly"), None);
        // The client-facing interval names are an allowlist.
        assert_eq!(
            PriceInterval::parse("monthly"),
            Some(PriceInterval::Monthly)
        );
        assert_eq!(PriceInterval::parse("yearly"), Some(PriceInterval::Yearly));
        for bad in ["", "month", "week", "MONTHLY"] {
            assert_eq!(PriceInterval::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_an_active_configured_subscription_grants_plus() {
        let catalog = catalog();
        let cases = [
            (
                SubscriptionState::Active,
                Some("price_plus_monthly"),
                Plan::Plus,
            ),
            (
                SubscriptionState::Active,
                Some("price_plus_yearly"),
                Plan::Plus,
            ),
            (
                SubscriptionState::Active,
                Some("price_invented"),
                Plan::Free,
            ),
            (SubscriptionState::Active, None, Plan::Free),
            (
                SubscriptionState::PastDue,
                Some("price_plus_monthly"),
                Plan::Free,
            ),
            (
                SubscriptionState::Canceled,
                Some("price_plus_monthly"),
                Plan::Free,
            ),
            (
                SubscriptionState::None,
                Some("price_plus_monthly"),
                Plan::Free,
            ),
        ];
        for (state, price, expected) in cases {
            assert_eq!(
                plan_for_subscription(state, price, &catalog),
                expected,
                "{state:?} {price:?}"
            );
        }
    }

    #[test]
    fn effective_entitlement_takes_the_best_row_and_latest_renewal() {
        let rows = [
            SubscriptionRow {
                state: SubscriptionState::Canceled,
                price_id: Some("price_plus_monthly".to_owned()),
                current_period_end_epoch_s: Some(50),
            },
            SubscriptionRow {
                state: SubscriptionState::Active,
                price_id: Some("price_plus_yearly".to_owned()),
                current_period_end_epoch_s: Some(100),
            },
            SubscriptionRow {
                state: SubscriptionState::Active,
                price_id: Some("price_invented".to_owned()),
                current_period_end_epoch_s: Some(200),
            },
        ];
        let (plan, expires) = effective_entitlement(&rows, &catalog());
        assert_eq!(plan, Plan::Plus);
        assert_eq!(expires, Some(100));
        // A canceled-only account falls back to Free with no renewal.
        let canceled = [SubscriptionRow {
            state: SubscriptionState::Canceled,
            price_id: Some("price_plus_monthly".to_owned()),
            current_period_end_epoch_s: Some(50),
        }];
        assert_eq!(
            effective_entitlement(&canceled, &catalog()),
            (Plan::Free, None)
        );
        assert_eq!(effective_entitlement(&[], &catalog()), (Plan::Free, None));
    }

    #[test]
    fn a_derived_plus_plan_unlocks_what_free_cannot() {
        let engine = PolicyEngine::new();
        let price = Some("price_plus_monthly");
        let free = plan_for_subscription(SubscriptionState::Canceled, price, &catalog());
        let plus = plan_for_subscription(SubscriptionState::Active, price, &catalog());
        assert_eq!(free, Plan::Free);
        assert_eq!(plus, Plan::Plus);
        // Voice needs both an allowance and credits: Free is denied, Plus is
        // allowed with the same balance.
        let decide = |plan| {
            engine.check_ai_capability(
                plan,
                Capability::Voice,
                Usage::default(),
                1_000,
                MicroUsd::new(500),
            )
        };
        assert!(
            matches!(decide(free), PolicyDecision::Denied(reason) if reason.code == "ENTITLEMENT_REQUIRED")
        );
        assert_eq!(decide(plus), PolicyDecision::Allowed);
    }

    #[test]
    fn subscriptions_cannot_be_bought_twice() {
        let engine = PolicyEngine::new();
        assert_eq!(
            engine.check_subscription_purchase(Plan::Free),
            PolicyDecision::Allowed
        );
        for plan in [Plan::Plus, Plan::Family] {
            assert!(matches!(
                engine.check_subscription_purchase(plan),
                PolicyDecision::Denied(reason) if reason.code == "ALREADY_SUBSCRIBED"
            ));
        }
    }

    #[tokio::test]
    async fn checkout_uses_the_configured_price_and_never_an_amount() {
        let (service, fake) = service(vec![FakeStripeReply::Checkout(Ok(CheckoutSession {
            id: "cs_test_1".to_owned(),
            url: "https://checkout.stripe.example/cs_test_1".to_owned(),
        }))]);
        let session = service
            .create_checkout("user-1", "cus_1", PriceInterval::Yearly)
            .await;
        assert_eq!(
            session,
            Ok(CheckoutSession {
                id: "cs_test_1".to_owned(),
                url: "https://checkout.stripe.example/cs_test_1".to_owned(),
            })
        );
        let requests = fake.requested_checkouts();
        assert_eq!(requests.len(), 1);
        let Some(request) = requests.first() else {
            return;
        };
        assert_eq!(request.uid, "user-1");
        assert_eq!(request.customer_id, "cus_1");
        assert_eq!(request.price_id, "price_plus_yearly");
        assert_eq!(request.success_url, "https://sazn.example/plus?ok=1");
        assert_eq!(request.cancel_url, "https://sazn.example/plus?cancel=1");
    }

    #[tokio::test]
    async fn checkout_without_a_configured_price_never_reaches_the_provider() {
        let fake = Arc::new(FakeStripe::new(Vec::new()));
        let unconfigured = BillingService::new(
            fake.clone(),
            BillingSettings {
                prices: PriceCatalog::default(),
                ..settings()
            },
            Redacted::new("whsec_test".to_owned()),
        );
        assert_eq!(
            unconfigured
                .create_checkout("user-1", "cus_1", PriceInterval::Monthly)
                .await,
            Err(BillingError::PriceNotConfigured)
        );
        // The provider is never asked to buy a price that does not exist.
        assert_eq!(fake.requested_checkouts(), Vec::new());
    }

    #[tokio::test]
    async fn customer_creation_and_portal_flow_through_the_fake() {
        let (service, fake) = service(vec![
            FakeStripeReply::Customer(Ok(StripeCustomer {
                id: "cus_1".to_owned(),
            })),
            FakeStripeReply::Portal(Ok(super::provider::PortalSession {
                id: "bps_1".to_owned(),
                url: "https://billing.stripe.example/bps_1".to_owned(),
            })),
        ]);
        assert_eq!(
            service.create_customer("user-1").await,
            Ok(StripeCustomer {
                id: "cus_1".to_owned()
            })
        );
        let portal = service.create_portal("cus_1").await;
        assert!(
            matches!(portal, Ok(session) if session.url == "https://billing.stripe.example/bps_1")
        );
        assert_eq!(fake.requested_customers(), vec!["user-1".to_owned()]);
        let portals = fake.requested_portals();
        assert_eq!(portals.len(), 1);
        let Some(request) = portals.first() else {
            return;
        };
        assert_eq!(request.customer_id, "cus_1");
        assert_eq!(request.return_url, "https://sazn.example/account");
    }

    #[tokio::test]
    async fn provider_errors_are_mapped_not_swallowed() {
        let (service, _fake) = service(vec![
            FakeStripeReply::Checkout(Err(BillingError::Timeout)),
            FakeStripeReply::Checkout(Err(BillingError::Rejected)),
        ]);
        assert_eq!(
            service
                .create_checkout("user-1", "cus_1", PriceInterval::Monthly)
                .await,
            Err(BillingError::Timeout)
        );
        assert_eq!(
            service
                .create_checkout("user-1", "cus_1", PriceInterval::Monthly)
                .await,
            Err(BillingError::Rejected)
        );
    }

    #[tokio::test]
    async fn a_mismatched_script_is_an_error_not_a_wrong_answer() {
        // The script holds a customer reply, but checkout is called.
        let (service, _fake) = service(vec![FakeStripeReply::Customer(Ok(StripeCustomer {
            id: "cus_1".to_owned(),
        }))]);
        assert_eq!(
            service
                .create_checkout("user-1", "cus_1", PriceInterval::Monthly)
                .await,
            Err(BillingError::InvalidResponse)
        );
    }

    #[test]
    fn billing_is_disabled_when_not_configured() {
        let config = AppConfig::default();
        assert!(matches!(BillingService::from_config(&config), Ok(None)));
    }

    #[test]
    fn debug_never_prints_the_webhook_secret() {
        let (service, _fake) = service(Vec::new());
        let rendered = format!("{service:?}");
        assert!(rendered.contains("BillingService"));
        assert!(rendered.contains("Redacted"));
        assert!(!rendered.contains("whsec_test"));
    }
}
