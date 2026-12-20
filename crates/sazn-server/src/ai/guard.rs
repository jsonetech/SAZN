//! Guards around every AI call: input caps, timeout, one retry and per-call
//! micro-USD budget accounting.
//!
//! SECURITY.md fixes the policy: fast calls time out at 20 s, reasoning calls
//! at 60 s, and a failed call is retried once. Timeouts and budget limits are
//! enforced here, around the provider, so no capability can forget them.

use std::time::Duration;

use sazn_core::num::MicroUsd;
use tokio::time::timeout;

use crate::ai::capability::AiError;
use crate::ai::provider::{AiProvider, CompletionRequest, CompletionResponse, ProviderError};
use crate::ai::registry::{CapabilitySpec, TimeoutClass};
use crate::config::AiTimeouts;

/// One provider answer after the guard's retry policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedCompletion {
    /// The successful provider response.
    pub response: CompletionResponse,
    /// How many attempts it took (1 when the first call succeeded).
    pub attempts: u8,
}

/// Per-call budget in micro-USD.
///
/// Charges are integer and saturating; a charge above the limit fails with
/// [`AiError::BudgetExceeded`] and is not recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallBudget {
    limit_micro_usd: u64,
    spent_micro_usd: u64,
}

impl CallBudget {
    /// Opens a budget of `limit`.
    #[must_use]
    pub const fn new(limit: MicroUsd) -> Self {
        Self {
            limit_micro_usd: limit.value(),
            spent_micro_usd: 0,
        }
    }

    /// The configured limit.
    #[must_use]
    pub const fn limit(&self) -> MicroUsd {
        MicroUsd::new(self.limit_micro_usd)
    }

    /// What was charged so far.
    #[must_use]
    pub const fn spent(&self) -> MicroUsd {
        MicroUsd::new(self.spent_micro_usd)
    }

    /// Charges `cost` if the total stays within the limit.
    ///
    /// # Errors
    ///
    /// Returns [`AiError::BudgetExceeded`] when the total would exceed the
    /// limit.
    pub fn charge(&mut self, cost: MicroUsd) -> Result<(), AiError> {
        let total = self.spent_micro_usd.saturating_add(cost.value());
        if total > self.limit_micro_usd {
            return Err(AiError::BudgetExceeded {
                limit_micro_usd: self.limit_micro_usd,
                cost_micro_usd: total,
            });
        }
        self.spent_micro_usd = total;
        Ok(())
    }
}

/// Timeout, retry and input-size policy shared by all capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiGuard {
    timeouts: AiTimeouts,
    retries: u8,
}

impl AiGuard {
    /// Builds a guard from the documented configuration.
    #[must_use]
    pub const fn new(timeouts: AiTimeouts, retries: u8) -> Self {
        Self { timeouts, retries }
    }

    /// Retries configured for a failed call.
    #[must_use]
    pub const fn retries(&self) -> u8 {
        self.retries
    }

    /// Timeout in milliseconds for a capability class.
    #[must_use]
    pub const fn timeout_ms(&self, class: TimeoutClass) -> u64 {
        match class {
            TimeoutClass::Fast => self.timeouts.fast_ms,
            TimeoutClass::Reasoning => self.timeouts.reasoning_ms,
        }
    }

    /// Rejects inputs over the capability's cap.
    ///
    /// # Errors
    ///
    /// Returns [`AiError::InputTooLarge`] with the configured cap.
    pub fn check_input_size(&self, spec: &CapabilitySpec, source: &str) -> Result<(), AiError> {
        if source.len() > spec.max_input_bytes {
            return Err(AiError::InputTooLarge {
                limit_bytes: spec.max_input_bytes,
            });
        }
        Ok(())
    }

