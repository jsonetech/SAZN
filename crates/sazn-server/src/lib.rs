//! SAZN server library: Axum HTTP API, orchestration and policy enforcement.
//!
//! Server-side only. Client crates must never depend on this crate: the
//! architecture gate (`xtask arch`, rule 2) treats it as part of the moat.
#![forbid(unsafe_code)]

pub mod account;
pub mod ai;
pub mod auth;
pub mod billing;
pub mod config;
pub mod constraints;
pub mod cook_sessions;
pub mod credits;
pub mod db;
pub mod error;
pub mod handlers;
pub mod health;
pub mod households;
pub mod import;
pub mod layers;
pub mod policy;
pub mod realtime;
pub mod reviews;
pub mod router;
pub mod safety_evaluation;
pub mod ssrf;
pub mod state;
pub mod tally;
pub mod telemetry;
pub mod tts;
pub mod verified_cook_receipt;
pub mod verified_cooks;
pub mod voice;
