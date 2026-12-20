//! Capability registry: per-capability model, prompt and version metadata.
//!
//! Every AI capability is described here exactly once: which model it uses,
//! which prompt version produced the system instructions, which timeout class
//! it belongs to (fast 20 s / reasoning 60 s), how large its input may be and
//! how much a call may cost. The registry is the single source of truth the
//! service consumes; handlers and evals never hardcode a model name.

use std::collections::BTreeMap;

use sazn_core::num::MicroUsd;

use crate::ai::prompt;
use crate::ai::provider::TokenUsage;
use crate::ssrf::MAX_BODY_BYTES;

/// Version of the builtin registry. Mirrors
/// `AppConfig::prompt_registry_version` (`registry-1.0.0`).
pub const REGISTRY_VERSION: &str = "registry-1.0.0";

/// Model id for fast extraction capabilities.
pub const FAST_MODEL: &str = "sazn-extract-fast-1";

/// Model id for reasoning capabilities.
pub const REASONING_MODEL: &str = "sazn-extract-reasoning-1";

/// Largest plain-text input sent to the AI, in bytes.
///
/// A pasted recipe is small; the cap bounds both the prompt cost and the
/// injection surface. HTML reuses the fetcher's [`MAX_BODY_BYTES`].
pub const MAX_TEXT_INPUT_BYTES: usize = 256 * 1024;

/// One AI capability the server exposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityId {
    /// Parse a recipe from raw HTML.
    ParseRecipeFromHtml,
    /// Parse a recipe from plain text.
    ParseRecipeFromText,
}

impl CapabilityId {
    /// Every capability, in declaration order.
    pub const ALL: [Self; 2] = [Self::ParseRecipeFromHtml, Self::ParseRecipeFromText];

    /// Stable machine-readable name, used in logs and the registry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ParseRecipeFromHtml => "parse_recipe_from_html",
            Self::ParseRecipeFromText => "parse_recipe_from_text",
        }
    }
}

/// Which documented timeout applies to a capability (SECURITY.md: 20 s fast,
/// 60 s reasoning).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutClass {
    /// Quick extraction from structured markup.
    Fast,
    /// Longer reasoning over free text.
    Reasoning,
}

/// Everything the service needs to run one capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilitySpec {
    /// Capability this spec describes.
    pub id: CapabilityId,
    /// Model id sent to the provider.
    pub model: &'static str,
    /// Version of the prompt in [`Self::system_prompt`], for eval baselines.
    pub prompt_version: &'static str,
    /// Trusted system instructions. Untrusted content never goes here.
    pub system_prompt: &'static str,
    /// Timeout class of the capability.
    pub timeout_class: TimeoutClass,
    /// Maximum input size in bytes.
    pub max_input_bytes: usize,
    /// Maximum tokens the model may generate.
    pub max_output_tokens: u32,
    /// Per-call budget in micro-USD.
    pub max_cost_micro_usd: u64,
    /// Price per thousand input tokens, in micro-USD.
    pub input_micro_usd_per_1k_tokens: u64,
    /// Price per thousand output tokens, in micro-USD.
    pub output_micro_usd_per_1k_tokens: u64,
}

impl CapabilitySpec {
    /// Cost of one call for `usage`, in micro-USD, rounded up.
    ///
    /// Integer arithmetic only (RS-04): prices are micro-USD per 1000 tokens.
    #[must_use]
    pub fn cost(&self, usage: TokenUsage) -> MicroUsd {
        let input =
            u64::from(usage.input_tokens).saturating_mul(self.input_micro_usd_per_1k_tokens);
        let output =
            u64::from(usage.output_tokens).saturating_mul(self.output_micro_usd_per_1k_tokens);
        MicroUsd::new(input.saturating_add(output).div_ceil(1_000))
    }
}

/// All capability specs, keyed by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityRegistry {
    version: &'static str,
    specs: BTreeMap<CapabilityId, CapabilitySpec>,
}

