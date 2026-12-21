//! SAZN corpus attestation (F8).
//!
//! Builds integer-only canonical payloads for `SafetyEvaluation` (kind 1),
//! `VerifiedCook` (kind 6) and `SubstitutionAttestation` (private 100-106),
//! stages them with anti-replay semantics and optionally seals them through
//! `POST /v1/acp/receipt` of `NexusZT` (fail-closed).

#![allow(clippy::module_name_repetitions)]

pub mod payload;
pub mod pipeline;
pub mod sealer;
pub mod store;

pub use payload::{
    build_safety_eval, build_substitution, build_verified_cook, canonicalize_and_hash,
    SafetyEvaluationPayload, SubstitutionAttestationPayload, VerifiedCookPayload,
};
pub use pipeline::{execute, AttestReport, PostConfig};
pub use sealer::{post_receipt, verify_ed25519, SealError, SealResponse, SealerConfig};
pub use store::{AttestError, AttestationStore, StagedAttestation, StoreStats};
