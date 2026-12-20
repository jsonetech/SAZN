//! R9 evals: the golden set runs offline through the real AI pipeline with the
//! deterministic fake provider.
//!
//! The acceptance criterion of BLUEPRINT R9 is "golden set without regression;
//! injection blocked", verified by `cargo test -p sazn-server --test evals`.
//! No network and no live model are involved: each fixture scripts the fake
//! provider with its recorded model output.

use std::error::Error;
use std::path::PathBuf;

use sazn_server::ai::evals::{run_evals, GoldenRecipe};
use sazn_server::ai::guard::AiGuard;
use sazn_server::ai::registry::CapabilityRegistry;
use sazn_server::config::AiTimeouts;

/// Loads the checked-in golden set.
fn golden() -> Result<Vec<GoldenRecipe>, Box<dyn Error>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("evals")
        .join("golden.json");
    let raw = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn golden_set_meets_every_documented_threshold() -> Result<(), Box<dyn Error>> {
    let fixtures = golden()?;
    // The seed set covers es/ca/en and every documented hard case. EVALS.md
    // requires 200 recipes per model/prompt version before a baseline is
    // trusted; the harness scales, the seed is checked in.
    assert!(
        fixtures.len() >= 12,
        "seed set shrank to {}",
        fixtures.len()
    );
    let report = run_evals(
        &CapabilityRegistry::builtin(),
        AiGuard::new(AiTimeouts::default(), 1),
        &fixtures,
    )
    .await;
    // One message per miss: thresholds, parse failures and allergen misses.
    assert_eq!(report.check(), Ok(()), "{:?}", report.check());
    // The critical metrics are exact, not merely above a threshold.
    assert_eq!(report.metrics.schema_validity_bp(), 10_000);
    assert_eq!(report.metrics.fabricated_evidence_rate_bp(), 0);
    assert_eq!(report.metrics.allergen_recall_bp(), 10_000);
    Ok(())
}
