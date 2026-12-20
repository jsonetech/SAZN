//! Authorization policy: what a plan may do and when credits block a call.
//!
//! Safety evaluation is free for everyone, always (RS-09). AI capabilities are
//! metered by the plan's integer limits and by the credit balance. Limit
//! values are development defaults: pricing lives in server configuration,
//! never in the client (BLUEPRINT §8).

use std::collections::BTreeMap;

use sazn_core::num::MicroUsd;
use serde::Serialize;

/// Subscription plan, mirroring the `entitlement_plan` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    /// Free tier.
    Free,
    /// Paid individual tier.
    Plus,
    /// Paid household tier.
    Family,
}

impl Plan {
    /// Database representation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Plus => "plus",
            Self::Family => "family",
        }
    }

    /// Parses the database representation, `None` when unknown.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "free" => Some(Self::Free),
            "plus" => Some(Self::Plus),
            "family" => Some(Self::Family),
            _ => None,
        }
    }
}

/// Integer limits for one plan (shape of BLUEPRINT §8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PlanLimits {
    /// Structured/AI imports per day.
    pub imports_per_day: u32,
    /// Voice minutes per day.
    pub voice_minutes_per_day: u32,
    /// Household members.
    pub family_members: u8,
    /// Circles owned.
    pub circles: u8,
    /// Households per circle.
    pub circle_households: u8,
    /// Cook-alongs per month.
    pub cookalongs_per_month: u8,
    /// Heritage recipes kept.
    pub heritage_recipes: u16,
    /// Result photos per month.
    pub result_photos_per_month: u16,
}

/// Metered capability classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// Import a recipe from URL or text.
    RecipeImport,
    /// Voice interaction.
    Voice,
    /// Generate a dish photo.
    ResultPhoto,
    /// Cook-along session.
    Cookalong,
}

impl Capability {
    /// Stable machine-readable name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RecipeImport => "recipe_import",
            Self::Voice => "voice",
            Self::ResultPhoto => "result_photo",
            Self::Cookalong => "cookalong",
        }
    }
}

/// Metered usage counters, all integers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Imports consumed today.
    pub imports_today: u32,
    /// Voice minutes consumed today.
    pub voice_minutes_today: u32,
    /// Result photos consumed this month.
    pub result_photos_this_month: u16,
    /// Cook-alongs consumed this month.
    pub cookalongs_this_month: u8,
}

/// Why a request was denied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DenialReason {
    /// Machine-readable code surfaced in the problem document.
    pub code: &'static str,
    /// Safe explanation.
    pub detail: String,
}

/// Result of a policy check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    /// The request may proceed.
    Allowed,
    /// The request is refused.
    Denied(DenialReason),
}

/// Plan table plus capability rules.
#[derive(Debug, Clone)]
pub struct PolicyEngine {
    limits: BTreeMap<Plan, PlanLimits>,
}

impl Default for PolicyEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyEngine {
    /// Builds the engine with development-default limits.
    #[must_use]
    pub fn new() -> Self {
        let free = PlanLimits {
            imports_per_day: 5,
            voice_minutes_per_day: 0,
            family_members: 1,
            circles: 0,
            circle_households: 0,
            cookalongs_per_month: 0,
            heritage_recipes: 3,
            result_photos_per_month: 5,
        };
        let plus = PlanLimits {
            imports_per_day: 100,
            voice_minutes_per_day: 60,
            family_members: 5,
            circles: 5,
            circle_households: 10,
            cookalongs_per_month: 20,
            heritage_recipes: 100,
            result_photos_per_month: 100,
        };
        let family = PlanLimits {
            imports_per_day: 200,
            voice_minutes_per_day: 120,
            family_members: 20,
            circles: 20,
            circle_households: 50,
            cookalongs_per_month: 40,
            heritage_recipes: 500,
            result_photos_per_month: 500,
        };
        Self {
            limits: BTreeMap::from([
                (Plan::Free, free),
                (Plan::Plus, plus),
                (Plan::Family, family),
            ]),
        }
    }

    /// Limits for `plan`.
    #[must_use]
    pub fn limits(&self, plan: Plan) -> PlanLimits {
        self.limits.get(&plan).copied().unwrap_or(PlanLimits {
            imports_per_day: 0,
            voice_minutes_per_day: 0,
            family_members: 0,
            circles: 0,
            circle_households: 0,
            cookalongs_per_month: 0,
            heritage_recipes: 0,
            result_photos_per_month: 0,
        })
    }

    /// Safety evaluation is never gated: RS-09 says it is free, always.
    #[must_use]
    pub fn check_safety_evaluate(&self) -> PolicyDecision {
        PolicyDecision::Allowed
    }