impl CapabilityRegistry {
    /// Builds the registry documented in R9.
    #[must_use]
    pub fn builtin() -> Self {
        let html = CapabilitySpec {
            id: CapabilityId::ParseRecipeFromHtml,
            model: FAST_MODEL,
            prompt_version: "parse-recipe-html-1.0.0",
            system_prompt: prompt::HTML_SYSTEM_PROMPT,
            timeout_class: TimeoutClass::Fast,
            max_input_bytes: MAX_BODY_BYTES,
            max_output_tokens: 2_048,
            max_cost_micro_usd: 5_000,
            input_micro_usd_per_1k_tokens: 250,
            output_micro_usd_per_1k_tokens: 1_000,
        };
        let text = CapabilitySpec {
            id: CapabilityId::ParseRecipeFromText,
            model: REASONING_MODEL,
            prompt_version: "parse-recipe-text-1.0.0",
            system_prompt: prompt::TEXT_SYSTEM_PROMPT,
            timeout_class: TimeoutClass::Reasoning,
            max_input_bytes: MAX_TEXT_INPUT_BYTES,
            max_output_tokens: 2_048,
            max_cost_micro_usd: 5_000,
            input_micro_usd_per_1k_tokens: 250,
            output_micro_usd_per_1k_tokens: 1_000,
        };
        Self::from_specs(REGISTRY_VERSION, [html, text])
    }

    /// Builds a registry from explicit specs. Later duplicates replace earlier
    /// ones, so a test can override one capability without rebuilding all.
    #[must_use]
    pub fn from_specs(
        version: &'static str,
        specs: impl IntoIterator<Item = CapabilitySpec>,
    ) -> Self {
        let specs = specs
            .into_iter()
            .map(|spec| (spec.id, spec))
            .collect::<BTreeMap<_, _>>();
        Self { version, specs }
    }

    /// Registry version, recorded with every eval result.
    #[must_use]
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// Spec for `id`, or `None` when the capability is not registered.
    #[must_use]
    pub fn get(&self, id: CapabilityId) -> Option<&CapabilitySpec> {
        self.specs.get(&id)
    }

    /// Number of registered capabilities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    /// Whether no capability is registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }
}

impl Default for CapabilityRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::MicroUsd;

    use super::{
        CapabilityId, CapabilityRegistry, CapabilitySpec, TimeoutClass, FAST_MODEL,
        REGISTRY_VERSION,
    };
    use crate::ai::provider::TokenUsage;

    #[test]
    fn every_capability_is_registered_with_metadata() {
        let registry = CapabilityRegistry::builtin();
        assert_eq!(registry.version(), REGISTRY_VERSION);
        assert_eq!(registry.len(), CapabilityId::ALL.len());
        for id in CapabilityId::ALL {
            let spec = registry.get(id);
            assert!(spec.is_some(), "{id:?} missing");
            let Some(spec) = spec else { continue };
            assert_eq!(spec.id, id);
            assert_ne!(spec.model, "");
            assert_ne!(spec.prompt_version, "");
            assert_ne!(spec.system_prompt, "");
            assert!(spec.max_input_bytes > 0);
            assert!(spec.max_cost_micro_usd > 0);
        }
    }

    #[test]
    fn timeout_classes_match_the_documented_split() {
        let registry = CapabilityRegistry::builtin();
        assert_eq!(
            registry
                .get(CapabilityId::ParseRecipeFromHtml)
                .map(|spec| spec.timeout_class),
            Some(TimeoutClass::Fast)
        );
        assert_eq!(
            registry
                .get(CapabilityId::ParseRecipeFromText)
                .map(|spec| spec.timeout_class),
            Some(TimeoutClass::Reasoning)
        );
    }

    #[test]
    fn unknown_capability_lookup_is_none() {
        let registry = CapabilityRegistry::from_specs("test", []);
        assert!(registry.is_empty());
        assert_eq!(registry.get(CapabilityId::ParseRecipeFromHtml), None);
    }

    #[test]
    fn cost_is_integer_micro_usd_rounded_up() {
        let spec = CapabilitySpec {
            id: CapabilityId::ParseRecipeFromHtml,
            model: FAST_MODEL,
            prompt_version: "test",
            system_prompt: "test",
            timeout_class: TimeoutClass::Fast,
            max_input_bytes: 1,
            max_output_tokens: 1,
            max_cost_micro_usd: 1,
            input_micro_usd_per_1k_tokens: 250,
            output_micro_usd_per_1k_tokens: 1_000,
        };
        // 1 input token at 250/1k rounds up to 1; 1 output at 1000/1k is 1.
        assert_eq!(
            spec.cost(TokenUsage {
                input_tokens: 1,
                output_tokens: 1
            }),
            MicroUsd::new(2)
        );
        // 1000 input tokens cost exactly 250.
        assert_eq!(
            spec.cost(TokenUsage {
                input_tokens: 1_000,
                output_tokens: 0
            }),
            MicroUsd::new(250)
        );
        assert_eq!(
            spec.cost(TokenUsage {
                input_tokens: 0,
                output_tokens: 0
            }),
            MicroUsd::new(0)
        );
    }
}
