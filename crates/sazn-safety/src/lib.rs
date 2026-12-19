//! Deterministic food-safety engine, HCS, Sanity and RTS.
//!
//! Server-side only: a verdict must be computed where the client cannot patch
//! it. `sazn-web` and `sazn-client` must never link this crate; the
//! `assert_no_secret_in_client` gate enforces that by transitive closure. The
//! offline client verifies signed verdicts with an embedded public key; it
//! never evaluates safety.
//!
//! # The golden rule
//!
//! A member verdict is never [`SafetyStatus::Safe`] when any ingredient has no
//! canonical id or a confidence below the [`THRESHOLD_BP`] threshold: absent
//! proof means [`SafetyStatus::Unknown`], never `Safe` by default.
//!
//! # Modules
//!
//! - [`confidence`]: source confidence table, evidence verification and sanity
//!   deltas, all in integer basis points.
//! - [`sanity`]: deterministic structural checks of a recipe.
//! - [`hcs`]: household constraint diagnosis (phase 1: conflicts only).
//! - [`engine`]: the per-member verdict computation.
//! - [`verdict`]: the wire contract returned to the owning client.
//! - [`status`]: the closed three-state enum.
//!
//! # Invariants
//!
//! - Integer-only: no `f32`/`f64` anywhere; confidences are `ConfidenceBp`.
//! - No `unsafe`, no `unwrap`/`expect`/`panic!`/`todo!`.
//! - The KKG is the only source of allergen knowledge: an ingredient the
//!   ontology does not know makes the verdict `Unknown`, never allergen-free.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod confidence;
pub mod engine;
pub mod hcs;
pub mod sanity;
pub mod status;
pub mod verdict;

pub use confidence::{
    ai_confidence, apply_sanity, verify_evidence, ConfidenceSource, AI_EVIDENCE_MAX_BP,
    AI_EVIDENCE_MIN_BP, AI_WITHOUT_EVIDENCE_MAX_BP, THRESHOLD_BP,
};
pub use engine::{evaluate, IngredientFact, ENGINE_VERSION};
pub use hcs::{diagnose, HouseholdMember, MemberConstraint, MemberDiagnosis, Severity};
pub use sanity::{
    run_sanity, FieldPath, SanityCode, SanityFinding, SanityIngredient, SanityRecipe,
    SanitySeverity, SanityStep,
};
pub use sazn_kkg::Allergen;
pub use status::SafetyStatus;
pub use verdict::{
    MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode, Verdict,
};
