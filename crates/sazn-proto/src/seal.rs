//! Display facts of a sealed verdict: the visible verification seal.
//!
//! The seal is the surface over machinery that already exists in
//! `sazn-receipt` (`VerdictBundle::verify`, the `sazn-verify` CLI and
//! `scripts/verify-bundle.sh`). It states what a verified bundle proves:
//! authorship, date and log position. It never claims the verdict is correct.
//!
//! Everything here is client-safe display data: strings and integers only,
//! never key material, hashes of secret inputs or the full receipt payload.

use alloc::string::String;

use serde::{Deserialize, Serialize};

/// Display facts of a sealed verdict.
///
/// A seal is rendered only for a verdict whose bundle verified. It says who
/// issued it (the receipt id), when it was evaluated, which engine produced
/// it, where it sits in the receipt log (`leaf_index` of `tree_size`), whether
/// the checkpoint is externally anchored, and where to download the bundle.
///
/// It never claims the verdict is correct: the UI always shows the limit text
/// next to these facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealView {
    /// Full lowercase hex id of the signed receipt.
    pub receipt_id_hex: String,
    /// Evaluation date, already formatted for display by the caller.
    pub evaluated_at_display: String,
    /// Semantic version of the safety engine that produced the verdict.
    pub engine_version: String,
    /// Zero-based position of the receipt in the log.
    pub leaf_index: u64,
    /// Number of leaves the checkpoint commits to.
    pub tree_size: u64,
    /// Whether the checkpoint is externally anchored (a TSA token covers it),
    /// as opposed to only included in a tree the bundle itself chose.
    pub anchored: bool,
    /// Where the downloadable verification bundle lives.
    pub bundle_url: String,
}

impl SealView {
    /// Characters of the receipt id shown inline by the compact seal.
    pub const SHORT_ID_CHARS: usize = 12;

    /// Short form of [`Self::receipt_id_hex`] for the seal's code element.
    ///
    /// Truncates by characters, never by bytes, so a multi-byte character can
    /// never be split; ids shorter than [`Self::SHORT_ID_CHARS`] come back
    /// whole.
    #[must_use]
    pub fn receipt_short_id(&self) -> String {
        self.receipt_id_hex
            .chars()
            .take(Self::SHORT_ID_CHARS)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::string::String;

    use super::SealView;

    fn seal() -> SealView {
        SealView {
            receipt_id_hex: "0123456789abcdef".to_owned(),
            evaluated_at_display: "20/12/2026 10:30".to_owned(),
            engine_version: "1.2.3".to_owned(),
            leaf_index: 3,
            tree_size: 8,
            anchored: true,
            bundle_url: "/bundles/verdict.json".to_owned(),
        }
    }

    #[test]
    fn seal_view_round_trips_with_integer_fields() {
        let seal = seal();
        let Ok(json) = serde_json::to_value(&seal) else {
            unreachable!("seal must serialize");
        };
        assert!(json
            .get("leaf_index")
            .is_some_and(serde_json::Value::is_u64));
        assert!(json.get("tree_size").is_some_and(serde_json::Value::is_u64));
        assert!(json
            .get("anchored")
            .is_some_and(serde_json::Value::is_boolean));
        assert!(json
            .get("receipt_id_hex")
            .is_some_and(serde_json::Value::is_string));
        let Ok(back) = serde_json::from_value::<SealView>(json) else {
            unreachable!("seal must deserialize");
        };
        assert_eq!(back, seal);
    }

    #[test]
    fn short_id_truncates_by_characters_and_keeps_short_ids_whole() {
        let mut seal = seal();
        assert_eq!(seal.receipt_short_id(), "0123456789ab");
        seal.receipt_id_hex = "abc".to_owned();
        assert_eq!(seal.receipt_short_id(), "abc");
        seal.receipt_id_hex = String::new();
        assert_eq!(seal.receipt_short_id(), "");
        // Byte slicing would panic or split a code point here.
        seal.receipt_id_hex = "áéíóúáéíóúáéíóú".to_owned();
        assert_eq!(seal.receipt_short_id(), "áéíóúáéíóúáé");
    }
}
