//! SAZN shared core: quantities, units, scaling and detectors.
//!
//! `no_std + alloc`: one implementation compiles to native and to wasm32.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod detectors;
pub mod error;
pub mod ids;
pub mod normalize;
pub mod num;
mod quant;
pub mod quantity;
pub mod scale;
pub mod units;

pub use error::CoreError;
