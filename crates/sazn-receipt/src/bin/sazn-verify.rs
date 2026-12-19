//! Third-party bundle verifier (RS-11): verify a SAZN verdict without
//! trusting SAZN and without the repository.
//!
//! The bundle is self-contained evidence: a signed ACP receipt, its Merkle
//! inclusion proof and the tree head it is proven against. This tool needs
//! only the bundle JSON and the signer's Ed25519 public key; an optional
//! anchored checkpoint file additionally ties the bundle to a tree head the
//! verifier already trusts.
//!
//! Usage:
//!
//! ```text
//! sazn-verify <bundle.json> <signer-pubkey-hex> [anchored-checkpoint.json]
//! ```
//!
//! It verifies authorship (the receipt signature against the supplied key)
//! and log position (the inclusion proof against the checkpoint). It does not
//! prove that the evaluation was correct, nor that the operator cannot delete
//! the bundle (TRUST.md §5.1).

use std::error::Error;
use std::io;

use sazn_receipt::merkle::TreeHead;
use sazn_receipt::{VerdictBundle, VerifiedVerdict};

/// Usage line shown when the arguments are wrong.
const USAGE: &str =
    "usage: sazn-verify <bundle.json> <signer-pubkey-hex> [anchored-checkpoint.json]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        report_failure(error.as_ref());
        std::process::exit(1);
    }
}

/// Runs the verification, returning every failure as an error.
fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let (bundle_path, pubkey_hex, checkpoint_path) = match args {
        [bundle, pubkey] => (bundle, pubkey.as_str(), None),
        [bundle, pubkey, checkpoint] => (bundle, pubkey.as_str(), Some(checkpoint.as_str())),
        _ => return Err(invalid_input(USAGE)),
    };

    let bundle: VerdictBundle = serde_json::from_str(&std::fs::read_to_string(bundle_path)?)?;
    let pubkey = parse_pubkey(pubkey_hex)?;

    let (verified, anchored) = match checkpoint_path {
        Some(path) => {
            let anchored: TreeHead = serde_json::from_str(&std::fs::read_to_string(path)?)?;
            (bundle.verify_anchored(&pubkey, &anchored)?, true)
        }
        None => (bundle.verify(&pubkey)?, false),
    };
    report_success(&verified, anchored);
    Ok(())
}

/// Decodes the trusted public key from lowercase hex.
fn parse_pubkey(hex: &str) -> Result<[u8; 32], Box<dyn Error>> {
    let bytes = nexus_acp::decode_hex(hex)?;
    let key: [u8; 32] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| invalid_input("the signer public key must be 32 bytes of hex"))?;
    Ok(key)
}

/// An argument or format error.
fn invalid_input(message: &str) -> Box<dyn Error> {
    Box::new(io::Error::new(
        io::ErrorKind::InvalidInput,
        message.to_owned(),
    ))
}

// The verifier's console output is its CLI contract (same exception as the
// xtask gate report: the workspace denies print_stdout/print_stderr).
#[allow(clippy::print_stdout)]
fn report_success(verified: &VerifiedVerdict, anchored: bool) {
    let attestation = &verified.attestation;
    println!("OK: the verdict is authentic and included in the checkpoint");
    println!("  engine_version: {}", attestation.engine_version);
    println!("  knowledge_version: {}", attestation.knowledge_version);
    println!(
        "  evaluated_at_epoch_s: {}",
        attestation.evaluated_at_epoch_s
    );
    println!(
        "  tally: safe={} warning={} unknown={}",
        attestation.tally.members_safe,
        attestation.tally.members_warning,
        attestation.tally.members_unknown
    );
    println!("  leaf: {}", nexus_acp::encode_hex(&verified.leaf));
    if anchored {
        println!("  checkpoint: matches the anchored tree head");
    } else {
        println!("  checkpoint: self-contained only (pass an anchored head to pin it)");
    }
}

#[allow(clippy::print_stderr)]
fn report_failure(error: &dyn Error) {
    eprintln!("FAIL: {error}");
}