    /// Runs one completion under the timeout and retry policy.
    ///
    /// Timeouts (elapsed or reported by the provider) map to
    /// [`AiError::Timeout`]; other provider failures keep their type.
    ///
    /// # Errors
    ///
    /// Returns [`AiError::Timeout`] when every attempt times out and
    /// [`AiError::Provider`] for non-retryable or exhausted provider errors.
    pub async fn complete(
        &self,
        provider: &dyn AiProvider,
        spec: &CapabilitySpec,
        request: CompletionRequest,
    ) -> Result<GuardedCompletion, AiError> {
        let limit = Duration::from_millis(self.timeout_ms(spec.timeout_class));
        let mut attempts: u8 = 0;
        loop {
            attempts = attempts.saturating_add(1);
            let outcome = timeout(limit, provider.complete(request.clone())).await;
            match outcome {
                Ok(Ok(response)) => return Ok(GuardedCompletion { response, attempts }),
                Ok(Err(error)) if error.is_retryable() && attempts <= self.retries => {}
                Ok(Err(ProviderError::Timeout)) => return Err(AiError::Timeout),
                Ok(Err(error)) => return Err(AiError::Provider(error)),
                Err(_elapsed) if attempts <= self.retries => {}
                Err(_elapsed) => return Err(AiError::Timeout),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use sazn_core::num::MicroUsd;

    use super::{AiGuard, CallBudget};
    use crate::ai::capability::AiError;
    use crate::ai::provider::{FakeProvider, FakeReply, ProviderError};
    use crate::ai::registry::{CapabilityId, CapabilityRegistry, TimeoutClass};
    use crate::config::AiTimeouts;

    fn guard(retries: u8) -> AiGuard {
        AiGuard::new(AiTimeouts::default(), retries)
    }

    fn request() -> crate::ai::provider::CompletionRequest {
        crate::ai::provider::CompletionRequest {
            capability: CapabilityId::ParseRecipeFromHtml,
            model: "test-model".to_owned(),
            system: "system".to_owned(),
            user: "user".to_owned(),
            max_output_tokens: 16,
            temperature_bp: 2_000,
        }
    }

    #[test]
    fn documented_timeouts_are_used() {
        assert_eq!(guard(1).timeout_ms(TimeoutClass::Fast), 20_000);
        assert_eq!(guard(1).timeout_ms(TimeoutClass::Reasoning), 60_000);
    }

    #[tokio::test]
    async fn a_retryable_error_is_retried_once() -> Result<(), Box<dyn Error>> {
        let fake = FakeProvider::new(vec![
            FakeReply::Error(ProviderError::Unavailable),
            FakeReply::text("second attempt"),
        ]);
        let registry = CapabilityRegistry::builtin();
        let spec = registry.get(CapabilityId::ParseRecipeFromHtml);
        assert!(spec.is_some());
        let Some(spec) = spec else { return Ok(()) };
        let outcome = guard(1).complete(&fake, spec, request()).await?;
        assert_eq!(outcome.attempts, 2);
        assert_eq!(outcome.response.text, "second attempt");
        assert_eq!(fake.requested().len(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn timeouts_exhaust_into_a_typed_error() -> Result<(), Box<dyn Error>> {
        let fake = FakeProvider::new(vec![
            FakeReply::Error(ProviderError::Timeout),
            FakeReply::Error(ProviderError::Timeout),
            FakeReply::text("never reached"),
        ]);
        let registry = CapabilityRegistry::builtin();
        let spec = registry.get(CapabilityId::ParseRecipeFromHtml);
        assert!(spec.is_some());
        let Some(spec) = spec else { return Ok(()) };
        let outcome = guard(1).complete(&fake, spec, request()).await;
        assert_eq!(outcome, Err(AiError::Timeout));
        // Exactly one retry: two attempts, no third.
        assert_eq!(fake.requested().len(), 2);
        assert_eq!(fake.remaining(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn non_retryable_errors_are_not_retried() -> Result<(), Box<dyn Error>> {
        let fake = FakeProvider::new(vec![
            FakeReply::Error(ProviderError::Rejected),
            FakeReply::text("never reached"),
        ]);
        let registry = CapabilityRegistry::builtin();
        let spec = registry.get(CapabilityId::ParseRecipeFromHtml);
        assert!(spec.is_some());
        let Some(spec) = spec else { return Ok(()) };
        let outcome = guard(1).complete(&fake, spec, request()).await;
        assert_eq!(outcome, Err(AiError::Provider(ProviderError::Rejected)));
        assert_eq!(fake.requested().len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn zero_retries_means_one_attempt() -> Result<(), Box<dyn Error>> {
        let fake = FakeProvider::new(vec![
            FakeReply::Error(ProviderError::Unavailable),
            FakeReply::text("never reached"),
        ]);
        let registry = CapabilityRegistry::builtin();
        let spec = registry.get(CapabilityId::ParseRecipeFromHtml);
        assert!(spec.is_some());
        let Some(spec) = spec else { return Ok(()) };
        let outcome = guard(0).complete(&fake, spec, request()).await;
        assert_eq!(outcome, Err(AiError::Provider(ProviderError::Unavailable)));
        assert_eq!(fake.requested().len(), 1);
        Ok(())
    }

    #[test]
    fn input_caps_are_enforced() {
        let registry = CapabilityRegistry::builtin();
        let spec = registry.get(CapabilityId::ParseRecipeFromHtml);
        assert!(spec.is_some());
        let Some(spec) = spec else { return };
        let guard = guard(1);
        let exact = "a".repeat(spec.max_input_bytes);
        assert_eq!(guard.check_input_size(spec, &exact), Ok(()));
        let over = "a".repeat(spec.max_input_bytes.saturating_add(1));
        assert_eq!(
            guard.check_input_size(spec, &over),
            Err(AiError::InputTooLarge {
                limit_bytes: spec.max_input_bytes
            })
        );
    }

    #[test]
    fn budget_charges_integer_micro_usd_and_stops_at_the_limit() {
        let mut budget = CallBudget::new(MicroUsd::new(1_000));
        assert_eq!(budget.charge(MicroUsd::new(400)), Ok(()));
        assert_eq!(budget.charge(MicroUsd::new(600)), Ok(()));
        assert_eq!(budget.spent(), MicroUsd::new(1_000));
        assert_eq!(
            budget.charge(MicroUsd::new(1)),
            Err(AiError::BudgetExceeded {
                limit_micro_usd: 1_000,
                cost_micro_usd: 1_001
            })
        );
        // A rejected charge is not recorded.
        assert_eq!(budget.spent(), MicroUsd::new(1_000));
        assert_eq!(budget.limit(), MicroUsd::new(1_000));
    }
}
