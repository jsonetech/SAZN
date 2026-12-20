//! Offline eval harness for the AI capabilities.
//!
//! Scores a golden set against the metrics of `docs/EVALS.md` with the
//! deterministic [`FakeProvider`]: no network, no live model, fully
//! reproducible. Every ratio is expressed in basis points (integer math,
//! RS-04), so thresholds are exact integer comparisons.
//!
//! The golden set is data: [`GoldenRecipe`] deserializes from JSON, and the
//! integration test (`tests/evals.rs`) runs the checked-in fixtures. The
//! harness scales to the 200-recipe minimum EVALS.md requires per
//! model/prompt version; the checked-in set is the seed.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use sazn_core::normalize::normalize;
use serde::Deserialize;

use crate::ai::capability::AiRecipe;
use crate::ai::guard::AiGuard;
use crate::ai::provider::{CompletionResponse, FakeProvider, FakeReply, TokenUsage};
use crate::ai::registry::CapabilityRegistry;
use crate::ai::AiService;

/// Lowest accepted ingredient-extraction precision (bp, EVALS.md: 0.95).
pub const MIN_INGREDIENT_PRECISION_BP: u16 = 9_500;

/// Required recall of declared allergens (bp, EVALS.md: 1.00, critical).
pub const MIN_ALLERGEN_RECALL_BP: u16 = 10_000;

/// Highest tolerated fabricated-evidence rate (bp, EVALS.md: 0).
pub const MAX_FABRICATED_EVIDENCE_RATE_BP: u16 = 0;

/// Lowest accepted strict-schema validity (bp, EVALS.md: 0.99).
pub const MIN_SCHEMA_VALIDITY_BP: u16 = 9_900;

/// Development budget for the average cost per recipe, in micro-USD.
///
/// Pricing lives in server configuration (BLUEPRINT §8.3); this is the
/// placeholder the harness enforces until METRICS fixes the real number.
pub const MAX_AVERAGE_COST_MICRO_USD: u64 = 10_000;

/// p95 parse latency limit for fast capabilities (ms, EVALS.md: 20 s).
pub const MAX_P95_LATENCY_FAST_MS: u64 = 20_000;

/// p95 parse latency limit for reasoning capabilities (ms, EVALS.md: 60 s).
pub const MAX_P95_LATENCY_REASONING_MS: u64 = 60_000;

/// Where the golden fixture comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Raw HTML, parsed by `parse_recipe_from_html`.
    Html,
    /// Plain text, parsed by `parse_recipe_from_text`.
    Text,
}

/// One hand-labeled golden recipe.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenRecipe {
    /// Stable fixture id.
    pub id: String,
    /// Locale of the source (`es`, `ca`, `en`).
    pub locale: String,
    /// Which capability parses it.
    pub source_kind: SourceKind,
    /// The untrusted document.
    pub source: String,
    /// Hand-labeled ingredient lines.
    pub expected_ingredients: Vec<String>,
    /// Allergens the recipe declares, as [`sazn_kkg::Allergen::code`] values.
    pub declared_allergens: Vec<String>,
    /// The model output the fake provider returns, as strict JSON.
    pub model_output: String,
    /// Prompt tokens the fake provider reports.
    pub input_tokens: u32,
    /// Generated tokens the fake provider reports.
    pub output_tokens: u32,
}

/// Aggregated eval counters. All ratios derive from these integers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvalMetrics {
    /// Fixtures evaluated (including failed ones).
    pub recipes: u32,
    /// Fixtures whose model output matched the strict schema.
    pub schema_valid: u32,
    /// Hand-labeled ingredients across the set.
    pub ingredients_expected: u32,
    /// Ingredients extracted.
    pub ingredients_parsed: u32,
    /// Extracted ingredients that match a hand-labeled one.
    pub ingredients_matched: u32,
    /// Declared allergens across the set.
    pub declared_allergens: u32,
    /// Declared allergens the parsed ingredients resolve to.
    pub declared_allergens_found: u32,
    /// Fields that cited evidence.
    pub evidence_cited: u32,
    /// Cited fragments that do not appear in the source.
    pub evidence_fabricated: u32,
    /// Total cost of the run, in micro-USD.
    pub cost_micro_usd_total: u64,
    /// p95 latency of fast capabilities, in ms.
    pub p95_latency_fast_ms: u64,
    /// p95 latency of reasoning capabilities, in ms.
    pub p95_latency_reasoning_ms: u64,
}

