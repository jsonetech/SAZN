//! Closed receipt-kind registry, reused from `sazn-receipt`.
//!
//! The upstream registry is the single source of truth: `SafetyEvaluation`
//! is code 1, `VerifiedCook` is code 6 and SAZN-only kinds live in 100-106.
//! Never renumber a shipped code.

use crate::error::{CorpusError, CorpusResult};

pub use sazn_receipt::ReceiptKind;

/// Parses a kind from a CLI literal (`safety`, `verified`, `1`, `6`,
/// `private:102`, ...).
///
/// # Errors
///
/// Returns [`CorpusError::KindUnknown`] when the code is not registered.
pub fn parse_kind(raw: &str) -> CorpusResult<ReceiptKind> {
    let value = raw.trim().to_ascii_lowercase();
    let code: u32 = match value.as_str() {
        "safety" | "safety-evaluation" | "safety_evaluation" => 1,
        "verified" | "verified-cook" | "verified_cook" => 6,
        other => other
            .strip_prefix("private:")
            .unwrap_or(other)
            .parse()
            .map_err(|_| CorpusError::KindUnknown(0))?,
    };
    ReceiptKind::from_code(code).map_err(|_| CorpusError::KindUnknown(code))
}

/// Whether the kind can cross the `NexusZT` sealing endpoint.
#[must_use]
pub fn is_attestable(kind: ReceiptKind) -> bool {
    matches!(kind.code(), 1 | 6 | 100..=106)
}

#[cfg(test)]
mod tests {
    use super::{is_attestable, parse_kind, ReceiptKind};

    #[test]
    fn parses_documented_literals() {
        assert_eq!(
            parse_kind("safety").ok(),
            Some(ReceiptKind::SafetyEvaluation)
        );
        assert_eq!(parse_kind("6").ok(), Some(ReceiptKind::VerifiedCook));
        assert_eq!(
            parse_kind("private:102").ok(),
            Some(ReceiptKind::SubstitutionVerified)
        );
        assert!(parse_kind("2").is_err());
        assert!(parse_kind("nope").is_err());
    }

    #[test]
    fn attestable_range() {
        assert!(is_attestable(ReceiptKind::SafetyEvaluation));
        assert!(is_attestable(ReceiptKind::VerifiedCook));
        assert!(is_attestable(ReceiptKind::SubstitutionVerified));
    }
}
