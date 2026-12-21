//! `verify_bundle` against a real signed bundle built with a throwaway test
//! key. The seed is public test data, never a key.

use ed25519_dalek::{Signer as _, SigningKey};
use sazn_mcp::handle_line;
use sazn_receipt::{
    compute_kid, prove, receipt_leaf, sign_receipt, ReceiptSigner, SafetyAttestation,
    SafetyReceiptPayload, SafetyTally, SignError, TreeHead, VerdictBundle, GENESIS_PREV_HASH,
};
use serde_json::{json, Value};

/// Signer backed by an in-memory Ed25519 key.
struct TestSigner {
    key: SigningKey,
}

impl TestSigner {
    /// Builds the signer for a deterministic seed.
    fn new(seed: [u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(&seed),
        }
    }

    /// The Ed25519 public key of this signer.
    fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }
}

impl ReceiptSigner for TestSigner {
    fn kid(&self) -> String {
        compute_kid(&self.public_key())
    }

    fn public_key_bytes(&self) -> [u8; 32] {
        self.public_key()
    }

    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, SignError> {
        Ok(self.key.sign(payload).to_bytes().to_vec())
    }
}

/// Lowercase hex of bytes.
fn hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        // Writing to a `String` cannot fail; the result is discarded on purpose.
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Builds a valid one-leaf bundle plus the signer public key in hex.
fn signed_bundle() -> Result<(VerdictBundle, String), Box<dyn std::error::Error>> {
    let signer = TestSigner::new([42; 32]);
    let attestation = SafetyAttestation::new(
        [1; 32],
        [2; 32],
        [3; 32],
        "0.1.0",
        "0.4.0",
        1_700_000_000,
        SafetyTally::new(2, 1, 0),
    )?;
    let payload =
        SafetyReceiptPayload::new(signer.kid(), "session-1", 7, GENESIS_PREV_HASH, attestation);
    let receipt = sign_receipt(&signer, &payload)?;
    let leaf = receipt_leaf(&receipt)?;
    let inclusion = prove(&[leaf], 0).ok_or("one leaf must have an inclusion proof")?;
    let bundle = VerdictBundle {
        receipt,
        inclusion,
        checkpoint: TreeHead {
            tree_size: 1,
            root: leaf,
        },
    };
    Ok((bundle, hex_of(&signer.public_key())))
}

/// Sends one `verify_bundle` call through the public handler.
fn call_verify(arguments: &Value) -> Option<Value> {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": { "name": "verify_bundle", "arguments": arguments },
    });
    handle_line(&request.to_string())
}

#[test]
fn verify_bundle_accepts_a_signed_bundle() -> Result<(), Box<dyn std::error::Error>> {
    let (bundle, pubkey_hex) = signed_bundle()?;
    let response = call_verify(&json!({
        "bundle": serde_json::to_value(&bundle)?,
        "trusted_pubkey_hex": pubkey_hex,
    }))
    .ok_or("a request must answer")?;
    let result = response.get("result").ok_or("missing result")?;
    assert_eq!(result.get("isError"), None);
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or("missing text")?;
    let output: Value = serde_json::from_str(text)?;
    assert_eq!(output.get("verified").and_then(Value::as_bool), Some(true));
    assert_eq!(
        output.get("leaf_hex").and_then(Value::as_str).map(str::len),
        Some(64)
    );
    assert_eq!(
        output
            .pointer("/attestation/engine_version")
            .and_then(Value::as_str),
        Some("0.1.0")
    );
    Ok(())
}

#[test]
fn verify_bundle_accepts_the_anchored_checkpoint() -> Result<(), Box<dyn std::error::Error>> {
    let (bundle, pubkey_hex) = signed_bundle()?;
    let response = call_verify(&json!({
        "bundle": serde_json::to_value(&bundle)?,
        "trusted_pubkey_hex": pubkey_hex,
        "anchored_checkpoint": serde_json::to_value(bundle.checkpoint)?,
    }))
    .ok_or("a request must answer")?;
    let result = response.get("result").ok_or("missing result")?;
    assert_eq!(result.get("isError"), None);
    Ok(())
}

#[test]
fn verify_bundle_rejects_a_wrong_trusted_key() -> Result<(), Box<dyn std::error::Error>> {
    let (bundle, _pubkey) = signed_bundle()?;
    let other = hex_of(&TestSigner::new([43; 32]).public_key());
    let response = call_verify(&json!({
        "bundle": serde_json::to_value(&bundle)?,
        "trusted_pubkey_hex": other,
    }))
    .ok_or("a request must answer")?;
    let result = response.get("result").ok_or("missing result")?;
    assert_eq!(result.get("isError").and_then(Value::as_bool), Some(true));
    Ok(())
}