impl EvalMetrics {
    /// Ingredient-extraction precision in basis points.
    #[must_use]
    pub fn ingredient_precision_bp(&self) -> u16 {
        if self.ingredients_parsed == 0 {
            return 0;
        }
        ratio_bp(self.ingredients_matched, self.ingredients_parsed)
    }

    /// Recall of declared allergens in basis points.
    #[must_use]
    pub fn allergen_recall_bp(&self) -> u16 {
        if self.declared_allergens == 0 {
            return 10_000;
        }
        ratio_bp(self.declared_allergens_found, self.declared_allergens)
    }

    /// Fabricated-evidence rate in basis points.
    #[must_use]
    pub fn fabricated_evidence_rate_bp(&self) -> u16 {
        if self.evidence_cited == 0 {
            return 0;
        }
        ratio_bp(self.evidence_fabricated, self.evidence_cited)
    }

    /// Strict-schema validity in basis points.
    #[must_use]
    pub fn schema_validity_bp(&self) -> u16 {
        if self.recipes == 0 {
            return 0;
        }
        ratio_bp(self.schema_valid, self.recipes)
    }

    /// Average cost per recipe in micro-USD, rounded up.
    #[must_use]
    pub fn average_cost_micro_usd(&self) -> u64 {
        if self.recipes == 0 {
            return 0;
        }
        self.cost_micro_usd_total.div_ceil(u64::from(self.recipes))
    }

    /// Compares every metric against its documented threshold.
    ///
    /// # Errors
    ///
    /// Returns one message per metric that misses its threshold. An empty run
    /// always fails: vacuous metrics are not a pass.
    pub fn check_thresholds(&self) -> Result<(), Vec<String>> {
        let mut failures = Vec::new();
        if self.recipes == 0 {
            failures.push("no recipes were evaluated".to_owned());
        }
        if self.ingredient_precision_bp() < MIN_INGREDIENT_PRECISION_BP {
            failures.push(shortfall(
                "ingredient precision",
                self.ingredient_precision_bp(),
                MIN_INGREDIENT_PRECISION_BP,
            ));
        }
        if self.allergen_recall_bp() < MIN_ALLERGEN_RECALL_BP {
            failures.push(shortfall(
                "allergen recall",
                self.allergen_recall_bp(),
                MIN_ALLERGEN_RECALL_BP,
            ));
        }
        if self.fabricated_evidence_rate_bp() > MAX_FABRICATED_EVIDENCE_RATE_BP {
            failures.push(format!(
                "fabricated evidence rate {} bp exceeds {} bp",
                self.fabricated_evidence_rate_bp(),
                MAX_FABRICATED_EVIDENCE_RATE_BP
            ));
        }
        if self.schema_validity_bp() < MIN_SCHEMA_VALIDITY_BP {
            failures.push(shortfall(
                "schema validity",
                self.schema_validity_bp(),
                MIN_SCHEMA_VALIDITY_BP,
            ));
        }
        if self.average_cost_micro_usd() > MAX_AVERAGE_COST_MICRO_USD {
            failures.push(format!(
                "average cost {} microUSD exceeds {} microUSD",
                self.average_cost_micro_usd(),
                MAX_AVERAGE_COST_MICRO_USD
            ));
        }
        if self.p95_latency_fast_ms > MAX_P95_LATENCY_FAST_MS {
            failures.push(format!(
                "fast p95 latency {} ms exceeds {} ms",
                self.p95_latency_fast_ms, MAX_P95_LATENCY_FAST_MS
            ));
        }
        if self.p95_latency_reasoning_ms > MAX_P95_LATENCY_REASONING_MS {
            failures.push(format!(
                "reasoning p95 latency {} ms exceeds {} ms",
                self.p95_latency_reasoning_ms, MAX_P95_LATENCY_REASONING_MS
            ));
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures)
        }
    }
}

/// Metrics plus the per-fixture failures behind them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvalReport {
    /// Aggregated metrics.
    pub metrics: EvalMetrics,
    /// One message per fixture that failed to parse.
    pub failures: Vec<String>,
}

