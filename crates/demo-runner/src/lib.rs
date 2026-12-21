//! SAZN corpus phase orchestrator (F0-F9).
//!
//! Phases F0-F4 prepare and verify inputs; the F5-F8 pipeline is executed by
//! `pipeline`; F9 lives in `corpus-gapscan`. Every phase writes its evidence
//! file and reports failures instead of hiding them.

#![allow(clippy::module_name_repetitions)]

pub mod f0;
pub mod f1;
pub mod f2;
pub mod f4;
pub mod kpi;
pub mod pipeline;
pub mod qa;
pub mod release;
