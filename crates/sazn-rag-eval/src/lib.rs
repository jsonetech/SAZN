//! SAZN RAG evaluation (F8/F9): golden sets, BM25 baseline and metrics.
//!
//! Two retrieval modes: the in-memory BM25 baseline over `chunks_rag.jsonl`
//! and the real PostgreSQL hybrid retriever from `corpus-vector`. K14 must be
//! declared with the PostgreSQL mode and a real embedder, never with the hash
//! embedder.

#![allow(clippy::module_name_repetitions)]

pub mod bm25;
pub mod golden;
pub mod metrics;
pub mod regions;

pub use bm25::{load_docs, tokenize, Bm25, Doc, Hit, Retriever};
pub use golden::{load_golden, validate_golden, GoldenQuery, GoldenValidation, INTENTS};
pub use metrics::{passes, score, Aggregate, EvalOutput, PerQuery};
pub use regions::{generation_report, golden_full, profile_for, PER_REGION, QUOTAS};