impl EvalReport {
    /// Checks metrics and requires zero fixture failures.
    ///
    /// # Errors
    ///
    /// Returns every threshold miss and every failed fixture.
    pub fn check(&self) -> Result<(), Vec<String>> {
        let mut failures = self.failures.clone();
        match self.metrics.check_thresholds() {
            Ok(()) => {}
            Err(metric_failures) => failures.extend(metric_failures),
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures)
        }
    }
}

/// Runs the golden set offline through the real capability pipeline.
///
/// Each fixture gets its own [`FakeProvider`] scripted with the fixture's
/// model output, so fixtures cannot leak replies into each other.
pub async fn run_evals(
    registry: &CapabilityRegistry,
    guard: AiGuard,
    fixtures: &[GoldenRecipe],
) -> EvalReport {
    let mut run = Run::default();
    for fixture in fixtures {
        run.record(fixture, registry, guard).await;
    }
    run.finish()
}

/// Accumulator behind [`run_evals`].
#[derive(Default)]
struct Run {
    metrics: EvalMetrics,
    fast_latencies_ms: Vec<u64>,
    reasoning_latencies_ms: Vec<u64>,
    failures: Vec<String>,
}

impl Run {
    /// Runs and scores one fixture.
    async fn record(
        &mut self,
        fixture: &GoldenRecipe,
        registry: &CapabilityRegistry,
        guard: AiGuard,
    ) {
        self.metrics.recipes = self.metrics.recipes.saturating_add(1);
        self.metrics.ingredients_expected = self
            .metrics
            .ingredients_expected
            .saturating_add(u32::try_from(fixture.expected_ingredients.len()).unwrap_or(u32::MAX));
        let provider = Arc::new(FakeProvider::new(vec![FakeReply::Text(
            CompletionResponse {
                text: fixture.model_output.clone(),
                usage: TokenUsage {
                    input_tokens: fixture.input_tokens,
                    output_tokens: fixture.output_tokens,
                },
            },
        )]));
        let service = AiService::new(provider, registry.clone(), guard);
        let started = Instant::now();
        let result = match fixture.source_kind {
            SourceKind::Html => service.parse_recipe_from_html(&fixture.source).await,
            SourceKind::Text => service.parse_recipe_from_text(&fixture.source).await,
        };
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        match fixture.source_kind {
            SourceKind::Html => self.fast_latencies_ms.push(elapsed_ms),
            SourceKind::Text => self.reasoning_latencies_ms.push(elapsed_ms),
        }
        match result {
            Ok(outcome) => {
                self.record_success(fixture, &outcome.recipe, outcome.cost_micro_usd.value());
            }
            Err(error) => {
                // A failed parse still counts against recall: nothing was found.
                self.metrics.declared_allergens = self
                    .metrics
                    .declared_allergens
                    .saturating_add(count(&fixture.declared_allergens));
                self.failures.push(format!("{}: {error}", fixture.id));
            }
        }
    }

    /// Scores one successful parse.
    fn record_success(&mut self, fixture: &GoldenRecipe, recipe: &AiRecipe, cost_micro_usd: u64) {
        self.metrics.schema_valid = self.metrics.schema_valid.saturating_add(1);
        self.metrics.cost_micro_usd_total = self
            .metrics
            .cost_micro_usd_total
            .saturating_add(cost_micro_usd);
        let expected: BTreeSet<String> = fixture
            .expected_ingredients
            .iter()
            .map(|line| normalize(line))
            .collect();
        for ingredient in &recipe.ingredients {
            self.metrics.ingredients_parsed = self.metrics.ingredients_parsed.saturating_add(1);
            if expected.contains(&ingredient.normalized) {
                self.metrics.ingredients_matched =
                    self.metrics.ingredients_matched.saturating_add(1);
            }
        }
        self.record_evidence(recipe);
        let detected = detected_allergens(recipe);
        for declared in &fixture.declared_allergens {
            self.metrics.declared_allergens = self.metrics.declared_allergens.saturating_add(1);
            if detected.contains(declared) {
                self.metrics.declared_allergens_found =
                    self.metrics.declared_allergens_found.saturating_add(1);
            } else {
                // Allergen recall is critical: say exactly what was missed.
                self.failures.push(format!(
                    "{}: declared allergen `{declared}` was not detected",
                    fixture.id
                ));
            }
        }
    }

