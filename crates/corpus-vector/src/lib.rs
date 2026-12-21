//! SAZN corpus vector index (F7/F8): embeddings and hybrid retrieval.
//!
//! Two embedding backends (deterministic hashing for wiring tests and an
//! OpenAI-compatible HTTP endpoint for real semantics) and a PostgreSQL 16
//! adapter with lexical + dense arms fused by reciprocal rank fusion.

#![allow(clippy::module_name_repetitions)]

pub mod embed;
pub mod pg;

pub use embed::{embed_hash, BoxFuture, Embedder, HashEmbedder, HttpEmbedder};
pub use pg::{
    array_literal, connect, ensure_schema, hybrid_search, index_stats, upsert_chunks,
    upsert_recipe, vector_literal, AsyncRetriever, Filter, Hit, IndexStats, PgHybridRetriever,
    QueryCtx, SchemaMode, RRF_K,
};
