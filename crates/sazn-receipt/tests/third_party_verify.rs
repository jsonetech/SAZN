//! Third-party verification of a verdict bundle (RS-11): the flow an outside
//! verifier follows with no SAZN repository, no SAZN keys and no services.
//!
//! The fixture bundle is built from a public test keypair through the public
//! API only, exactly like an external verifier would receive it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use ed25519_dalek::{Signer as _, SigningKey};
use nexus_acp::merkle::merkle_root;
use nexus_acp::{ReceiptSigner, SignError};
use sazn_receipt::{
    prove, receipt_leaf, sign_receipt, SafetyAttestation, SafetyReceiptPayload, SafetyTally,
    TreeHead, VerdictBundle,
};

/// Deterministic test seed; public test data, never a key.
const TEST_SEED: [u8; 32] = [42; 32];
/// A second key that must not verify the first key's bundle.
const OTHER_SEED: [u8; 32] = [7; 32];

/// In-memory Ed25519 signer over the test seed.
struct TestSigner {
    key: SigningKey,
}

impl TestSigner {
    fn new(seed: [u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(&seed),
        }
    }

    fn public_key(&self) -> [u8; 32] {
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

/// A complete, authentic bundle plus the public key that signed it.
fn bundle() -> (VerdictBundle, [u8; 32]) {
    let signer = TestSigner::new(TEST_SEED);
    let attestation = SafetyAttestation::new(
        [1; 32],
        [2; 32],
        [3; 32],
        "safety-0.1.0",
        "kkg-0.4.0",
        1_700_000_000,
        SafetyTally::new(2, 1, 0),
    )
    .unwrap_or_else(|err| unreachable!("fixture attestation must be valid: {err}"));
    let payload = SafetyReceiptPayload::new(
        signer.kid(),
        "session-1",
        7,
        nexus_acp::GENESIS_PREV_HASH,
        attestation,
    );
    let receipt =
        sign_receipt(&signer, &payload).unwrap_or_else(|err| unreachable!("fixture signs: {err}"));
    let leaf = receipt_leaf(&receipt).unwrap_or_else(|err| unreachable!("fixture hashes: {err}"));
    let leaves = vec![leaf, [10; 32], [11; 32], [12; 32], [13; 32]];
    let inclusion = prove(&leaves, 0).unwrap_or_else(|| unreachable!("index 0 of 5 has a proof"));
    let checkpoint = TreeHead {
        tree_size: 5,
        root: merkle_root(&leaves),
    };
    (
        VerdictBundle {
            receipt,
            inclusion,
            checkpoint,
        },
        signer.public_key(),
    )
}

/// Scratch directory removed on drop.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sazn-verify-{}-{name}-{unique}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(error) = std::fs::create_dir_all(&dir) {
            unreachable!("scratch directory must be creatable: {error}");
        }
        Self { dir }
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.dir.join(name);
        if let Err(error) = std::fs::write(&path, contents) {
            unreachable!("fixture file must be written: {error}");
        }
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Serializes a bundle to JSON, failing the test if it cannot.
fn bundle_json(bundle: &VerdictBundle) -> String {
    match serde_json::to_string(bundle) {
        Ok(json) => json,
        Err(error) => unreachable!("bundle must serialize: {error}"),
    }
}

/// Runs the shipped verifier binary.
fn run(bundle: &Path, pubkey_hex: &str, checkpoint: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sazn-verify"));
    command.arg(bundle).arg(pubkey_hex);
    if let Some(checkpoint) = checkpoint {
        command.arg(checkpoint);
    }
    match command.output() {
        Ok(output) => output,
        Err(error) => unreachable!("the verifier binary must run: {error}"),
    }
}

#[test]
fn an_external_verifier_accepts_an_authentic_bundle() {
    let (bundle, pubkey) = bundle();
    let scratch = Scratch::new("valid");
    let bundle_path = scratch.write("bundle.json", &bundle_json(&bundle));
    let output = run(&bundle_path, &nexus_acp::encode_hex(&pubkey), None);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("OK:"), "{stdout}");
    assert!(stdout.contains("safety-0.1.0"), "{stdout}");
    assert!(stdout.contains("kkg-0.4.0"), "{stdout}");
    assert!(stdout.contains("self-contained only"), "{stdout}");
}

#[test]
fn a_tampered_receipt_is_rejected() {
    let (mut bundle, pubkey) = bundle();
    let Some(object) = bundle.receipt.receipt.as_object_mut() else {
        unreachable!("receipt is an object");
    };
    object.insert("seq".to_owned(), serde_json::Value::from(8_u64));
    let scratch = Scratch::new("tampered-receipt");
    let bundle_path = scratch.write("bundle.json", &bundle_json(&bundle));
    let output = run(&bundle_path, &nexus_acp::encode_hex(&pubkey), None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("FAIL:"), "{stderr}");
}

#[test]
fn a_tampered_inclusion_proof_is_rejected() {
    let (mut bundle, pubkey) = bundle();
    let Some(first) = bundle.inclusion.path.first_mut() else {
        unreachable!("the fixture proof has siblings");
    };
    first[0] ^= 0xff;
    let scratch = Scratch::new("tampered-proof");
    let bundle_path = scratch.write("bundle.json", &bundle_json(&bundle));
    let output = run(&bundle_path, &nexus_acp::encode_hex(&pubkey), None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("FAIL:"), "{stderr}");
}

#[test]
fn a_different_embedded_key_is_rejected() {
    let (bundle, _) = bundle();
    let other = TestSigner::new(OTHER_SEED).public_key();
    let scratch = Scratch::new("wrong-key");
    let bundle_path = scratch.write("bundle.json", &bundle_json(&bundle));
    let output = run(&bundle_path, &nexus_acp::encode_hex(&other), None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("FAIL:"), "{stderr}");
}

#[test]
fn anchoring_pins_the_bundle_to_a_trusted_tree_head() {
    let (bundle, pubkey) = bundle();
    let scratch = Scratch::new("anchored");
    let bundle_path = scratch.write("bundle.json", &bundle_json(&bundle));
    let anchored = match serde_json::to_string(&bundle.checkpoint) {
        Ok(json) => json,
        Err(error) => unreachable!("checkpoint must serialize: {error}"),
    };
    let anchored_path = scratch.write("anchored.json", &anchored);
    let output = run(
        &bundle_path,
        &nexus_acp::encode_hex(&pubkey),
        Some(&anchored_path),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "stdout: {stdout}");
    assert!(
        stdout.contains("matches the anchored tree head"),
        "{stdout}"
    );

    let forged = TreeHead {
        tree_size: bundle.checkpoint.tree_size,
        root: [0; 32],
    };
    let forged = match serde_json::to_string(&forged) {
        Ok(json) => json,
        Err(error) => unreachable!("checkpoint must serialize: {error}"),
    };
    let forged_path = scratch.write("forged.json", &forged);
    let output = run(
        &bundle_path,
        &nexus_acp::encode_hex(&pubkey),
        Some(&forged_path),
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("FAIL:"), "{stderr}");
}