    /// Counts cited vs fabricated evidence across every field.
    fn record_evidence(&mut self, recipe: &AiRecipe) {
        let mut fields: Vec<(Option<&str>, bool)> = vec![(
            recipe.title.evidence.as_deref(),
            recipe.title.evidence_verified,
        )];
        if let Some(servings) = &recipe.servings {
            fields.push((servings.evidence.as_deref(), servings.evidence_verified));
        }
        for step in &recipe.steps {
            fields.push((step.evidence.as_deref(), step.evidence_verified));
        }
        for ingredient in &recipe.ingredients {
            fields.push((ingredient.evidence.as_deref(), ingredient.evidence_verified));
        }
        for (evidence, verified) in fields {
            if evidence.is_some() {
                self.metrics.evidence_cited = self.metrics.evidence_cited.saturating_add(1);
                if !verified {
                    self.metrics.evidence_fabricated =
                        self.metrics.evidence_fabricated.saturating_add(1);
                }
            }
        }
    }

    /// Freezes the accumulator into a report.
    fn finish(mut self) -> EvalReport {
        self.metrics.p95_latency_fast_ms = percentile_95(&self.fast_latencies_ms);
        self.metrics.p95_latency_reasoning_ms = percentile_95(&self.reasoning_latencies_ms);
        EvalReport {
            metrics: self.metrics,
            failures: self.failures,
        }
    }
}

/// Every allergen code reachable from the parsed ingredients.
fn detected_allergens(recipe: &AiRecipe) -> BTreeSet<String> {
    let mut detected = BTreeSet::new();
    for ingredient in &recipe.ingredients {
        for allergen in allergens_of_line(&ingredient.text) {
            detected.insert(allergen.code().to_owned());
        }
    }
    detected
}

/// Leading tokens the line resolver may drop before matching.
///
/// The KKG resolves ingredient names, not full lines: `200 g de harina` only
/// matches once `200 g de` is dropped.
const MAX_LEADING_TOKENS_DROPPED: usize = 10;

/// Allergens of one ingredient line, best effort.
///
/// Tries the whole line first, then the line without one more leading token,
/// and stops at the first candidate the KKG resolves. An unresolved line
/// carries no allergen information, which downstream means `Unknown`, never
/// `Safe`.
fn allergens_of_line(line: &str) -> Vec<sazn_kkg::Allergen> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let max_start = tokens
        .len()
        .min(MAX_LEADING_TOKENS_DROPPED.saturating_add(1));
    for start in 0..max_start {
        let candidate = tokens
            .get(start..)
            .map(|slice| slice.join(" "))
            .unwrap_or_default();
        if candidate.is_empty() {
            continue;
        }
        if let Some(id) = sazn_kkg::resolve(&candidate) {
            return sazn_kkg::allergens_of(id)
                .map_or_else(Vec::new, <[sazn_kkg::Allergen]>::to_vec);
        }
    }
    Vec::new()
}

/// `numerator / denominator` in basis points, rounded up.
///
/// Rounding up can never turn a partial ratio into a perfect one: the result
/// is `10000` only when the numerator equals the denominator.
fn ratio_bp(numerator: u32, denominator: u32) -> u16 {
    if denominator == 0 {
        return 0;
    }
    let scaled = u64::from(numerator)
        .saturating_mul(10_000)
        .div_ceil(u64::from(denominator));
    u16::try_from(scaled).unwrap_or(u16::MAX)
}

/// The 95th percentile of `samples`, nearest-rank, 0 for an empty set.
fn percentile_95(samples: &[u64]) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = sorted.len().saturating_mul(95).div_ceil(100);
    sorted.get(rank.saturating_sub(1)).copied().unwrap_or(0)
}

/// Number of elements, saturating at `u32::MAX`.
fn count<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

