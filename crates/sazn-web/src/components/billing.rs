//! Plus checkout and portal actions (BLUEPRINT §8, R17).
//!
//! The client only asks the server to start a purchase and follows the URL it
//! returns: it never decides a plan, never knows a price and never touches a
//! payment credential. Every action is behind [`AuthGate`], and Cook Mode
//! never renders this module (RS-24).
//!
//! The HTTP transport of [`BillingClient`] is not implemented in this crate
//! (no wasm HTTP client in the workspace): the trait is the seam a hydrate
//! transport plugs into, and [`FakeBillingClient`] is the only implementation
//! shipped here.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use leptos::prelude::*;
use sazn_proto::billing::CheckoutRequest;

use crate::components::auth::AuthGate;
use crate::i18n::tr;

/// Billing interval the cook can choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BillingInterval {
    /// Month-to-month subscription.
    #[default]
    Monthly,
    /// Yearly subscription.
    Yearly,
}

impl BillingInterval {
    /// Every interval, in display order.
    pub const ALL: [Self; 2] = [Self::Monthly, Self::Yearly];

    /// Wire code expected by the server (`monthly`/`yearly`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    /// i18n key of the checkout label. It never names a price: prices live in
    /// server configuration (BLUEPRINT §8.3).
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Monthly => "plus.checkout_monthly",
            Self::Yearly => "plus.checkout_yearly",
        }
    }

    /// Checkout request for this interval.
    #[must_use]
    pub fn request(self) -> CheckoutRequest {
        CheckoutRequest {
            interval: self.code().to_owned(),
        }
    }
}

/// Why a billing hand-off failed.
///
/// Never carries the provider's message, the customer id or the session id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingError {
    /// No session, or the token was rejected.
    Unauthenticated,
    /// Billing or the database is unavailable.
    Unavailable,
    /// The server answered with something unusable.
    InvalidResponse,
}

impl BillingError {
    /// Stable machine-readable code for tests and diagnostics.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unauthenticated => "BILLING_UNAUTHENTICATED",
            Self::Unavailable => "BILLING_UNAVAILABLE",
            Self::InvalidResponse => "BILLING_INVALID_RESPONSE",
        }
    }
}

/// Answer of the server billing endpoints.
#[derive(Clone, PartialEq, Eq)]
pub enum BillingOutcome {
    /// Hosted page the cook visits to finish or manage the subscription.
    Redirect(String),
    /// No page was created.
    Failed(BillingError),
}

impl fmt::Debug for BillingOutcome {
    /// Prints the shape only: the URL is a session hand-off, not log material.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Redirect(_) => f.write_str("Redirect(<redacted>)"),
            Self::Failed(error) => f.debug_tuple("Failed").field(error).finish(),
        }
    }
}

/// Receives the answer of a billing request once it is ready.
pub type BillingCallback = Callback<BillingOutcome>;

/// Starts checkout and portal sessions on the server.
///
/// Implementations must be shareable across tasks. `done` may run after the
/// call returns; the fake answers inline.
pub trait BillingClient: Send + Sync {
    /// Opens a Plus checkout (`POST /api/billing/checkout`).
    fn checkout(&self, interval: BillingInterval, done: BillingCallback);
    /// Opens the billing portal (`POST /api/billing/portal`).
    fn portal(&self, done: BillingCallback);
}

/// Deterministic [`BillingClient`] for tests: records every call and answers
/// with scripted outcomes in order.
#[derive(Default)]
pub struct FakeBillingClient {
    replies: Mutex<VecDeque<BillingOutcome>>,
    checkouts: Mutex<Vec<BillingInterval>>,
    portals: AtomicU32,
}

impl FakeBillingClient {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<BillingOutcome>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            checkouts: Mutex::new(Vec::new()),
            portals: AtomicU32::new(0),
        }
    }

    /// Intervals requested so far, in order.
    #[must_use]
    pub fn checkouts(&self) -> Vec<BillingInterval> {
        let checkouts = self
            .checkouts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        checkouts.clone()
    }

    /// How many portal sessions were requested.
    #[must_use]
    pub fn portals(&self) -> u32 {
        self.portals.load(Ordering::Relaxed)
    }

    /// Pops the next scripted answer, failing loudly when exhausted.
    fn next_reply(&self) -> BillingOutcome {
        let mut replies = self
            .replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        replies
            .pop_front()
            .unwrap_or(BillingOutcome::Failed(BillingError::Unavailable))
    }
}

impl fmt::Debug for FakeBillingClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeBillingClient")
            .field("checkouts", &self.checkouts())
            .field("portals", &self.portals())
            .finish()
    }
}

impl BillingClient for FakeBillingClient {
    fn checkout(&self, interval: BillingInterval, done: BillingCallback) {
        {
            let mut checkouts = self
                .checkouts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            checkouts.push(interval);
        }
        done.run(self.next_reply());
    }

    fn portal(&self, done: BillingCallback) {
        self.portals.fetch_add(1, Ordering::Relaxed);
        done.run(self.next_reply());
    }
}

/// One billing action the buttons can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BillingAction {
    /// Plus checkout for an interval.
    Checkout(BillingInterval),
    /// Manage the existing subscription.
    Portal,
}

