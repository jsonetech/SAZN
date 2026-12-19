//! Confidence quantization: integer basis points (`ConfidenceBp`), never floats.
//!
//! The table is the one in SAFETY.md §3.1: structured data ranks highest, an AI
//! extraction keeps its confidence only when its literal evidence is verified
//! server-side, and a user edit is certain. Sanity findings subtract fixed
//! deltas with saturating arithmetic.

use sazn_core::normalize::normalize;
use sazn_core::num::ConfidenceBp;

use crate::sanity::SanitySeverity;

/// Safety threshold in basis points (0.70): at or above it a verdict can be
/// `Safe`; below it the verdict is `Unknown`.
pub const THRESHOLD_BP: u16 = ConfidenceBp::THRESHOLD;

/// Lowest confidence an AI extraction with verified evidence may keep (0.70).
pub const AI_EVIDENCE_MIN_BP: u16 = 7_000;

/// Highest confidence an AI extraction with verified evidence may keep (0.85).
pub const AI_EVIDENCE_MAX_BP: u16 = 8_500;

/// Highest confidence an AI extraction without verified evidence may keep
/// (0.40).
pub const AI_WITHOUT_EVIDENCE_MAX_BP: u16 = 4_000;

/// Confidence subtracted by a Sanity `Warn` finding.
pub const SANITY_WARN_DELTA_BP: u16 = 1_500;

/// Confidence subtracted by a Sanity `Error` finding.
pub const SANITY_ERROR_DELTA_BP: u16 = 3_000;

/// Where the value of an evaluated field came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfidenceSource {
    /// Clean value from JSON-LD structured data (0.95).
    JsonLd,
    /// Value from microdata markup (0.85).
    Microdata,
    /// AI extraction; `evidence_verified` must come from [`verify_evidence`],
    /// never from the model itself.
    Ai {
        /// Confidence claimed by the model, in basis points.
        claimed_bp: u16,
        /// Whether the literal evidence fragment was found in the source.
        evidence_verified: bool,
    },
    /// The user edited the value (1.00).
    UserEdit,
}

impl ConfidenceSource {
    /// The quantized confidence for this source, within its documented band.
    #[must_use]
    pub fn confidence(self) -> ConfidenceBp {
        match self {
            Self::JsonLd => bp(9_500),
            Self::Microdata => bp(8_500),
            Self::Ai {
                claimed_bp,
                evidence_verified,
            } => ai_confidence(claimed_bp, evidence_verified),
            Self::UserEdit => ConfidenceBp::CERTAIN,
        }
    }
}

/// Confidence of an AI extraction.
///
/// With verified evidence the claimed value is clamped to `7000..=8500`;
/// without evidence it is capped at `4000`. The model never decides its own
/// confidence: `evidence_verified` is the server-side check.
#[must_use]
pub fn ai_confidence(claimed_bp: u16, evidence_verified: bool) -> ConfidenceBp {
    if evidence_verified {
        bp(claimed_bp.clamp(AI_EVIDENCE_MIN_BP, AI_EVIDENCE_MAX_BP))
    } else {
        bp(claimed_bp.min(AI_WITHOUT_EVIDENCE_MAX_BP))
    }
}

/// Whether `fragment` appears literally in `source_text`.
///
/// Both sides are normalized first (case, accents, width), so a fragment the
/// importer quoted from the page matches even if the page used different
/// capitalization. An empty fragment never verifies.
#[must_use]
pub fn verify_evidence(source_text: &str, fragment: &str) -> bool {
    let fragment = normalize(fragment);
    !fragment.is_empty() && normalize(source_text).contains(fragment.as_str())
}

/// Applies one Sanity finding's delta with saturating subtraction.
///
/// `Warn` subtracts 1500, `Error` subtracts 3000, `Ok` subtracts nothing. The
/// result never wraps and never leaves `0..=10000`: basis points start valid
/// and only ever decrease.
#[must_use]
pub fn apply_sanity(confidence: ConfidenceBp, finding: SanitySeverity) -> ConfidenceBp {
    confidence.sub_bp(finding.confidence_delta())
}

/// Builds a valid `ConfidenceBp`, clamping into `0..=10000`.
fn bp(value: u16) -> ConfidenceBp {
    ConfidenceBp::new(value.min(ConfidenceBp::MAX)).unwrap_or(ConfidenceBp::ZERO)
}

