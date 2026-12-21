//! Typed pipeline errors with stable machine codes (contract §23.2).

use thiserror::Error;

/// Result alias of the corpus pipeline.
pub type CorpusResult<T> = Result<T, CorpusError>;

/// Stable machine errors of the corpus pipeline.
///
/// Clients branch on `code()`, never on the human text.
#[derive(Debug, Error)]
pub enum CorpusError {
    /// Filesystem failure.
    #[error("E_IO: {0}")]
    Io(#[from] std::io::Error),
    /// JSON (de)serialization failure.
    #[error("E_JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A float reached a canonical payload.
    #[error("E_FLOAT: floats are prohibited in canonical payloads")]
    Float,
    /// A mandatory field is absent.
    #[error("E_MISSING_FIELD: {0}")]
    MissingField(&'static str),
    /// The payload violates its schema.
    #[error("E_INVALID_PAYLOAD: {0}")]
    InvalidPayload(String),
    /// A receipt kind code is unknown or not attestable.
    #[error("E_KIND_UNKNOWN: code {0}")]
    KindUnknown(u32),
    /// The cook session was already attested (anti-replay).
    #[error("E_ALREADY_ATTESTED: cook_session_id already staged for this kind")]
    AlreadyAttested,
    /// `NexusZT` did not seal the receipt (fail-closed).
    #[error("E_RECEIPT_NOT_SEALED: {0}")]
    ReceiptNotSealed(String),
    /// The source has no declared `license_spdx` (contract `RIGHTS_MISSING`).
    #[error("RIGHTS_MISSING: source has no declared license_spdx")]
    RightsMissing,
    /// A source could not be parsed.
    #[error("E_PARSE_FAIL: {0}")]
    Parse(String),
    /// A record violates the canonical schema.
    #[error("E_SCHEMA: {0}")]
    Schema(String),
    /// A KPI cannot be evaluated from the metrics snapshot.
    #[error("E_KPI_NOT_EVALUABLE: {0}")]
    KpiNotEvaluable(String),
    /// Two runs of the same input differ (contract E3).
    #[error("E_NONDETERMINISTIC: {0}")]
    Nondeterministic(String),
}

impl CorpusError {
    /// Stable machine code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "E_IO",
            Self::Json(_) => "E_JSON",
            Self::Float => "E_FLOAT",
            Self::MissingField(_) => "E_MISSING_FIELD",
            Self::InvalidPayload(_) => "E_INVALID_PAYLOAD",
            Self::KindUnknown(_) => "E_KIND_UNKNOWN",
            Self::AlreadyAttested => "E_ALREADY_ATTESTED",
            Self::ReceiptNotSealed(_) => "E_RECEIPT_NOT_SEALED",
            Self::RightsMissing => "RIGHTS_MISSING",
            Self::Parse(_) => "E_PARSE_FAIL",
            Self::Schema(_) => "E_SCHEMA",
            Self::KpiNotEvaluable(_) => "E_KPI_NOT_EVALUABLE",
            Self::Nondeterministic(_) => "E_NONDETERMINISTIC",
        }
    }
}