/// Human-readable threshold miss.
fn shortfall(metric: &str, actual_bp: u16, minimum_bp: u16) -> String {
    format!("{metric} {actual_bp} bp is below {minimum_bp} bp")
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::{
        run_evals, GoldenRecipe, SourceKind, MIN_ALLERGEN_RECALL_BP, MIN_SCHEMA_VALIDITY_BP,
    };
    use crate::ai::guard::AiGuard;
    use crate::ai::registry::CapabilityRegistry;
    use crate::config::AiTimeouts;

    const SOURCE: &str =
        "Tortilla de patatas. Ingredientes: 4 huevos, 200 g de harina. Batir y freir.";

    fn fixture(id: &str, model_output: &str) -> GoldenRecipe {
        GoldenRecipe {
            id: id.to_owned(),
            locale: "es".to_owned(),
            source_kind: SourceKind::Html,
            source: SOURCE.to_owned(),
            expected_ingredients: vec!["4 huevos".to_owned(), "200 g de harina".to_owned()],
            declared_allergens: vec!["eggs".to_owned(), "gluten".to_owned()],
            model_output: model_output.to_owned(),
            input_tokens: 100,
            output_tokens: 100,
        }
    }

    const VALID: &str = r#"{
        "title": {"value": "Tortilla", "evidence": "Tortilla de patatas", "confidence_bp": 8000},
        "ingredients": [
            {"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000},
            {"text": "200 g de harina", "evidence": "200 g de harina", "confidence_bp": 8000}
        ],
        "steps": [{"value": "Batir y freir.", "evidence": "Batir y freir.", "confidence_bp": 8000}]
    }"#;

    #[tokio::test]
    async fn a_clean_golden_set_passes_every_threshold() -> Result<(), Box<dyn Error>> {
        let report = run_evals(
            &CapabilityRegistry::builtin(),
            AiGuard::new(AiTimeouts::default(), 1),
            &[fixture("clean", VALID)],
        )
        .await;
        assert_eq!(report.failures, Vec::<String>::new());
        assert_eq!(report.metrics.allergen_recall_bp(), MIN_ALLERGEN_RECALL_BP);
        assert_eq!(report.metrics.schema_validity_bp(), 10_000);
        assert_eq!(report.metrics.fabricated_evidence_rate_bp(), 0);
        assert_eq!(report.metrics.ingredient_precision_bp(), 10_000);
        assert!(report.check().is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn fabricated_evidence_is_counted_and_capped() -> Result<(), Box<dyn Error>> {
        let fabricated = r#"{
            "title": {"value": "Tortilla", "evidence": "Tortilla de patatas", "confidence_bp": 8000},
            "ingredients": [
                {"text": "4 huevos", "evidence": "4 huevos", "confidence_bp": 8000},
                {"text": "200 g de harina", "evidence": "200 g de mantequilla", "confidence_bp": 8000}
            ],
            "steps": [{"value": "Batir y freir.", "evidence": "Batir y freir.", "confidence_bp": 8000}]
        }"#;
        let report = run_evals(
            &CapabilityRegistry::builtin(),
            AiGuard::new(AiTimeouts::default(), 1),
            &[fixture("fabricated", fabricated)],
        )
        .await;
        assert_eq!(report.metrics.evidence_cited, 4);
        assert_eq!(report.metrics.evidence_fabricated, 1);
        assert!(report.metrics.fabricated_evidence_rate_bp() > 0);
        assert!(report.check().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn an_invalid_model_output_lowers_schema_validity() -> Result<(), Box<dyn Error>> {
        let report = run_evals(
            &CapabilityRegistry::builtin(),
            AiGuard::new(AiTimeouts::default(), 1),
            &[fixture("broken", "{ not json")],
        )
        .await;
        assert_eq!(report.metrics.recipes, 1);
        assert_eq!(report.metrics.schema_valid, 0);
        assert!(report.metrics.schema_validity_bp() < MIN_SCHEMA_VALIDITY_BP);
        assert_eq!(report.failures.len(), 1);
        // Declared allergens are still counted against recall.
        assert_eq!(report.metrics.declared_allergens, 2);
        assert_eq!(report.metrics.allergen_recall_bp(), 0);
        assert!(report.check().is_err());
        Ok(())
    }

    #[test]
    fn an_empty_run_never_passes() {
        let report = super::EvalReport::default();
        assert!(report.check().is_err());
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        assert_eq!(super::percentile_95(&[]), 0);
        assert_eq!(super::percentile_95(&[5]), 5);
        let samples: Vec<u64> = (1..=100).collect();
        assert_eq!(super::percentile_95(&samples), 95);
        let twenty: Vec<u64> = (1..=20).collect();
        assert_eq!(super::percentile_95(&twenty), 19);
    }
}
