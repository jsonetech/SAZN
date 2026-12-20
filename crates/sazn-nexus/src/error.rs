//! Failure of a sidecar call, mapped from transport and HTTP outcomes.

use crate::transport::TransportError;

/// Failure of a `NexusZT` sidecar call.
///
/// The variants exist so callers can decide: a timeout or 5xx is retryable, a
/// structured 4xx rejection is not unless the sidecar says so, and a malformed
/// response means the sidecar and this client disagree about the contract.
#[derive(Debug, thiserror::Error)]
pub enum NexusError {
    /// The sidecar did not answer in time.
    #[error("the NexusZT sidecar did not answer in time")]
    Timeout,
    /// The sidecar could not be reached.
    #[error("the NexusZT sidecar is unreachable: {0}")]
    Transport(String),
    /// The sidecar returned a 5xx.
    #[error("the NexusZT sidecar failed with HTTP {status}")]
    Upstream {
        /// HTTP status returned.
        status: u16,
    },
    /// The sidecar rejected the receipt with a structured error.
    #[error(
        "the NexusZT sidecar rejected the receipt: {code}: {message} (retryable: {retryable})"
    )]
    Rejected {
        /// Stable machine code.
        code: String,
        /// Human-readable message; never rendered to end users.
        message: String,
        /// Whether retrying the same request can succeed.
        retryable: bool,
    },
    /// The sidecar returned a status outside the contract.
    #[error("the NexusZT sidecar returned unexpected HTTP {status}")]
    UnexpectedStatus {
        /// HTTP status returned.
        status: u16,
    },
    /// The sidecar response did not match the contract.
    #[error("the NexusZT sidecar response is malformed: {0}")]
    MalformedResponse(String),
    /// The request could not be serialized.
    #[error("the receipt request could not be serialized: {0}")]
    Serialization(String),
}

impl From<TransportError> for NexusError {
    fn from(error: TransportError) -> Self {
        match error {
            TransportError::Timeout => Self::Timeout,
            TransportError::Unreachable(detail) => Self::Transport(detail),
        }
    }
}
