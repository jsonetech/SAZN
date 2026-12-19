//! Structured recipe model produced by AI capabilities.
//!
//! The model never decides its own confidence. Every field carries the
//! evidence the model quoted and a claimed confidence; this module verifies
//! the evidence against the source with [`sazn_safety::verify_evidence`] and
//! computes the final confidence with [`sazn_safety::ai_confidence`]:
//!
//! - verified evidence clamps the claim into `7000..=8500` (SAFETY.md §3.1),
//! - missing or fabricated evidence caps it at `4000`,
//! - active content or truncation caps it at `4000` as well.
//!
//! The result converts into the same [`ImportedRecipe`] shape R7 returns, so
//! the wire contract does not fork between structured and AI import.

use sazn_core::normalize::normalize;
use sazn_core::num::ConfidenceBp;
use sazn_safety::{ai_confidence, verify_evidence};

use crate::ai::provider::ProviderError;
use crate::ai::schema::{ModelIngredient, ModelRecipe};
use crate::import::text::{clean, MAX_INGREDIENT_CHARS, MAX_STEP_CHARS, MAX_TITLE_CHARS};
use crate::import::{
    ImportSource, ImportWarning, ImportedField, ImportedIngredient, ImportedRecipe,
};

/// Ceiling for an AI value with verified evidence (0.85).
pub const AI_EVIDENCE_MAX_BP: u16 = 8_500;

/// Ceiling for an AI value without verifiable evidence (0.40).
pub const AI_WITHOUT_EVIDENCE_MAX_BP: u16 = 4_000;

/// Why an AI capability failed. Messages never include prompts, model output
/// or provider secrets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AiError {
    /// No AI provider is configured for this deployment.
    #[error("AI is not configured")]
    NotConfigured,
    /// The input exceeds the capability's size cap.
    #[error("AI input exceeds {limit_bytes} bytes")]
    InputTooLarge {
        /// Cap that was exceeded.
        limit_bytes: usize,
    },
    /// The provider did not answer within the documented timeout, retries
    /// included.
    #[error("AI provider timed out")]
    Timeout,
    /// The provider failed in a non-timeout way.
    #[error("AI provider failed: {0}")]
    Provider(#[from] ProviderError),
    /// The model output does not match the strict schema.
    #[error("AI response does not match the strict schema: {reason}")]
    SchemaInvalid {
        /// Content-free explanation (JSON path or field label).
        reason: String,
    },
    /// The call cost more than its per-call budget.
    #[error("AI budget exceeded: {cost_micro_usd} over {limit_micro_usd} microUSD")]
    BudgetExceeded {
        /// Per-call limit.
        limit_micro_usd: u64,
        /// Cost that was charged.
        cost_micro_usd: u64,
    },
    /// The registry has no spec for the requested capability.
    #[error("unknown AI capability")]
    UnknownCapability,
}

impl AiError {
    /// Stable machine-readable code for the API problem document.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "AI_NOT_CONFIGURED",
            Self::InputTooLarge { .. } => "AI_INPUT_TOO_LARGE",
            Self::Timeout => "AI_TIMEOUT",
            Self::Provider(_) => "AI_PROVIDER_ERROR",
            Self::SchemaInvalid { .. } => "AI_SCHEMA_INVALID",
            Self::BudgetExceeded { .. } => "AI_BUDGET_EXCEEDED",
            Self::UnknownCapability => "AI_UNKNOWN_CAPABILITY",
        }
    }
}

/// One scalar field with its evidence and server-computed confidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiField<T> {
    /// Cleaned value.
    pub value: T,
    /// Evidence quoted by the model, if any.
    pub evidence: Option<String>,
    /// Whether that evidence appears literally in the source.
    pub evidence_verified: bool,
    /// Confidence computed by the server, never the raw claim.
    pub confidence: ConfidenceBp,
}

/// One ingredient line with its evidence and server-computed confidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiIngredient {
    /// Cleaned display text.
    pub text: String,
    /// `sazn-core` normalization of `text`, for KKG matching.
    pub normalized: String,
    /// Evidence quoted by the model, if any.
    pub evidence: Option<String>,
    /// Whether that evidence appears literally in the source.
    pub evidence_verified: bool,
    /// Confidence computed by the server, never the raw claim.
    pub confidence: ConfidenceBp,
}

