//! SAZN client: local state, `IndexedDB` persistence and sync queue (WASM).
//!
//! The offline client verifies signed verdicts. It never evaluates safety.
#![forbid(unsafe_code)]

pub mod config;
pub mod store;
pub mod verdict;