/// Plus checkout and portal buttons, gated by the session.
///
/// Without a client (the server render) the buttons are disabled: the client
/// cannot start a purchase it has no transport for, and it never pretends to.
#[component]
pub fn PlusActions(
    /// Billing transport. Provided by the browser wiring, absent on the server.
    #[prop(optional)]
    client: Option<Arc<dyn BillingClient>>,
) -> impl IntoView {
    let outcome = RwSignal::new(None::<BillingOutcome>);
    let disabled = client.is_none();
    let run = Callback::new(move |action: BillingAction| {
        let Some(client) = client.as_ref() else {
            return;
        };
        let done = Callback::new(move |answer: BillingOutcome| outcome.set(Some(answer)));
        match action {
            BillingAction::Checkout(interval) => client.checkout(interval, done),
            BillingAction::Portal => client.portal(done),
        }
    });
    view! {
        <div class="plus-actions" data-testid="plus-actions">
            <AuthGate>
                <div class="plus-actions__row" role="group" aria-label=tr("plus.actions_aria")>
                    {BillingInterval::ALL
                        .into_iter()
                        .map(|interval| {
                            view! {
                                <button
                                    type="button"
                                    class="button button--primary"
                                    disabled=disabled
                                    on:click=move |_| run.run(BillingAction::Checkout(interval))
                                >
                                    {tr(interval.label_key())}
                                </button>
                            }
                        })
                        .collect_view()}
                    <button
                        type="button"
                        class="button"
                        disabled=disabled
                        on:click=move |_| run.run(BillingAction::Portal)
                    >
                        {tr("plus.portal")}
                    </button>
                </div>
                <p class="data-small">{tr("plus.price_note")}</p>
                // Kept in the DOM from the start so assistive tech registers it
                // before its content changes.
                <div class="plus-actions__status" role="status" aria-live="polite">
                    {move || outcome.get().map(|answer| match answer {
                        BillingOutcome::Redirect(url) => view! {
                            <a class="button" href=url>{tr("plus.continue")}</a>
                        }
                        .into_any(),
                        BillingOutcome::Failed(_) => view! {
                            <p class="data-small">{tr("plus.error")}</p>
                        }
                        .into_any(),
                    })}
                </div>
            </AuthGate>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use leptos::prelude::{Callback, Owner};

    use super::{BillingClient, BillingError, BillingInterval, BillingOutcome, FakeBillingClient};

    #[test]
    fn intervals_map_to_the_server_codes_without_prices() {
        assert_eq!(BillingInterval::ALL.len(), 2);
        assert_eq!(BillingInterval::default(), BillingInterval::Monthly);
        for interval in BillingInterval::ALL {
            let request = interval.request();
            assert_eq!(request.interval, interval.code());
            let json = serde_json::to_string(&request).unwrap_or_default();
            assert!(!json.contains("price"), "{json}");
            assert!(!json.contains('.'), "no floats on the wire: {json}");
            assert!(interval.label_key().starts_with("plus."));
        }
    }

    #[test]
    fn the_fake_records_checkouts_and_portals() {
        Owner::new().with(|| {
            let client = FakeBillingClient::new(vec![
                BillingOutcome::Redirect("https://checkout.example/cs_1".to_owned()),
                BillingOutcome::Failed(BillingError::Unavailable),
            ]);
            let answers = Arc::new(Mutex::new(Vec::new()));
            let received = Arc::clone(&answers);
            let done = Callback::new(move |answer: BillingOutcome| {
                let mut answers = received
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                answers.push(answer);
            });
            client.checkout(BillingInterval::Yearly, done);
            client.portal(done);
            assert_eq!(client.checkouts(), vec![BillingInterval::Yearly]);
            assert_eq!(client.portals(), 1);
            let answers = answers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                answers.first(),
                Some(&BillingOutcome::Redirect(
                    "https://checkout.example/cs_1".to_owned()
                ))
            );
            assert_eq!(
                answers.get(1),
                Some(&BillingOutcome::Failed(BillingError::Unavailable))
            );
        });
    }

    #[test]
    fn an_exhausted_script_fails_loudly() {
        Owner::new().with(|| {
            let client = FakeBillingClient::new(Vec::new());
            let answer = Arc::new(Mutex::new(None));
            let received = Arc::clone(&answer);
            let done = Callback::new(move |outcome: BillingOutcome| {
                let mut answer = received
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *answer = Some(outcome);
            });
            client.checkout(BillingInterval::Monthly, done);
            let answer = answer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *answer,
                Some(BillingOutcome::Failed(BillingError::Unavailable))
            );
        });
    }

    #[test]
    fn debug_never_prints_the_redirect_url() {
        let outcome = BillingOutcome::Redirect("https://checkout.example/cs_secret".to_owned());
        let rendered = format!("{outcome:?}");
        assert_eq!(rendered, "Redirect(<redacted>)");
        assert!(!rendered.contains("cs_secret"));
    }

    #[test]
    fn errors_have_distinct_stable_codes() {
        let all = [
            BillingError::Unauthenticated,
            BillingError::Unavailable,
            BillingError::InvalidResponse,
        ];
        let mut codes: Vec<&str> = all.iter().map(|error| error.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|code| code.starts_with("BILLING_")));
    }
}
