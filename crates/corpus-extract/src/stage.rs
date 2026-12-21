//! Merging F5 seeds with `sazn-server` session facts into staging inputs.
//!
//! The corpus can prepare facts but it never fabricates a session: the
//! `cook_session_id`, the household, the evaluation timestamp and the fresh
//! constraints come from the server export. `VerifiedCook` is refused unless
//! the export says `fact_source = "sazn-server-db-export"`.

use crate::error::{CorpusError, CorpusResult};
use crate::kinds::ReceiptKind;
use crate::types::{SessionFacts, StageInput, StageSeed};

/// Merges a seed with session facts for a given receipt kind.
///
/// # Errors
///
/// Returns [`CorpusError::InvalidPayload`] when the reference hashes differ,
/// a mandatory field is absent, or a `VerifiedCook` does not come from the
/// server export.
pub fn merge(
    kind: ReceiptKind,
    seed: &StageSeed,
    facts: &SessionFacts,
) -> CorpusResult<StageInput> {
    if seed.recipe_ref_sha256 != facts.recipe_ref_sha256 {
        return Err(CorpusError::InvalidPayload(
            "recipe_ref_sha256 no casa con la sesión".into(),
        ));
    }
    if facts.cook_session_id.trim().is_empty() {
        return Err(CorpusError::MissingField("cook_session_id"));
    }
    match kind {
        ReceiptKind::SafetyEvaluation => Ok(StageInput {
            recipe_ref_sha256: seed.recipe_ref_sha256.clone(),
            cook_session_id: facts.cook_session_id.clone(),
            household_id: Some(facts.household_id.clone()),
            temp_interna_min_c: Some(seed.temp_interna_min_c),
            ccp_results_bitfield: seed.ccp_results_bitfield,
            allergen_flags_bitfield: seed.allergen_flags_bitfield,
            vulnerable_group_flags_bitfield: seed.vulnerable_group_flags_bitfield,
            verdict: seed.verdict,
            evaluated_at_epoch_s: Some(facts.evaluated_at_epoch_s),
            completed_at_epoch_s: facts.completed_at_epoch_s,
            safety_eval_refs_sha256: Vec::new(),
            feedback_rating_centistars: facts.feedback_rating_centistars,
            membership_fresh: true,
            constraints_fresh_hash: facts.constraints_fresh_hash.clone(),
            fact_source: facts.fact_source.clone(),
        }),
        ReceiptKind::VerifiedCook => {
            if facts.fact_source != "sazn-server-db-export" {
                return Err(CorpusError::InvalidPayload(
                    "VerifiedCook solo se prepara desde hechos exportados por sazn-server".into(),
                ));
            }
            let completed = facts
                .completed_at_epoch_s
                .ok_or(CorpusError::MissingField("completed_at_epoch_s"))?;
            let rating = facts
                .feedback_rating_centistars
                .ok_or(CorpusError::MissingField("feedback_rating_centistars"))?;
            if !(0..=500).contains(&rating) {
                return Err(CorpusError::InvalidPayload("rating fuera de rango".into()));
            }
            Ok(StageInput {
                recipe_ref_sha256: seed.recipe_ref_sha256.clone(),
                cook_session_id: facts.cook_session_id.clone(),
                household_id: None,
                temp_interna_min_c: None,
                ccp_results_bitfield: 0,
                allergen_flags_bitfield: 0,
                vulnerable_group_flags_bitfield: 0,
                verdict: seed.verdict,
                evaluated_at_epoch_s: None,
                completed_at_epoch_s: Some(completed),
                safety_eval_refs_sha256: Vec::new(),
                feedback_rating_centistars: Some(rating),
                membership_fresh: true,
                constraints_fresh_hash: facts.constraints_fresh_hash.clone(),
                fact_source: facts.fact_source.clone(),
            })
        }
        _ => Err(CorpusError::InvalidPayload(
            "los kinds privados 100-106 requieren esquema dedicado".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::merge;
    use crate::kinds::ReceiptKind;
    use crate::types::{SafetyVerdict, SessionFacts, StageSeed};

    fn seed() -> StageSeed {
        StageSeed {
            recipe_ref_sha256: "a".repeat(64),
            temp_interna_min_c: 74,
            ccp_results_bitfield: 3,
            allergen_flags_bitfield: 4,
            vulnerable_group_flags_bitfield: 0,
            verdict: SafetyVerdict::Caution,
        }
    }

    fn facts(fact_source: &str) -> SessionFacts {
        SessionFacts {
            recipe_ref_sha256: "a".repeat(64),
            cook_session_id: "0190f3a0-7c1e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            household_id: "0190f3a0-8d2e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            evaluated_at_epoch_s: 1_798_000_000,
            completed_at_epoch_s: Some(1_798_003_600),
            feedback_rating_centistars: Some(450),
            constraints_fresh_hash: "b".repeat(64),
            fact_source: fact_source.into(),
        }
    }

    #[test]
    fn safety_eval_takes_the_household_from_the_session() {
        let input = merge(ReceiptKind::SafetyEvaluation, &seed(), &facts(""))
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(
            input.household_id.as_deref(),
            Some("0190f3a0-8d2e-7c3a-9d0e-1a2b3c4d5e6f")
        );
        assert_eq!(input.temp_interna_min_c, Some(74));
    }

    #[test]
    fn verified_cook_requires_the_server_export() {
        assert!(merge(ReceiptKind::VerifiedCook, &seed(), &facts("demo")).is_err());
        assert!(merge(
            ReceiptKind::VerifiedCook,
            &seed(),
            &facts("sazn-server-db-export")
        )
        .is_ok());
    }

    #[test]
    fn mismatched_reference_is_rejected() {
        let mut f = facts("");
        f.recipe_ref_sha256 = "c".repeat(64);
        assert!(merge(ReceiptKind::SafetyEvaluation, &seed(), &f).is_err());
    }
}