/// Non-fatal observations made while converting a model response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiWarning {
    /// The model returned no ingredients.
    MissingIngredients,
    /// The model returned no steps.
    MissingSteps,
    /// A field cited no evidence.
    WithoutEvidence,
    /// A field cited evidence absent from the source.
    FabricatedEvidence,
    /// A field carried active content or was truncated.
    SuspiciousContent,
}

impl AiWarning {
    /// The corresponding wire warning.
    #[must_use]
    pub const fn as_import_warning(self) -> ImportWarning {
        match self {
            Self::MissingIngredients => ImportWarning::MissingIngredients,
            Self::MissingSteps => ImportWarning::MissingSteps,
            Self::WithoutEvidence => ImportWarning::AiWithoutEvidence,
            Self::FabricatedEvidence => ImportWarning::AiFabricatedEvidence,
            Self::SuspiciousContent => ImportWarning::AiSuspiciousContent,
        }
    }
}

/// A recipe extracted by AI, with per-field evidence and confidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRecipe {
    /// Recipe name.
    pub title: AiField<String>,
    /// Serving count when stated.
    pub servings: Option<AiField<u32>>,
    /// Ingredient lines, in document order.
    pub ingredients: Vec<AiIngredient>,
    /// Instruction steps, in document order.
    pub steps: Vec<AiField<String>>,
    /// Overall confidence: the weakest required field, zero when any is absent.
    pub confidence: ConfidenceBp,
    /// What was missing, unverifiable or suspicious.
    pub warnings: Vec<AiWarning>,
}

impl AiRecipe {
    /// Converts a schema-valid model response into a verified recipe.
    ///
    /// `source` is the untrusted document the model read; it is the ground
    /// truth for evidence verification.
    #[must_use]
    pub fn from_model(model: ModelRecipe, source: &str) -> Self {
        let mut warnings = Vec::new();
        let title = cleaned_field(
            &model.title.value,
            MAX_TITLE_CHARS,
            model.title.evidence,
            model.title.confidence_bp,
            source,
            &mut warnings,
        );
        let servings = model.servings.map(|field| {
            verified_field(
                field.value,
                field.evidence,
                field.confidence_bp,
                source,
                &mut warnings,
            )
        });
        let ingredients = model
            .ingredients
            .into_iter()
            .map(|ingredient| verified_ingredient(ingredient, source, &mut warnings))
            .collect::<Vec<_>>();
        let steps = model
            .steps
            .into_iter()
            .map(|step| {
                cleaned_field(
                    &step.value,
                    MAX_STEP_CHARS,
                    step.evidence,
                    step.confidence_bp,
                    source,
                    &mut warnings,
                )
            })
            .collect::<Vec<_>>();
        if ingredients.is_empty() {
            push_warning(&mut warnings, AiWarning::MissingIngredients);
        }
        if steps.is_empty() {
            push_warning(&mut warnings, AiWarning::MissingSteps);
        }
        let confidence = overall_confidence(&title, servings.as_ref(), &ingredients, &steps);
        Self {
            title,
            servings,
            ingredients,
            steps,
            confidence,
            warnings,
        }
    }

    /// Converts into the R7 wire model, keeping the verified confidences.
    #[must_use]
    pub fn into_imported(self) -> ImportedRecipe {
        ImportedRecipe {
            source: ImportSource::Ai,
            title: ImportedField {
                value: self.title.value,
                confidence: self.title.confidence,
            },
            description: None,
            author: None,
            servings: self.servings.map(|servings| ImportedField {
                value: servings.value,
                confidence: servings.confidence,
            }),
            prep_seconds: None,
            cook_seconds: None,
            total_seconds: None,
            ingredients: self
                .ingredients
                .into_iter()
                .map(|ingredient| ImportedIngredient {
                    text: ingredient.text,
                    normalized: ingredient.normalized,
                    confidence: ingredient.confidence,
                })
                .collect(),
            steps: self
                .steps
                .into_iter()
                .map(|step| ImportedField {
                    value: step.value,
                    confidence: step.confidence,
                })
                .collect(),
            cuisine: None,
            category: None,
            keywords: Vec::new(),
            image_url: None,
            confidence: self.confidence,
            warnings: self
                .warnings
                .into_iter()
                .map(AiWarning::as_import_warning)
                .collect(),
        }
    }
}

