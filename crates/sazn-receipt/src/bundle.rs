//! The self-contained verdict bundle a third party verifies.
//!
//! A bundle is a signed ACP receipt plus its Merkle inclusion proof and the
//! tree head it is proven against. Verification needs no SAZN code beyond this
//! crate and no private key: an Ed25519 public key for the signer and, for
//! anchoring, a checkpoint the verifier already trusts.
//!
//! What a verified bundle proves and does not prove (TRUST.md §5.1):
//!
//! | Proves | Does not prove |
//! |---|---|
//! | the verdict was signed by the holder of the key | that the evaluation was correct |
//! | it is in the log at the proven position | that the operator cannot delete the bundle |
//! | the log was not truncated against an anchored head | that the signer key was not stolen |

use nexus_acp::SignedReceipt;
use serde::{Deserialize, Serialize};

use crate::attestation::SafetyAttestation;
use crate::merkle::{receipt_leaf, InclusionProof, TreeHead};
use crate::receipt::verify_signed_receipt;

/// Self-contained evidence that a safety verdict was signed and included in a
/// receipt log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictBundle {
    /// Signed ACP receipt carrying the attestation. The Merkle leaf commits to
    /// this whole envelope, exactly like `NexusZT`'s receipt log records.
    pub receipt: SignedReceipt,
    /// Inclusion of the receipt in the checkpoint below.
    pub inclusion: InclusionProof,
    /// Tree head the inclusion proof is against.
    pub checkpoint: TreeHead,
}

/// A bundle that passed verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedVerdict {
    /// The attested safety evaluation metadata.
    pub attestation: SafetyAttestation,
    /// Leaf hash of the receipt in the log.
    pub leaf: [u8; 32],
}

/// Why a bundle did not verify.
#[derive(Debug, thiserror::Error)]
pub enum VerificationError {
    /// The signed receipt itself is invalid.
    #[error(transparent)]
    Receipt(#[from] nexus_acp::ReceiptError),
    /// The proof does not commit the receipt to the checkpoint.
    #[error("the inclusion proof does not commit the receipt to the checkpoint")]
    InclusionFailed,
    /// The bundle checkpoint is not the externally anchored one.
    #[error("the checkpoint does not match the anchored tree head")]
    UnanchoredCheckpoint,
}

impl VerdictBundle {
    /// Verifies the receipt signature against `trusted_pubkey` and the Merkle
    /// inclusion proof against the bundle checkpoint.
    ///
    /// # Errors
    ///
    /// Returns [`VerificationError`] if the signature, `kid` or payload hash do
    /// not verify, the attestation is malformed, or the proof does not rebuild
    /// the checkpoint root.
    pub fn verify(&self, trusted_pubkey: &[u8; 32]) -> Result<VerifiedVerdict, VerificationError> {
        let attestation = verify_signed_receipt(&self.receipt, trusted_pubkey)?;
        let leaf = receipt_leaf(&self.receipt)?;
        if !self.inclusion.verify(&leaf, &self.checkpoint) {
            return Err(VerificationError::InclusionFailed);
        }
        Ok(VerifiedVerdict { attestation, leaf })
    }

    /// Like [`Self::verify`], and additionally requires the bundle checkpoint
    /// to be exactly the externally anchored tree head.
    ///
    /// The caller obtains `anchored` out of band (a TSA token over the root, a
    /// checkpoint published by the log operator, a previous bundle). Without
    /// this equality the inclusion proof only says "included in some tree the
    /// bundle itself chose".
    ///
    /// # Errors
    ///
    /// Returns [`VerificationError::UnanchoredCheckpoint`] if the checkpoints
    /// differ, plus every error of [`Self::verify`].
    pub fn verify_anchored(
        &self,
        trusted_pubkey: &[u8; 32],
        anchored: &TreeHead,
    ) -> Result<VerifiedVerdict, VerificationError> {
        if self.checkpoint != *anchored {
            return Err(VerificationError::UnanchoredCheckpoint);
        }
        self.verify(trusted_pubkey)
    }

