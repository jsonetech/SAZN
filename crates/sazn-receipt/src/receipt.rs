//! The ACP receipt that carries a safety attestation.
//!
//! The signed envelope and the canonicalization are `nexus-acp`'s (the same
//! code `NexusZT` runs), so a receipt produced here verifies there and vice
//! versa. This module only fixes the SAZN payload shape and the `kind`
//! discriminator.

use nexus_acp::{ReceiptError, ReceiptSigner, SignedReceipt};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attestation::SafetyAttestation;

/// Kind discriminator of a safety evaluation submission.
///
/// Single source of truth: the wire name of
/// [`ReceiptKind::SafetyEvaluation`](crate::kinds::ReceiptKind), so the
/// registry and this constant cannot drift.
pub const SAFETY_EVALUATION_KIND: &str = crate::kinds::ReceiptKind::SafetyEvaluation.as_str();

/// Algorithm pinned in every SAZN receipt.
pub const SIGNATURE_ALG: &str = "Ed25519";

/// The ACP receipt payload the SAZN server signs and submits to `NexusZT`.
///
/// It is a v1.1 ACP receipt (`v`, `alg`, `kid`, chain position) whose extra
/// `kind` and `attestation` fields carry the safety attestation. Extra fields
/// are legal: `verify_receipt_strict` checks the fields it knows and the
/// signature covers the whole canonical payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyReceiptPayload {
    /// ACP receipt schema version (`"1.1"`).
    pub v: String,
    /// Signature algorithm (`"Ed25519"`).
    pub alg: String,
    /// Signer key id (16 lowercase hex chars).
    pub kid: String,
    /// Receipt kind: the wire name of `ReceiptKind::SafetyEvaluation`.
    pub kind: String,
    /// ACP session id the receipt belongs to.
    pub session_id: String,
    /// Sequence number inside the session chain.
    pub seq: u64,
    /// Canonical SHA-256 hex of the previous receipt, or the genesis hash.
    pub prev_hash: String,
    /// The attested safety evaluation.
    pub attestation: SafetyAttestation,
}

impl SafetyReceiptPayload {
    /// Builds the payload of a new receipt at a chain position.
    #[must_use]
    pub fn new(
        kid: impl Into<String>,
        session_id: impl Into<String>,
        seq: u64,
        prev_hash: impl Into<String>,
        attestation: SafetyAttestation,
    ) -> Self {
        Self {
            v: nexus_acp::RECEIPT_VERSION.to_owned(),
            alg: SIGNATURE_ALG.to_owned(),
            kid: kid.into(),
            kind: SAFETY_EVALUATION_KIND.to_owned(),
            session_id: session_id.into(),
            seq,
            prev_hash: prev_hash.into(),
            attestation,
        }
    }

    /// The payload as a JSON value, ready for `nexus_acp::sign_with_spi`.
    ///
    /// # Errors
    ///
    /// Returns [`ReceiptError`] if the payload cannot be serialized.
    pub fn to_value(&self) -> Result<Value, ReceiptError> {
        serde_json::to_value(self).map_err(ReceiptError::from)
    }

    /// Canonical JSON bytes: sorted keys, no whitespace, integers only.
    ///
    /// # Errors
    ///
    /// Returns [`ReceiptError`] if the payload contains a float or cannot be
    /// serialized.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, ReceiptError> {
        nexus_acp::canonical_strict(&self.to_value()?)
    }
}

/// Signs a safety receipt payload with an ACP SPI signer.
///
/// The signer holds the key: this crate never contains key material, and the
/// same function is safe to link in the offline client (it simply has no key
/// there).
///
/// # Errors
///
/// Returns [`ReceiptError`] if canonicalization or signing fails.
pub fn sign_receipt(
    signer: &dyn ReceiptSigner,
    payload: &SafetyReceiptPayload,
) -> Result<SignedReceipt, ReceiptError> {
    nexus_acp::sign_with_spi(signer, payload.to_value()?)
}

/// Reads and validates the attestation carried by a signed ACP receipt.
///
/// # Errors
///
/// Returns [`ReceiptError`] if the receipt is not a SAZN safety evaluation
/// receipt or the attestation is malformed.
pub fn attestation_from_signed(signed: &SignedReceipt) -> Result<SafetyAttestation, ReceiptError> {
    let receipt = &signed.receipt;
    let version = receipt.get("v").and_then(Value::as_str);
    if version != Some(nexus_acp::RECEIPT_VERSION) {
        return Err(ReceiptError::VerificationFailed(
            "not a v1.1 ACP receipt".to_owned(),
        ));
    }
    let kind = receipt.get("kind").and_then(Value::as_str);
    if kind != Some(SAFETY_EVALUATION_KIND) {
        return Err(ReceiptError::VerificationFailed(
            "not a safety evaluation receipt".to_owned(),
        ));
    }
    let alg = receipt.get("alg").and_then(Value::as_str);
    if alg != Some(SIGNATURE_ALG) {
        return Err(ReceiptError::VerificationFailed(
            "unsupported receipt algorithm".to_owned(),
        ));
    }
    let attestation = receipt.get("attestation").ok_or_else(|| {
        ReceiptError::VerificationFailed("receipt carries no attestation".to_owned())
    })?;
    serde_json::from_value(attestation.clone()).map_err(ReceiptError::from)
}

