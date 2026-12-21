//! Canonical attestation payloads (RFC 8785 domain: strings, booleans and
//! integers only).

use corpus_extract::canonical::{canonical_json, sha256_hex};
use corpus_extract::types::StageInput;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::AttestError;

/// `SafetyEvaluation` payload (kind code 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyEvaluationPayload {
    /// Allergen bitfield.
    pub allergen_flags_bitfield: i64,
    /// CCP bitfield.
    pub ccp_results_bitfield: i64,
    /// Persisted cook session id (anti-replay key).
    pub cook_session_id: String,
    /// Evaluation epoch seconds.
    pub evaluated_at_epoch_s: i64,
    /// Household id.
    pub household_id: String,
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Minimum internal temperature, milli-Celsius.
    pub temp_interna_min_millic: i64,
    /// Payload version.
    pub v: i8,
    /// Verdict code: `0 no_disponible`, `1 SAFE`, `2 CAUTION`, `3 UNSAFE`.
    pub verdict: i8,
    /// Vulnerable-group bitfield.
    pub vulnerable_group_flags_bitfield: i64,
}

/// `VerifiedCook` payload (kind code 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCookPayload {
    /// Completion epoch seconds (derived by the server).
    pub completed_at_epoch_s: i64,
    /// Hash of the fresh constraints.
    pub constraints_fresh_hash: String,
    /// Persisted cook session id (anti-replay key).
    pub cook_session_id: String,
    /// Feedback rating in centi-stars.
    pub feedback_rating_centistars: i64,
    /// Membership freshness.
    pub membership_fresh: bool,
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Payload hashes of the sealed safety evaluations.
    pub safety_eval_refs_sha256: Vec<String>,
    /// Payload version.
    pub v: i8,
}

/// `SubstitutionAttestation` payload (private kind 100-106).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubstitutionAttestationPayload {
    /// Payload version.
    pub v: i8,
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Stable substitution id.
    pub substitution_id: String,
    /// Original ingredient.
    pub original_ingredient: String,
    /// Substitute ingredient.
    pub substitute_ingredient: String,
    /// Households that validated it.
    pub households_count: i64,
    /// Aggregate rating in centi-stars.
    pub rating_centistars: i64,
    /// `households_count >= 2 && rating_centistars >= 400`.
    pub meets_threshold: bool,
}

/// Validates a bare lowercase SHA-256 hex string (64 chars).
///
/// # Errors
///
/// Returns [`AttestError::InvalidPayload`] when the hash is malformed.
pub fn norm_sha256(raw: &str) -> Result<String, AttestError> {
    let value = raw.strip_prefix("sha256:").unwrap_or(raw);
    let valid = value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit());
    if valid {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(AttestError::InvalidPayload(format!(
            "sha256 inválido: {raw}"
        )))
    }
}

/// Builds the `SafetyEvaluation` payload from merged facts.
///
/// # Errors
///
/// Returns [`AttestError::MissingField`] when household or evaluation time is
/// absent and [`AttestError::InvalidPayload`] when a value is out of range.
pub fn build_safety_eval(input: &StageInput) -> Result<SafetyEvaluationPayload, AttestError> {
    let recipe_ref_sha256 = norm_sha256(&input.recipe_ref_sha256)?;
    let household_id = input
        .household_id
        .clone()
        .ok_or(AttestError::MissingField("household_id"))?;
    let temp_c = input
        .temp_interna_min_c
        .ok_or(AttestError::MissingField("temp_interna_min_c"))?;
    if !(-40..=350).contains(&temp_c) {
        return Err(AttestError::InvalidPayload(
            "temp_interna_min_c fuera de rango".into(),
        ));
    }
    let temp_millic = i64::from(temp_c)
        .checked_mul(1_000)
        .ok_or_else(|| AttestError::InvalidPayload("temp_millic overflow".into()))?;
    let evaluated = input
        .evaluated_at_epoch_s
        .ok_or(AttestError::MissingField("evaluated_at_epoch_s"))?;
    Ok(SafetyEvaluationPayload {
        allergen_flags_bitfield: i64::from(input.allergen_flags_bitfield),
        ccp_results_bitfield: i64::from(input.ccp_results_bitfield),
        cook_session_id: input.cook_session_id.clone(),
        evaluated_at_epoch_s: evaluated,
        household_id,
        recipe_ref_sha256,
        temp_interna_min_millic: temp_millic,
        v: 1,
        verdict: i8::try_from(input.verdict.code()).unwrap_or(0),
        vulnerable_group_flags_bitfield: i64::from(input.vulnerable_group_flags_bitfield),
    })
}