    /// The Merkle artifacts of a shell-verifiable bundle directory.
    ///
    /// The names and formats match `scripts/verify-bundle.sh` (the `NexusZT`
    /// verifier SAZN reuses): `receipt.canonical.json` is the canonical
    /// envelope, `inclusion-proof.txt` one lowercase hex sibling per line,
    /// `checkpoint.json` the tree size, root and leaf index, and `root.bin`
    /// the raw checkpoint root. The TSA token and certificates of a complete
    /// bundle are produced by the anchoring flow, not here.
    ///
    /// # Errors
    ///
    /// Returns [`VerificationError`] if the receipt cannot be canonicalized.
    pub fn shell_artifacts(&self) -> Result<Vec<(&'static str, Vec<u8>)>, VerificationError> {
        let record = serde_json::to_value(&self.receipt).map_err(nexus_acp::ReceiptError::from)?;
        let canonical = nexus_acp::canonical_strict(&record)?;
        let mut proof = Vec::new();
        for sibling in &self.inclusion.path {
            proof.extend_from_slice(nexus_acp::encode_hex(sibling).as_bytes());
            proof.push(b'\n');
        }
        let checkpoint = format!(
            "{{\"tree_size\":{},\"root\":\"{}\",\"leaf_index\":{}}}\n",
            self.checkpoint.tree_size,
            nexus_acp::encode_hex(&self.checkpoint.root),
            self.inclusion.leaf_index
        );
        Ok(vec![
            ("receipt.canonical.json", canonical),
            ("inclusion-proof.txt", proof),
            ("checkpoint.json", checkpoint.into_bytes()),
            ("root.bin", self.checkpoint.root.to_vec()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use nexus_acp::merkle::merkle_root;

    use super::{VerdictBundle, VerificationError};
    use crate::merkle::{prove, receipt_leaf, TreeHead};
    use crate::test_support::{attestation, signed, TestSigner, TEST_SEED};

    fn bundle() -> VerdictBundle {
        let signer = TestSigner::new(TEST_SEED);
        let envelope = signed(&signer);
        let Ok(leaf) = receipt_leaf(&envelope) else {
            unreachable!("fixture must hash");
        };
        // Odd tree: the receipt plus four other leaves.
        let leaves = vec![leaf, [10; 32], [11; 32], [12; 32], [13; 32]];
        let Some(inclusion) = prove(&leaves, 0) else {
            unreachable!("index 0 of 5 must have a proof");
        };
        VerdictBundle {
            receipt: envelope,
            inclusion,
            checkpoint: TreeHead {
                tree_size: 5,
                root: merkle_root(&leaves),
            },
        }
    }

    #[test]
    fn a_well_formed_bundle_verifies() {
        let signer = TestSigner::new(TEST_SEED);
        let verified = bundle()
            .verify(&signer.public_key())
            .unwrap_or_else(|err| unreachable!("bundle must verify: {err}"));
        assert_eq!(verified.attestation, attestation());
    }

    #[test]
    fn a_bundle_verifies_only_against_its_anchored_checkpoint() {
        let signer = TestSigner::new(TEST_SEED);
        let bundle = bundle();
        let anchored = bundle.checkpoint;
        assert!(bundle
            .verify_anchored(&signer.public_key(), &anchored)
            .is_ok());
        let forged = TreeHead {
            tree_size: anchored.tree_size,
            root: [0; 32],
        };
        assert!(matches!(
            bundle.verify_anchored(&signer.public_key(), &forged),
            Err(VerificationError::UnanchoredCheckpoint)
        ));
    }

    #[test]
    fn a_tampered_receipt_breaks_the_bundle() {
        let signer = TestSigner::new(TEST_SEED);
        let mut bundle = bundle();
        let Some(object) = bundle.receipt.receipt.as_object_mut() else {
            unreachable!("receipt is an object");
        };
        let next = object
            .get("seq")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            .saturating_add(1);
        object.insert("seq".to_owned(), serde_json::Value::from(next));
        assert!(matches!(
            bundle.verify(&signer.public_key()),
            Err(VerificationError::Receipt(_))
        ));
    }

    #[test]
    fn a_tampered_checkpoint_breaks_the_bundle() {
        let signer = TestSigner::new(TEST_SEED);
        let mut bundle = bundle();
        bundle.checkpoint.root = [0; 32];
        assert!(matches!(
            bundle.verify(&signer.public_key()),
            Err(VerificationError::InclusionFailed)
        ));
    }

    #[test]
    fn shell_artifacts_match_the_verifier_layout() {
        let bundle = bundle();
        let artifacts = bundle
            .shell_artifacts()
            .unwrap_or_else(|err| unreachable!("artifacts must build: {err}"));
        let names: Vec<&str> = artifacts.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "receipt.canonical.json",
                "inclusion-proof.txt",
                "checkpoint.json",
                "root.bin"
            ]
        );
        let Some((_, checkpoint)) = artifacts
            .iter()
            .find(|(name, _)| *name == "checkpoint.json")
        else {
            unreachable!("checkpoint.json is present");
        };
        let Ok(text) = String::from_utf8(checkpoint.clone()) else {
            unreachable!("checkpoint.json is UTF-8");
        };
        assert!(text.contains("\"tree_size\":5"));
        assert!(text.contains("\"leaf_index\":0"));
        assert!(text.contains(&nexus_acp::encode_hex(&bundle.checkpoint.root)));
    }
}
