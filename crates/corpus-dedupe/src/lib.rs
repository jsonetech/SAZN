//! SAZN corpus deduplication (F6).
//!
//! Deterministic MinHash/LSH over ingredient and step shingles, SimHash over
//! titles, exact Jaccard confirmation and union-find clustering. Every random
//! choice is a fixed seed: two runs over the same input produce the same
//! assignments (contract E3).

#![allow(clippy::module_name_repetitions)]

pub mod canonical;
pub mod dedupe;
pub mod minhash;
pub mod simhash;

pub use dedupe::{dedupe_recipes, DedupeConfig, DedupeDecision, DedupeReport, DedupeResult};