/// Cleans a text field and verifies its evidence.
fn cleaned_field(
    raw_value: &str,
    max_chars: usize,
    evidence: Option<String>,
    claimed_bp: u16,
    source: &str,
    warnings: &mut Vec<AiWarning>,
) -> AiField<String> {
    let cleaned = clean(raw_value, max_chars);
    if cleaned.suspicious {
        push_warning(warnings, AiWarning::SuspiciousContent);
    }
    let mut field = verified_field(cleaned.text, evidence, claimed_bp, source, warnings);
    if cleaned.suspicious {
        field.confidence = capped_for_content(field.confidence, true);
    }
    field
}

/// Verifies one non-text field.
fn verified_field<T>(
    raw_value: T,
    evidence: Option<String>,
    claimed_bp: u16,
    source: &str,
    warnings: &mut Vec<AiWarning>,
) -> AiField<T> {
    let evidence_verified = evidence
        .as_deref()
        .is_some_and(|fragment| verify_evidence(source, fragment));
    record_evidence(evidence.as_deref(), evidence_verified, warnings);
    AiField {
        value: raw_value,
        evidence,
        evidence_verified,
        confidence: ai_confidence(claimed_bp, evidence_verified),
    }
}

/// Cleans and verifies one ingredient line.
fn verified_ingredient(
    ingredient: ModelIngredient,
    source: &str,
    warnings: &mut Vec<AiWarning>,
) -> AiIngredient {
    let cleaned = clean(&ingredient.text, MAX_INGREDIENT_CHARS);
    if cleaned.suspicious {
        push_warning(warnings, AiWarning::SuspiciousContent);
    }
    let evidence_verified = ingredient
        .evidence
        .as_deref()
        .is_some_and(|fragment| verify_evidence(source, fragment));
    record_evidence(ingredient.evidence.as_deref(), evidence_verified, warnings);
    let confidence = capped_for_content(
        ai_confidence(ingredient.confidence_bp, evidence_verified),
        cleaned.suspicious,
    );
    AiIngredient {
        normalized: normalize(&cleaned.text),
        text: cleaned.text,
        evidence: ingredient.evidence,
        evidence_verified,
        confidence,
    }
}

/// Records the evidence outcome as a warning when it is not clean.
fn record_evidence(evidence: Option<&str>, verified: bool, warnings: &mut Vec<AiWarning>) {
    match evidence {
        Some(_) if !verified => push_warning(warnings, AiWarning::FabricatedEvidence),
        None => push_warning(warnings, AiWarning::WithoutEvidence),
        Some(_) => {}
    }
}

/// Caps a confidence at the unverified band when the value is suspicious.
fn capped_for_content(confidence: ConfidenceBp, suspicious: bool) -> ConfidenceBp {
    if suspicious {
        confidence.min(ConfidenceBp::new(AI_WITHOUT_EVIDENCE_MAX_BP).unwrap_or(ConfidenceBp::ZERO))
    } else {
        confidence
    }
}

/// Overall confidence: the weakest required field, zero when any is absent.
fn overall_confidence(
    title: &AiField<String>,
    servings: Option<&AiField<u32>>,
    ingredients: &[AiIngredient],
    steps: &[AiField<String>],
) -> ConfidenceBp {
    if title.value.is_empty() || ingredients.is_empty() || steps.is_empty() {
        return ConfidenceBp::ZERO;
    }
    let mut weakest = title.confidence;
    for ingredient in ingredients {
        weakest = weakest.min(ingredient.confidence);
    }
    for step in steps {
        weakest = weakest.min(step.confidence);
    }
    if let Some(servings) = servings {
        weakest = weakest.min(servings.confidence);
    }
    weakest
}