#[cfg(test)]
mod tests {
    use sazn_core::num::ConfidenceBp;

    use super::{
        ai_confidence, apply_sanity, verify_evidence, ConfidenceSource, AI_EVIDENCE_MAX_BP,
        AI_EVIDENCE_MIN_BP, AI_WITHOUT_EVIDENCE_MAX_BP, THRESHOLD_BP,
    };
    use crate::sanity::SanitySeverity;

    #[test]
    fn threshold_is_seven_thousand() {
        assert_eq!(THRESHOLD_BP, 7_000);
        assert_eq!(ConfidenceBp::THRESHOLD, 7_000);
    }

    #[test]
    fn source_table_holds() {
        let cases: &[(ConfidenceSource, u16)] = &[
            (ConfidenceSource::JsonLd, 9_500),
            (ConfidenceSource::Microdata, 8_500),
            (
                ConfidenceSource::Ai {
                    claimed_bp: 5_000,
                    evidence_verified: true,
                },
                AI_EVIDENCE_MIN_BP,
            ),
            (
                ConfidenceSource::Ai {
                    claimed_bp: 7_500,
                    evidence_verified: true,
                },
                7_500,
            ),
            (
                ConfidenceSource::Ai {
                    claimed_bp: 9_200,
                    evidence_verified: true,
                },
                AI_EVIDENCE_MAX_BP,
            ),
            (
                ConfidenceSource::Ai {
                    claimed_bp: 9_000,
                    evidence_verified: false,
                },
                AI_WITHOUT_EVIDENCE_MAX_BP,
            ),
            (
                ConfidenceSource::Ai {
                    claimed_bp: 1_500,
                    evidence_verified: false,
                },
                1_500,
            ),
            (ConfidenceSource::UserEdit, 10_000),
        ];
        for (source, expected) in cases {
            assert_eq!(source.confidence().value(), *expected, "{source:?}");
        }
    }

    #[test]
    fn ai_confidence_clamps_into_documented_bands() {
        let cases: &[(u16, bool, u16)] = &[
            (0, true, AI_EVIDENCE_MIN_BP),
            (6_999, true, AI_EVIDENCE_MIN_BP),
            (7_000, true, 7_000),
            (8_000, true, 8_000),
            (8_500, true, AI_EVIDENCE_MAX_BP),
            (10_000, true, AI_EVIDENCE_MAX_BP),
            (0, false, 0),
            (3_999, false, 3_999),
            (4_000, false, AI_WITHOUT_EVIDENCE_MAX_BP),
            (10_000, false, AI_WITHOUT_EVIDENCE_MAX_BP),
        ];
        for (claimed, verified, expected) in cases {
            assert_eq!(ai_confidence(*claimed, *verified).value(), *expected);
        }
    }

    #[test]
    fn evidence_must_appear_in_the_source() {
        let source = "Ingredientes: 200 g de gambas frescas y 2 dientes de ajo.";
        assert!(verify_evidence(source, "200 g de gambas"));
        assert!(verify_evidence(source, "GAMBAS"));
        assert!(verify_evidence(source, "gambas frescas"));
        assert!(!verify_evidence(source, "200 g de langostinos"));
        assert!(!verify_evidence(source, ""));
    }

    #[test]
    fn sanity_deltas_saturate_at_zero() {
        let cases: &[(u16, SanitySeverity, u16)] = &[
            (10_000, SanitySeverity::Ok, 10_000),
            (7_000, SanitySeverity::Ok, 7_000),
            (10_000, SanitySeverity::Warn, 8_500),
            (10_000, SanitySeverity::Error, 7_000),
            (9_500, SanitySeverity::Warn, 8_000),
            (7_000, SanitySeverity::Warn, 5_500),
            (7_000, SanitySeverity::Error, 4_000),
            (1_500, SanitySeverity::Warn, 0),
            (2_999, SanitySeverity::Error, 0),
            (1_000, SanitySeverity::Error, 0),
            (0, SanitySeverity::Warn, 0),
            (0, SanitySeverity::Error, 0),
        ];
        for (input, severity, expected) in cases {
            let confidence = ConfidenceBp::new(*input).unwrap_or(ConfidenceBp::ZERO);
            assert_eq!(
                apply_sanity(confidence, *severity).value(),
                *expected,
                "{input} {severity:?}"
            );
        }
    }
}
