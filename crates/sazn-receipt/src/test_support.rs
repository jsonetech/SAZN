//! Shared test fixtures: a deterministic keypair and a valid attestation.
//!
//! Compiled only for tests. The seed is public test data, never a key.

use ed25519_dalek::{Signer as _, SigningKey};
use nexus_acp::{ReceiptSigner, SignError};

use crate::attestation::{SafetyAttestation, SafetyTally};
use crate::receipt::{sign_receipt, SafetyReceiptPayload};

/// Deterministic test seed.
pub(crate) const TEST_SEED: [u8; 32] = [42; 32];

/// Signer backed by an in-memory Ed25519 key.
pub(crate) struct TestSigner {
    key: SigningKey,
}

impl TestSigner {
    /// Builds the signer for `seed`.
    pub(crate) fn new(seed: [u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(&seed),
        }
    }

    /// The Ed25519 public key of this signer.
    pub(crate) fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }
}

impl ReceiptSigner for TestSigner {
    fn kid(&self) -> String {
        nexus_acp::compute_kid(&self.public_key())
    }

    fn public_key_bytes(&self) -> [u8; 32] {
        self.public_key()
    }

    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, SignError> {
        Ok(self.key.sign(payload).to_bytes().to_vec())
    }
}

/// Asserts that every JSON number is an integer (no float survived).
pub(crate) fn assert_integer_only(value: &serde_json::Value) {
    match value {
        serde_json::Value::Number(number) => {
            assert!(
                number.is_i64() || number.is_u64(),
                "float in canonical payload: {number}"
            );
        }
        serde_json::Value::Object(map) => map.values().for_each(assert_integer_only),
        serde_json::Value::Array(items) => items.iter().for_each(assert_integer_only),
        _ => {}
    }
}

/// A valid attestation fixture.
pub(crate) fn attestation() -> SafetyAttestation {
    SafetyAttestation::new(
        [1; 32],
        [2; 32],
        [3; 32],
        "0.1.0",
        "0.4.0",
        1_700_000_000,
        SafetyTally::new(2, 1, 0),
    )
    .unwrap_or_else(|err| unreachable!("fixture must be valid: {err}"))
}

/// A signed receipt fixture at a fixed chain position.
pub(crate) fn signed(signer: &TestSigner) -> nexus_acp::SignedReceipt {
    let payload = SafetyReceiptPayload::new(
        signer.kid(),
        "session-1",
        7,
        nexus_acp::GENESIS_PREV_HASH,
        attestation(),
    );
    sign_receipt(signer, &payload).unwrap_or_else(|err| unreachable!("must sign: {err}"))
}