/// Verifies a signed safety receipt against a trusted Ed25519 public key and
/// returns its attestation.
///
/// `verify_receipt_trusted` checks the signature, the payload hash and the
/// `kid`, and requires the key embedded in the receipt to be `trusted_pubkey`:
/// a receipt minted with any other key is rejected.
///
/// # Errors
///
/// Returns [`ReceiptError`] if the signature, `kid` or payload hash do not
/// verify, or if the attestation is malformed.
pub fn verify_signed_receipt(
    signed: &SignedReceipt,
    trusted_pubkey: &[u8; 32],
) -> Result<SafetyAttestation, ReceiptError> {
    nexus_acp::verify_receipt_trusted(signed, None, trusted_pubkey)?;
    attestation_from_signed(signed)
}

#[cfg(test)]
mod tests {
    use nexus_acp::{ReceiptError, ReceiptSigner};

    use super::{attestation_from_signed, verify_signed_receipt, SafetyReceiptPayload};
    use crate::test_support::{attestation, signed, TestSigner, TEST_SEED};

    #[test]
    fn signature_round_trips_with_a_test_keypair() {
        let signer = TestSigner::new(TEST_SEED);
        let envelope = signed(&signer);
        let verified = verify_signed_receipt(&envelope, &signer.public_key())
            .unwrap_or_else(|err| unreachable!("must verify: {err}"));
        assert_eq!(verified, attestation());
    }

    #[test]
    fn a_different_trusted_key_is_rejected() {
        let signer = TestSigner::new(TEST_SEED);
        let other = TestSigner::new([43; 32]);
        let envelope = signed(&signer);
        assert!(matches!(
            verify_signed_receipt(&envelope, &other.public_key()),
            Err(ReceiptError::VerificationFailed(_))
        ));
    }

    #[test]
    fn a_tampered_payload_is_rejected() {
        let signer = TestSigner::new(TEST_SEED);
        let mut envelope = signed(&signer);
        let Some(attestation) = envelope.receipt.get_mut("attestation") else {
            unreachable!("fixture carries an attestation");
        };
        let Some(object) = attestation.as_object_mut() else {
            unreachable!("attestation is an object");
        };
        object.insert(
            "engine_version".to_owned(),
            serde_json::Value::String("9.9.9".to_owned()),
        );
        assert!(matches!(
            verify_signed_receipt(&envelope, &signer.public_key()),
            Err(ReceiptError::VerificationFailed(_))
        ));
    }

    #[test]
    fn a_tampered_tally_is_rejected() {
        let signer = TestSigner::new(TEST_SEED);
        let mut envelope = signed(&signer);
        let Some(attestation) = envelope.receipt.get_mut("attestation") else {
            unreachable!("fixture carries an attestation");
        };
        let Some(tally) = attestation.get_mut("tally") else {
            unreachable!("fixture carries a tally");
        };
        let Some(object) = tally.as_object_mut() else {
            unreachable!("tally is an object");
        };
        object.insert("members_safe".to_owned(), serde_json::Value::from(0));
        assert!(verify_signed_receipt(&envelope, &signer.public_key()).is_err());
    }

    #[test]
    fn a_payload_without_attestation_is_rejected() {
        let signer = TestSigner::new(TEST_SEED);
        let mut envelope = signed(&signer);
        let Some(object) = envelope.receipt.as_object_mut() else {
            unreachable!("receipt is an object");
        };
        let _ = object.remove("attestation");
        assert!(attestation_from_signed(&envelope).is_err());
    }

    #[test]
    fn canonical_payload_is_float_free_and_round_trips() {
        let signer = TestSigner::new(TEST_SEED);
        let payload = SafetyReceiptPayload::new(
            signer.kid(),
            "session-1",
            0,
            nexus_acp::GENESIS_PREV_HASH,
            attestation(),
        );
        let canonical = payload
            .canonical_bytes()
            .unwrap_or_else(|err| unreachable!("must canonicalize: {err}"));
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&canonical) else {
            unreachable!("canonical bytes are JSON");
        };
        crate::test_support::assert_integer_only(&value);
        let Ok(back) = serde_json::from_value::<SafetyReceiptPayload>(value) else {
            unreachable!("payload round trips");
        };
        assert_eq!(back, payload);
    }
}
