//! SAZN corpus extraction crate (F5).
//!
//! The crate is the base of the corpus pipeline: it owns the shared domain
//! types, the canonical (integer-only) JSON hashing used by every attestation
//! payload, the SPDX license matrix, untrusted-content sanitization, PII
//! scrubbing, source adapters and the `sazn-core` bridge that normalizes
//! quantities and units without floats.
//!
//! The module layout mirrors `SAZN-ORCHESTRATOR.md` (repo wins where the
//! document disagrees; see `informe_discrepancias.md` in the corpus output).
#![allow(clippy::module_name_repetitions)] // Domain names repeat their module (SafetyFact, LicenseVerdict); renaming them would desync from the contract.

pub mod adapters;
pub mod canonical;
pub mod core_bridge;
pub mod error;
pub mod hex;
pub mod kinds;
pub mod license;
pub mod normalize;
pub mod pii;
pub mod reader;
pub mod registry;
pub mod safety;
pub mod sanitize;
pub mod stage;
pub mod types;

pub use error::{CorpusError, CorpusResult};