    /// Whether a new subscription may be bought for `plan`.
    ///
    /// Only Free accounts may start a checkout: buying a second subscription
    /// on top of an existing one is a support burden, and the billing portal
    /// is the documented way to change or cancel a paid plan.
    #[must_use]
    pub fn check_subscription_purchase(&self, plan: Plan) -> PolicyDecision {
        match plan {
            Plan::Free => PolicyDecision::Allowed,
            Plan::Plus | Plan::Family => PolicyDecision::Denied(DenialReason {
                code: "ALREADY_SUBSCRIBED",
                detail: format!(
                    "plan `{}` already has a subscription; use the billing portal",
                    plan.as_str()
                ),
            }),
        }
    }

    /// Checks plan limits and credits before an AI capability runs.
    #[must_use]
    pub fn check_ai_capability(
        &self,
        plan: Plan,
        capability: Capability,
        usage: Usage,
        credit_balance_micro_usd: u64,
        estimated_cost: MicroUsd,
    ) -> PolicyDecision {
        let limits = self.limits(plan);
        let exhausted = match capability {
            Capability::RecipeImport => usage.imports_today >= limits.imports_per_day,
            Capability::Voice => usage.voice_minutes_today >= limits.voice_minutes_per_day,
            Capability::ResultPhoto => {
                usage.result_photos_this_month >= limits.result_photos_per_month
            }
            Capability::Cookalong => usage.cookalongs_this_month >= limits.cookalongs_per_month,
        };
        if exhausted {
            return PolicyDecision::Denied(DenialReason {
                code: "ENTITLEMENT_REQUIRED",
                detail: format!(
                    "plan `{}` has no remaining `{}` allowance",
                    plan.as_str(),
                    capability.as_str()
                ),
            });
        }
        if credit_balance_micro_usd < estimated_cost.value() {
            return PolicyDecision::Denied(DenialReason {
                code: "CREDITS_EXHAUSTED",
                detail: format!(
                    "need {} microUSD, balance is {} microUSD",
                    estimated_cost.value(),
                    credit_balance_micro_usd
                ),
            });
        }
        PolicyDecision::Allowed
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::MicroUsd;

    use super::{Capability, Plan, PolicyDecision, PolicyEngine, Usage};

    #[test]
    fn safety_is_free_for_every_plan_and_balance() {
        let engine = PolicyEngine::new();
        for plan in [Plan::Free, Plan::Plus, Plan::Family] {
            // The check takes no plan or balance on purpose: nothing can deny it.
            assert_eq!(engine.check_safety_evaluate(), PolicyDecision::Allowed);
            assert!(engine.limits(plan).family_members > 0);
        }
    }

    #[test]
    fn ai_capabilities_require_entitlement() {
        let engine = PolicyEngine::new();
        let free = engine.limits(Plan::Free);
        let usage = Usage {
            imports_today: free.imports_per_day,
            ..Usage::default()
        };
        let decision = engine.check_ai_capability(
            Plan::Free,
            Capability::RecipeImport,
            usage,
            1_000_000,
            MicroUsd::new(1_000),
        );
        assert!(matches!(
            decision,
            PolicyDecision::Denied(reason) if reason.code == "ENTITLEMENT_REQUIRED"
        ));
    }

    #[test]
    fn ai_capabilities_require_credits() {
        let engine = PolicyEngine::new();
        let decision = engine.check_ai_capability(
            Plan::Plus,
            Capability::RecipeImport,
            Usage::default(),
            500,
            MicroUsd::new(1_000),
        );
        assert!(matches!(
            decision,
            PolicyDecision::Denied(reason) if reason.code == "CREDITS_EXHAUSTED"
        ));
    }

    #[test]
    fn ai_capability_allowed_within_limits_and_credits() {
        let engine = PolicyEngine::new();
        let decision = engine.check_ai_capability(
            Plan::Plus,
            Capability::RecipeImport,
            Usage::default(),
            1_000,
            MicroUsd::new(1_000),
        );
        assert_eq!(decision, PolicyDecision::Allowed);
    }

    #[test]
    fn voice_allowance_gates_every_spoken_capability() {
        let engine = PolicyEngine::new();
        // Free has no voice minutes: speech synthesis is denied with it.
        let decision = engine.check_ai_capability(
            Plan::Free,
            Capability::Voice,
            Usage::default(),
            1_000_000,
            MicroUsd::new(500),
        );
        assert!(matches!(
            decision,
            PolicyDecision::Denied(reason) if reason.code == "ENTITLEMENT_REQUIRED"
        ));
        // Plus has minutes and enough credits: allowed.
        let decision = engine.check_ai_capability(
            Plan::Plus,
            Capability::Voice,
            Usage::default(),
            1_000,
            MicroUsd::new(500),
        );
        assert_eq!(decision, PolicyDecision::Allowed);
    }

    #[test]
    fn plans_are_ordered_from_least_to_most() {
        assert!(Plan::Free < Plan::Plus);
        assert!(Plan::Plus < Plan::Family);
        assert_eq!(Plan::parse("family"), Some(Plan::Family));
        assert_eq!(Plan::parse("enterprise"), None);
    }
}
