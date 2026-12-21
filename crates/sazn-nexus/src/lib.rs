//! SAZN HTTP client for the `NexusZT` trust layer.
//!
//! Integration is an HTTP sidecar plus `nexus-acp` types, never FFI: this
//! crate never links `nexus-gateway` (the `xtask arch` gate enforces it).
//!
//! The receipt endpoint lives in the `NexusZT` process, not in this repository;
//! this crate is the client side of that contract (TRUST.md §4).

#![forbid(unsafe_code)]

pub mod client;
pub mod error;
pub mod transport;

pub use client::{
    ErrorBody, ErrorEnvelope, NexusClient, ReceiptAck, ReceiptRequest, SealedReceipt, RECEIPT_PATH,
};
pub use error::NexusError;
pub use transport::{
    HttpRequest, HttpResponse, ReqwestTransport, Transport, TransportError, TransportFuture,
};