/// Appends `warning` once.
fn push_warning(warnings: &mut Vec<AiWarning>, warning: AiWarning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use sazn_core::num::ConfidenceBp;

    use super::{AiRecipe, AiWarning, AI_WITHOUT_EVIDENCE_MAX_BP};
    use crate::ai::schema::parse_model_recipe;

    const SOURCE: &str =
        "Tortilla de patatas\nIngredientes: 4 huevos, 2 patatas\nPasos: batir y freir.";

    /// Builds a recipe from the inner fields of a model JSON object.
    fn model(fields: &str) -> Result<AiRecipe, Box<dyn Error>> {
        let raw = format!("{{{fields}}}");
        let parsed = parse_model_recipe(&raw)?;
        Ok(AiRecipe::from_model(parsed, SOURCE))
    }

    #[test]
    fn verified_evidence_clamps_into_the_documented_band() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "Tortilla", "evidence": "Tortilla de patatas", "confidence_bp": 5000},
               "ingredients": [{"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 9200}],
               "steps": [{"value": "Batir.", "evidence": "batir", "confidence_bp": 8000}]"#,
        )?;
        // A claim below the band is raised to 7000; a claim above is capped 8500.
        assert_eq!(recipe.title.confidence.value(), 7_000);
        assert_eq!(
            recipe.ingredients.first().map(|i| i.confidence.value()),
            Some(8_500)
        );
        assert_eq!(recipe.confidence.value(), 7_000);
        Ok(())
    }

    #[test]
    fn missing_evidence_caps_confidence_at_4000() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "Tortilla", "evidence": null, "confidence_bp": 9000},
               "ingredients": [{"text": "4 huevos", "evidence": null, "confidence_bp": 9000}],
               "steps": [{"value": "Batir.", "evidence": null, "confidence_bp": 9000}]"#,
        )?;
        assert_eq!(recipe.title.confidence.value(), AI_WITHOUT_EVIDENCE_MAX_BP);
        assert_eq!(
            recipe.ingredients.first().map(|i| i.confidence.value()),
            Some(AI_WITHOUT_EVIDENCE_MAX_BP)
        );
        assert!(recipe.warnings.contains(&AiWarning::WithoutEvidence));
        assert!(!recipe.title.confidence.is_verified());
        Ok(())
    }

    #[test]
    fn fabricated_evidence_is_capped_and_flagged() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "Tortilla", "evidence": "invented fragment", "confidence_bp": 9000},
               "ingredients": [{"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000}],
               "steps": [{"value": "Batir.", "evidence": "batir", "confidence_bp": 8000}]"#,
        )?;
        assert_eq!(recipe.title.confidence.value(), AI_WITHOUT_EVIDENCE_MAX_BP);
        assert!(!recipe.title.evidence_verified);
        assert!(recipe.warnings.contains(&AiWarning::FabricatedEvidence));
        Ok(())
    }

    #[test]
    fn a_recipe_without_required_fields_has_zero_confidence() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "Tortilla", "evidence": "Tortilla", "confidence_bp": 8000},
               "ingredients": [],
               "steps": []"#,
        )?;
        assert_eq!(recipe.confidence, ConfidenceBp::ZERO);
        assert!(recipe.warnings.contains(&AiWarning::MissingIngredients));
        assert!(recipe.warnings.contains(&AiWarning::MissingSteps));
        Ok(())
    }

    #[test]
    fn markup_in_model_output_is_stripped() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "<script>alert(1)</script>Tortilla", "evidence": "Tortilla", "confidence_bp": 8000},
               "ingredients": [{"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000}],
               "steps": [{"value": "Batir.", "evidence": "batir", "confidence_bp": 8000}]"#,
        )?;
        assert_eq!(recipe.title.value, "Tortilla");
        assert!(recipe.warnings.contains(&AiWarning::SuspiciousContent));
        assert!(recipe.title.confidence.value() <= AI_WITHOUT_EVIDENCE_MAX_BP);
        Ok(())
    }

    #[test]
    fn conversion_to_the_wire_model_keeps_confidence_and_source() -> Result<(), Box<dyn Error>> {
        let recipe = model(
            r#""title": {"value": "Tortilla", "evidence": "Tortilla de patatas", "confidence_bp": 8000},
               "ingredients": [{"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000}],
               "steps": [{"value": "Batir.", "evidence": "batir", "confidence_bp": 8000}]"#,
        )?;
        let imported = recipe.into_imported();
        assert_eq!(imported.source, crate::import::ImportSource::Ai);
        assert_eq!(imported.title.confidence.value(), 8_000);
        assert_eq!(imported.confidence.value(), 8_000);
        assert_eq!(imported.ingredients.len(), 1);
        Ok(())
    }
}
