//! Strict schema for model output.
//!
//! The model is untrusted: every response is parsed into these types with
//! `deny_unknown_fields`, typed values (a string where an integer belongs is a
//! schema error, not a coercion) and explicit structural caps. Only after this
//! validation does the capability layer verify evidence and assign confidence.

use serde::Deserialize;

use sazn_core::num::ConfidenceBp;

use crate::ai::capability::AiError;
use crate::import::text::{MAX_INGREDIENT_CHARS, MAX_SERVINGS, MAX_STEP_CHARS, MAX_TITLE_CHARS};
use crate::import::{MAX_INGREDIENTS, MAX_STEPS};

/// One scalar field claimed by the model.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelField<T> {
    /// Extracted value.
    pub value: T,
    /// Literal fragment copied from the source, if the model quoted one.
    pub evidence: Option<String>,
    /// Confidence claimed by the model. The server recomputes it.
    pub confidence_bp: u16,
}

/// One ingredient line claimed by the model.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelIngredient {
    /// Ingredient line as written.
    pub text: String,
    /// Literal fragment copied from the source.
    pub evidence: Option<String>,
    /// Confidence claimed by the model. The server recomputes it.
    pub confidence_bp: u16,
}

/// The exact JSON object the model must return.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRecipe {
    /// Recipe name. Required.
    pub title: ModelField<String>,
    /// Ingredient lines, in document order.
    #[serde(default)]
    pub ingredients: Vec<ModelIngredient>,
    /// Instruction steps, in document order.
    #[serde(default)]
    pub steps: Vec<ModelField<String>>,
    /// Serving count when the document states one.
    #[serde(default)]
    pub servings: Option<ModelField<u32>>,
}

/// Parses and validates one raw model response.
///
/// # Errors
///
/// Returns [`AiError::SchemaInvalid`] when the text is not a single strict JSON
/// object matching [`ModelRecipe`], or when a field is over its cap.
pub fn parse_model_recipe(raw: &str) -> Result<ModelRecipe, AiError> {
    let recipe: ModelRecipe =
        serde_json::from_str(raw).map_err(|error| AiError::SchemaInvalid {
            reason: error.to_string(),
        })?;
    recipe.validate()?;
    Ok(recipe)
}

impl ModelRecipe {
    /// Structural checks the type system cannot express.
    fn validate(&self) -> Result<(), AiError> {
        if self.title.value.trim().is_empty() {
            return Err(invalid("title must not be empty"));
        }
        check_chars(&self.title.value, MAX_TITLE_CHARS, "title")?;
        check_field(&self.title)?;
        if self.ingredients.len() > MAX_INGREDIENTS {
            return Err(invalid("too many ingredients"));
        }
        if self.steps.len() > MAX_STEPS {
            return Err(invalid("too many steps"));
        }
        for ingredient in &self.ingredients {
            if ingredient.text.trim().is_empty() {
                return Err(invalid("ingredient text must not be empty"));
            }
            check_chars(&ingredient.text, MAX_INGREDIENT_CHARS, "ingredient")?;
            check_evidence(ingredient.evidence.as_deref(), "ingredient evidence")?;
            check_confidence(ingredient.confidence_bp, "ingredient confidence")?;
        }
        for step in &self.steps {
            check_chars(&step.value, MAX_STEP_CHARS, "step")?;
            check_field(step)?;
        }
        if let Some(servings) = &self.servings {
            if servings.value == 0 || servings.value > MAX_SERVINGS {
                return Err(invalid("servings out of range"));
            }
            check_field(servings)?;
        }
        Ok(())
    }
}

/// Checks a generic model field: caps, evidence length and confidence range.
fn check_field<T>(field: &ModelField<T>) -> Result<(), AiError> {
    check_evidence(field.evidence.as_deref(), "evidence")?;
    check_confidence(field.confidence_bp, "confidence")
}

/// Rejects evidence over the metadata cap.
fn check_evidence(evidence: Option<&str>, label: &str) -> Result<(), AiError> {
    match evidence {
        Some(fragment) => check_chars(fragment, MAX_INGREDIENT_CHARS, label),
        None => Ok(()),
    }
}

/// Rejects a claimed confidence outside `0..=10000`.
fn check_confidence(confidence_bp: u16, label: &str) -> Result<(), AiError> {
    if confidence_bp > ConfidenceBp::MAX {
        return Err(invalid(label));
    }
    Ok(())
}

/// Rejects a string over `max_chars` characters.
fn check_chars(value: &str, max_chars: usize, label: &str) -> Result<(), AiError> {
    if value.chars().count() > max_chars {
        return Err(invalid(label));
    }
    Ok(())
}

/// Builds a schema error with a fixed, content-free reason.
fn invalid(label: &str) -> AiError {
    AiError::SchemaInvalid {
        reason: format!("{label} is invalid"),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_model_recipe, ModelRecipe};
    use crate::ai::capability::AiError;

    const VALID: &str = r#"{
        "title": {"value": "Tortilla", "evidence": "Tortilla de patatas", "confidence_bp": 9000},
        "ingredients": [
            {"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000}
        ],
        "steps": [
            {"value": "Batir.", "evidence": null, "confidence_bp": 5000}
        ],
        "servings": {"value": 4, "evidence": "4 raciones", "confidence_bp": 8000}
    }"#;

    #[test]
    fn a_valid_response_parses() {
        let parsed = parse_model_recipe(VALID);
        assert!(matches!(parsed, Ok(ModelRecipe { .. })));
    }

    #[test]
    fn malformed_json_is_a_schema_error() {
        assert!(matches!(
            parse_model_recipe("{ not json"),
            Err(AiError::SchemaInvalid { .. })
        ));
        assert!(matches!(
            parse_model_recipe("[]"),
            Err(AiError::SchemaInvalid { .. })
        ));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let raw = r#"{
            "title": {"value": "T", "evidence": null, "confidence_bp": 1},
            "tool_call": {"name": "rm"}
        }"#;
        assert!(matches!(
            parse_model_recipe(raw),
            Err(AiError::SchemaInvalid { .. })
        ));
    }

    #[test]
    fn wrong_types_are_rejected_without_coercion() {
        let raw = r#"{
            "title": {"value": 42, "evidence": null, "confidence_bp": "high"}
        }"#;
        assert!(matches!(
            parse_model_recipe(raw),
            Err(AiError::SchemaInvalid { .. })
        ));
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        let too_confident = r#"{
            "title": {"value": "T", "evidence": null, "confidence_bp": 10001}
        }"#;
        assert!(matches!(
            parse_model_recipe(too_confident),
            Err(AiError::SchemaInvalid { .. })
        ));
        let empty_title = r#"{
            "title": {"value": "  ", "evidence": null, "confidence_bp": 100}
        }"#;
        assert!(matches!(
            parse_model_recipe(empty_title),
            Err(AiError::SchemaInvalid { .. })
        ));
        let zero_servings = r#"{
            "title": {"value": "T", "evidence": null, "confidence_bp": 100},
            "servings": {"value": 0, "evidence": null, "confidence_bp": 100}
        }"#;
        assert!(matches!(
            parse_model_recipe(zero_servings),
            Err(AiError::SchemaInvalid { .. })
        ));
    }

    #[test]
    fn oversize_fields_are_rejected() {
        let long = "a".repeat(crate::import::text::MAX_TITLE_CHARS + 1);
        let raw = format!(
            r#"{{"title": {{"value": "{long}", "evidence": null, "confidence_bp": 100}}}}"#
        );
        assert!(matches!(
            parse_model_recipe(&raw),
            Err(AiError::SchemaInvalid { .. })
        ));
    }
}
