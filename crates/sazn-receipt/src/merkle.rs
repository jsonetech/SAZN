//! RFC 9162 Merkle inclusion over the receipt log.
//!
//! The hashing itself lives in `nexus-acp` (the same code `NexusZT` uses): a
//! leaf is `SHA-256(0x00 || canonical_strict(record))` and a node is
//! `SHA-256(0x01 || left || right)`. This module only adds the serde shapes a
//! bundle needs and ties a proof to a signed tree head.

use nexus_acp::merkle::{inclusion_proof, leaf_hash, verify_inclusion};
use nexus_acp::{ReceiptError, SignedReceipt};
use serde::{Deserialize, Serialize};

/// A tree head: how many leaves a log has and their RFC 9162 Merkle root.
///
/// Equality with a checkpoint obtained out of band (for example from a TSA
/// token) is what turns "included in some log" into "included in the log I
/// already trusted".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeHead {
    /// Number of leaves committed by `root`.
    pub tree_size: u64,
    /// RFC 9162 Merkle root, raw 32 bytes.
    pub root: [u8; 32],
}

/// An RFC 9162 §2.1.3.2 inclusion proof plus the leaf position it proves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InclusionProof {
    /// Zero-based position of the leaf in the tree.
    pub leaf_index: u64,
    /// Tree size the proof was produced at.
    pub tree_size: u64,
    /// Sibling hashes bottom-up, exactly as `nexus_acp::merkle::inclusion_proof`
    /// produces them.
    pub path: Vec<[u8; 32]>,
}

impl InclusionProof {
    /// Verifies that `leaf` is the leaf at [`Self::leaf_index`] of the tree
    /// committed by `head`.
    ///
    /// Returns `false` when the proof was built for a different tree size than
    /// the head, which is how a truncated or rewritten checkpoint is caught.
    #[must_use]
    pub fn verify(&self, leaf: &[u8; 32], head: &TreeHead) -> bool {
        self.tree_size == head.tree_size
            && verify_inclusion(
                leaf,
                self.leaf_index,
                self.tree_size,
                &self.path,
                &head.root,
            )
    }
}

/// Leaf hash of a signed receipt: `SHA-256(0x00 || canonical_strict(receipt))`.
///
/// The whole signed envelope is the leaf, exactly like the records `NexusZT`
/// appends to its receipt log.
///
/// # Errors
///
/// Returns [`ReceiptError`] if the receipt contains a float or cannot be
/// serialized.
pub fn receipt_leaf(signed: &SignedReceipt) -> Result<[u8; 32], ReceiptError> {
    let record = serde_json::to_value(signed)?;
    leaf_hash(&record)
}

/// Builds the inclusion proof for the leaf at `leaf_index` of `leaves`.
///
/// Returns `None` when `leaf_index` is out of range: a caller must never turn
/// an absent proof into an accepted one.
#[must_use]
pub fn prove(leaves: &[[u8; 32]], leaf_index: u64) -> Option<InclusionProof> {
    let path = inclusion_proof(leaves, leaf_index)?;
    Some(InclusionProof {
        leaf_index,
        tree_size: u64::try_from(leaves.len()).ok()?,
        path,
    })
}

#[cfg(test)]
mod tests {
    use nexus_acp::merkle::{leaf_hash_bytes, merkle_root};

    use super::{prove, receipt_leaf, InclusionProof, TreeHead};

    /// Deterministic leaves for an arbitrary (also odd) count.
    fn leaves(count: usize) -> Vec<[u8; 32]> {
        (0..count)
            .map(|index| leaf_hash_bytes(format!("record-{index}").as_bytes()))
            .collect()
    }

    fn leaf_at(leaves: &[[u8; 32]], index: usize) -> [u8; 32] {
        let Some(leaf) = leaves.get(index) else {
            unreachable!("fixture has leaf {index}");
        };
        *leaf
    }

    #[test]
    fn every_proof_verifies_for_even_and_odd_tree_sizes() {
        for count in [1_usize, 2, 3, 5, 7, 8, 9] {
            let leaves = leaves(count);
            let head = TreeHead {
                tree_size: u64::try_from(count).unwrap_or(0),
                root: merkle_root(&leaves),
            };
            for index in 0..count {
                let Some(proof) = prove(&leaves, u64::try_from(index).unwrap_or(0)) else {
                    unreachable!("every index of {count} must have a proof");
                };
                assert_eq!(proof.tree_size, head.tree_size);
                assert!(
                    proof.verify(&leaf_at(&leaves, index), &head),
                    "size {count} index {index}"
                );
            }
        }
    }

    #[test]
    fn tampered_proofs_do_not_verify() {
        let leaves = leaves(5);
        let head = TreeHead {
            tree_size: 5,
            root: merkle_root(&leaves),
        };
        let Some(proof) = prove(&leaves, 2) else {
            unreachable!("index 2 of 5 must have a proof");
        };

        // Wrong leaf.
        assert!(!proof.verify(&leaf_at(&leaves, 3), &head));
        // Wrong index.
        let mut moved = proof.clone();
        moved.leaf_index = 3;
        assert!(!moved.verify(&leaf_at(&leaves, 2), &head));
        // Flipped sibling.
        let mut flipped = proof.clone();
        if let Some(first) = flipped.path.first_mut() {
            first[0] ^= 0xff;
        }
        assert!(!flipped.verify(&leaf_at(&leaves, 2), &head));
        // Dropped sibling.
        let mut short = proof.clone();
        short.path.pop();
        assert!(!short.verify(&leaf_at(&leaves, 2), &head));
        // Checkpoint of a different size (truncated log).
        let truncated = TreeHead {
            tree_size: 4,
            root: head.root,
        };
        assert!(!proof.verify(&leaf_at(&leaves, 2), &truncated));
    }

    #[test]
    fn out_of_range_indices_have_no_proof() {
        assert!(prove(&leaves(3), 3).is_none());
        assert!(prove(&[], 0).is_none());
    }

    #[test]
    fn receipt_leaf_is_the_rfc9162_leaf_of_the_canonical_envelope() {
        let signed = nexus_acp::SignedReceipt {
            receipt: serde_json::json!({"v": "1.1", "alg": "Ed25519", "kid": "00", "seq": 1}),
            payload_sha256: String::new(),
            signature_hex: String::new(),
            public_key_hex: String::new(),
            kid: String::new(),
            alg: "Ed25519".to_owned(),
        };
        let Ok(leaf) = receipt_leaf(&signed) else {
            unreachable!("fixture must hash");
        };
        let Ok(record) = serde_json::to_value(&signed) else {
            unreachable!("fixture must serialize");
        };
        let Ok(canonical) = nexus_acp::canonical_strict(&record) else {
            unreachable!("fixture must canonicalize");
        };
        assert_eq!(leaf, leaf_hash_bytes(&canonical));
    }

    #[test]
    fn empty_proof_is_well_formed_but_never_verifies() {
        let proof = InclusionProof {
            leaf_index: 0,
            tree_size: 0,
            path: Vec::new(),
        };
        let head = TreeHead {
            tree_size: 0,
            root: merkle_root(&[]),
        };
        assert!(!proof.verify(&merkle_root(&[]), &head));
    }
}
