//! Wire-format snapshots: the exact JSON a client receives.
//!
//! Every value is fixed (ids, versions, instants): a snapshot holding a random
//! id is a flaky test, so nothing here is generated. Review a changed snapshot
//! as an API change, not as noise.

use sazn_core::num::ConfidenceBp;
use sazn_proto::{MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness};
use sazn_server::error::AppError;
use sazn_server::handlers::SafetyEvaluateResponse;
use sazn_server::verified_cooks::ATTESTATION_NOT_POSSIBLE;
use uuid::Uuid;

/// A valid test confidence.
fn confidence(value: u16) -> ConfidenceBp {
    ConfidenceBp::new(value).unwrap_or(ConfidenceBp::ZERO)
}

/// One member verdict with fixed bytes and instant.
fn evaluation() -> SafetyEvaluation {
    SafetyEvaluation {
        by_member: vec![MemberVerdict {
            member_alias: "Ana".to_owned(),
            member_ref: Some(core::array::from_fn(|index| {
                u8::try_from(index).unwrap_or(0)
            })),
            status: SafetyStatus::Safe,
            confidence_bp: confidence(9_500),
            reasons: Vec::new(),
        }],
        rts: RtsLabel::Verified,
        freshness: VerdictFreshness::Fresh,
        evaluated_at_epoch_s: 1_767_225_600,
        engine_version: "safety-0.1.0".to_owned(),
    }
}

/// The evaluate response, sealed or degraded exactly as the endpoint builds it.
fn response(
    receipt_id_hex: Option<String>,
    receipt_absent_reason: Option<&'static str>,
) -> SafetyEvaluateResponse {
    SafetyEvaluateResponse {
        recipe_id: Uuid::from_u128(0x1234),
        policy: "allowed",
        evaluation: evaluation(),
        knowledge_version: "kkg-1.0.0".to_owned(),
        receipt_id_hex,
        receipt_absent_reason,
    }
}

#[test]
fn sealed_evaluation_response_body() {
    insta::assert_json_snapshot!(response(Some("07".repeat(32)), None));
}

#[test]
fn seal_failed_evaluation_response_body() {
    insta::assert_json_snapshot!(response(None, Some("SEAL_FAILED")));
}

#[test]
fn unsealed_evaluation_response_body() {
    insta::assert_json_snapshot!(response(None, Some("NEXUSZT_NOT_CONFIGURED")));
}

#[test]
fn attestation_refusal_error_envelope() {
    let problem = AppError::Forbidden {
        code: ATTESTATION_NOT_POSSIBLE,
        detail: "the stored recipe cannot fill a safety attestation".to_owned(),
    }
    .problem();
    insta::assert_json_snapshot!(problem);
}
