//! SAZN corpus RAG chunking (F7).
//!
//! Parent document = recipe; child chunks carry the contract's mandatory
//! hard-filter metadata plus the five-field provenance block. Validation is
//! fail-closed: a chunk with missing metadata or provenance is rejected and
//! counted, never indexed.
//!
//! Embeddings are not computed here: `corpus-vector` embeds the emitted text.

#![allow(clippy::module_name_repetitions)]

pub mod chunker;

pub use chunker::{
    chunk_recipe, est_tokens, flags_from_names, mandatory_missing, provenance_missing, Chunk,
    ChunkKind, MANDATORY, PROVENANCE_FIELDS,
};