/// Builds the `VerifiedCook` payload. Only server-exported facts are accepted.
///
/// # Errors
///
/// Returns [`AttestError::InvalidPayload`] when `fact_source` is not
/// `sazn-server-db-export`, and [`AttestError::MissingField`] when a mandatory
/// fact is absent.
pub fn build_verified_cook(input: &StageInput) -> Result<VerifiedCookPayload, AttestError> {
    if input.fact_source != "sazn-server-db-export" {
        return Err(AttestError::InvalidPayload(
            "VerifiedCook solo se prepara desde hechos exportados por sazn-server (fact_source=sazn-server-db-export)".into(),
        ));
    }
    let recipe_ref_sha256 = norm_sha256(&input.recipe_ref_sha256)?;
    let completed = input
        .completed_at_epoch_s
        .ok_or(AttestError::MissingField("completed_at_epoch_s"))?;
    if input.safety_eval_refs_sha256.is_empty() {
        return Err(AttestError::MissingField("safety_eval_refs_sha256"));
    }
    let refs = input
        .safety_eval_refs_sha256
        .iter()
        .map(|reference| norm_sha256(reference))
        .collect::<Result<Vec<_>, _>>()?;
    let constraints = norm_sha256(&input.constraints_fresh_hash)?;
    let rating = input
        .feedback_rating_centistars
        .ok_or(AttestError::MissingField("feedback_rating_centistars"))?;
    if !(0..=500).contains(&rating) {
        return Err(AttestError::InvalidPayload(
            "feedback_rating_centistars fuera de rango".into(),
        ));
    }
    Ok(VerifiedCookPayload {
        completed_at_epoch_s: completed,
        constraints_fresh_hash: constraints,
        cook_session_id: input.cook_session_id.clone(),
        feedback_rating_centistars: i64::from(rating),
        membership_fresh: input.membership_fresh,
        recipe_ref_sha256,
        safety_eval_refs_sha256: refs,
        v: 1,
    })
}

/// Builds a `SubstitutionAttestation` and computes the threshold.
///
/// # Errors
///
/// Returns [`AttestError::InvalidPayload`] when the recipe reference is bad.
pub fn build_substitution(
    recipe_ref_sha256: &str,
    substitution_id: &str,
    original: &str,
    substitute: &str,
    households_count: i64,
    rating_centistars: i64,
) -> Result<SubstitutionAttestationPayload, AttestError> {
    Ok(SubstitutionAttestationPayload {
        v: 1,
        recipe_ref_sha256: norm_sha256(recipe_ref_sha256)?,
        substitution_id: substitution_id.to_string(),
        original_ingredient: original.to_string(),
        substitute_ingredient: substitute.to_string(),
        households_count,
        rating_centistars,
        meets_threshold: households_count >= 2 && rating_centistars >= 400,
    })
}

/// Serializes a payload canonically and returns `(canonical_json, sha256_hex)`.
///
/// # Errors
///
/// Returns [`AttestError::Json`] when canonicalization fails (a float would).
pub fn canonicalize_and_hash<T: Serialize>(payload: &T) -> Result<(String, String), AttestError> {
    let value: Value = serde_json::to_value(payload)?;
    let canonical = canonical_json(&value)?;
    let hash = sha256_hex(canonical.as_bytes());
    Ok((canonical, hash))
}

#[cfg(test)]
mod tests {
    use corpus_extract::types::{SafetyVerdict, StageInput};

    use super::{build_safety_eval, build_verified_cook, canonicalize_and_hash};

    fn input() -> StageInput {
        StageInput {
            recipe_ref_sha256: "a".repeat(64),
            cook_session_id: "0190f3a0-7c1e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            household_id: Some("0190f3a0-8d2e-7c3a-9d0e-1a2b3c4d5e6f".into()),
            temp_interna_min_c: Some(74),
            ccp_results_bitfield: 3,
            allergen_flags_bitfield: 4,
            vulnerable_group_flags_bitfield: 0,
            verdict: SafetyVerdict::Caution,
            evaluated_at_epoch_s: Some(1_798_000_000),
            completed_at_epoch_s: Some(1_798_003_600),
            safety_eval_refs_sha256: vec!["b".repeat(64)],
            feedback_rating_centistars: Some(450),
            membership_fresh: true,
            constraints_fresh_hash: "c".repeat(64),
            fact_source: "sazn-server-db-export".into(),
        }
    }

    #[test]
    fn safety_payload_is_canonical_and_integer_only() {
        let payload = build_safety_eval(&input()).unwrap_or_else(|_| unreachable!());
        let (canonical, hash) = canonicalize_and_hash(&payload).unwrap_or_else(|_| unreachable!());
        assert!(canonical.starts_with(r#"{"allergen_flags_bitfield":4,"ccp_results_bitfield":3,"#));
        assert_eq!(hash.len(), 64);
        assert!(!canonical.contains('.'));
        assert_eq!(payload.temp_interna_min_millic, 74_000);
        assert_eq!(payload.verdict, 2);
    }

    #[test]
    fn verified_cook_requires_server_export() {
        let mut facts = input();
        facts.fact_source = "demo".into();
        assert!(build_verified_cook(&facts).is_err());
        facts.fact_source = "sazn-server-db-export".into();
        assert!(build_verified_cook(&facts).is_ok());
    }

    #[test]
    fn out_of_range_temperature_is_rejected() {
        let mut facts = input();
        facts.temp_interna_min_c = Some(500);
        assert!(build_safety_eval(&facts).is_err());
    }
}
