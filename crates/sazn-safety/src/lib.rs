//! Deterministic food-safety engine, HCS, Sanity and RTS.
//!
//! Server-side only: a verdict must be computed where the client cannot patch it.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
