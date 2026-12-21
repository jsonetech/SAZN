//! SAZN receipt types and verification.
//!
//! The client must be able to verify a signed verdict offline, so this crate
//! stays minimal and WASM-compilable: it links `nexus-acp` for the canonical
//! JSON, the Ed25519 receipt envelope and the RFC 9162 Merkle primitives, and
//! nothing else.
//!
//! # Trust model
//!
//! A receipt proves *authorship* (the holder of a key signed this attestation)
//! and, together with an inclusion proof and an anchored checkpoint, *log
//! position*. It does not prove that the evaluation was correct, and it does
//! not stop the operator from deleting a bundle (TRUST.md §5.1).
//!
//! # Modules
//!
//! - [`attestation`]: the integer-only attestation payload and its canonical
//!   JSON.
//! - [`kinds`]: the closed registry of receipt kinds.
//! - [`payloads`]: the integer-only attestation payload of every other kind.
//! - [`receipt`]: the ACP receipt carrying it, sign and verify.
//! - [`merkle`]: inclusion proofs tied to a tree head.
//! - [`bundle`]: the self-contained bundle a third party verifies.

#![forbid(unsafe_code)]

pub mod attestation;
pub mod bundle;
pub mod kinds;
pub mod merkle;
pub mod payloads;
pub mod receipt;

#[cfg(test)]
mod test_support;

pub use attestation::{
    household_ref, sha256, AttestError, SafetyAttestation, SafetyTally, HASH_LEN,
};
pub use bundle::{VerdictBundle, VerificationError, VerifiedVerdict};
pub use kinds::{ReceiptKind, UnknownKind};
pub use payloads::{
    CentiStars, ChallengeWinnerAttestation, CollectiveCertificateAttestation, ConfidenceBp,
    CookAlongAttestation, DeletionAttestation, HeritageAttestation, MicroUsd, OpaqueId,
    SubstitutionAttestation, VerifiedCookAttestation, SUBSTITUTION_THRESHOLD_CENTI,
};
// Re-exported so client crates (the offline WASM verifier) do not need a
// direct `nexus-acp` dependency to name the envelope, the key id or the
// signing SPI the receipt helpers already speak.
pub use merkle::{prove, receipt_leaf, InclusionProof, TreeHead};
pub use nexus_acp::{compute_kid, ReceiptSigner, SignError, SignedReceipt, GENESIS_PREV_HASH};
pub use receipt::{
    attestation_from_signed, sign_receipt, verify_signed_receipt, SafetyReceiptPayload,
    SAFETY_EVALUATION_KIND, SIGNATURE_ALG,
};
