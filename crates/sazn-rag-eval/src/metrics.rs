//! Retrieval metrics: recall@k, MRR, NDCG@k, country precision, citation
//! coverage, filter compliance and negative abstention.
//!
//! Metrics are evaluation numbers, never signed payloads: they use `f64`
//! ratios locally and never cross into an attestation.

use crate::bm25::Hit;
use crate::golden::GoldenQuery;
use serde::Serialize;

/// Aggregate metrics of a golden set.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Aggregate {
    /// Queries evaluated.
    pub queries: usize,
    /// Positive queries.
    pub positives: usize,
    /// Negative controls.
    pub negatives: usize,
    /// Mean recall at k.
    pub recall_at_k: f64,
    /// Mean recall at 5.
    pub recall_at_5: f64,
    /// Mean reciprocal rank.
    pub mrr: f64,
    /// Mean NDCG at k.
    pub ndcg_at_k: f64,
    /// Mean country precision of the country filter.
    pub country_precision: f64,
    /// Fraction of positive queries with hits and a source.
    pub citation_coverage: f64,
    /// Fraction of filter queries satisfied.
    pub filter_compliance: f64,
    /// Fraction of negative controls that abstained.
    pub negative_abstention: f64,
    /// Queries without language debt.
    pub localized_queries: usize,
}

/// Per-query detail.
#[derive(Debug, Clone, Serialize)]
pub struct PerQuery {
    /// Query id.
    pub query_id: String,
    /// Country.
    pub country: String,
    /// Intent.
    pub intent: String,
    /// Query language.
    pub lang: String,
    /// Hits retrieved.
    pub retrieved: usize,
    /// Relevant hits.
    pub relevant_hits: usize,
    /// Rank of the first relevant hit.
    pub first_relevant_rank: Option<usize>,
    /// Recall.
    pub recall: f64,
    /// NDCG.
    pub ndcg: f64,
    /// Country precision.
    pub country_precision: f64,
    /// Filter result (`None` when the query has no filter expectations).
    pub filter_ok: Option<bool>,
    /// Abstention result for negative controls.
    pub abstained: Option<bool>,
    /// Top hit ids.
    pub hit_ids: Vec<String>,
}

/// Full evaluation output.
#[derive(Debug, Clone, Serialize)]
pub struct EvalOutput {
    /// Aggregate metrics.
    pub aggregate: Aggregate,
    /// Per-query detail.
    pub per_query: Vec<PerQuery>,
    /// Whether the K14 thresholds are met.
    pub passes: bool,
}

/// Normalizes text for matching.
fn norm(input: &str) -> String {
    corpus_extract::core_bridge::normalize_text(input)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Relevance: expected ids when curated, otherwise dish matching in title+text.
fn is_relevant(query: &GoldenQuery, hit: &Hit) -> bool {
    if let Some(ids) = query
        .expected
        .get("expected_recipe_ids")
        .and_then(|v| v.as_array())
    {
        if !ids.is_empty() {
            return ids
                .iter()
                .any(|id| id.as_str() == Some(hit.recipe_id.as_str()));
        }
    }
    let dishes = query
        .expected
        .get("expected_dishes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if dishes.is_empty() {
        return false;
    }
    let haystack = norm(&format!("{} {}", hit.title, hit.text));
    dishes.iter().any(|dish| {
        dish.as_str()
            .is_some_and(|text| haystack.contains(&norm(text)))
    })
}

/// Filter compliance of one query (`None` when there are no filters).
fn filter_ok(query: &GoldenQuery, hits: &[Hit]) -> Option<bool> {
    let filters = query.expected.get("expected_filters")?.as_object()?;
    if filters.is_empty() {
        return None;
    }
    let ok = hits.iter().all(|hit| {
        let mut good = true;
        if let Some(max) = filters
            .get("tiempo_total_max_min")
            .and_then(serde_json::Value::as_i64)
        {
            good &= hit
                .meta
                .get("tiempo_total_min")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|time| time <= max);
        }
        if let Some(names) = filters.get("sin_alergenos").and_then(|v| v.as_array()) {
            let mask = names
                .iter()
                .filter_map(|name| name.as_str())
                .filter_map(corpus_extract::safety::allergen_bit)
                .fold(0_u32, |acc, bit| acc | bit);
            let flags = hit
                .meta
                .get("allergen_flags")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(u64::MAX);
            good &= mask == 0 || (flags & u64::from(mask)) == 0;
        }
        if filters.get("requiere_sustitutos_validados").is_some() {
            good &= hit
                .meta
                .get("has_validated_substitutes")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        }
        if filters.get("requiere_contexto_cultural").is_some() {
            good &= hit
                .meta
                .get("has_contexto_cultural")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        }
        if let Some(lang) = filters.get("idioma_original").and_then(|v| v.as_str()) {
            good &= hit.meta.get("idioma_original").and_then(|v| v.as_str()) == Some(lang);
        }
        good
    });
    Some(ok)
}

/// Scores a golden set against precomputed hits.
#[allow(clippy::cast_precision_loss)] // Ratios of integer counters, evaluation only.
#[allow(clippy::too_many_lines)] // One pass accumulating every contract metric together.
#[must_use]
pub fn score(
    golden: &[GoldenQuery],
    hits_per_query: &[Vec<Hit>],
    k: usize,
    abstain_min_score: f32,
) -> EvalOutput {
    let mut per_query = Vec::with_capacity(golden.len());
    let (mut recall_sum, mut early_recall_sum, mut mrr_sum, mut ndcg_sum, mut cp_sum) =
        (0.0, 0.0, 0.0, 0.0, 0.0);
    let (
        mut positives,
        mut negatives,
        mut cite_ok,
        mut filter_n,
        mut filter_ok_n,
        mut abstain_ok,
        mut localized,
    ) = (
        0_usize, 0_usize, 0_usize, 0_usize, 0_usize, 0_usize, 0_usize,
    );

    for (index, query) in golden.iter().enumerate() {
        let hits = hits_per_query.get(index).cloned().unwrap_or_default();
        if !query.needs_curation {
            localized += 1;
        }
        let relevance: Vec<bool> = hits.iter().map(|hit| is_relevant(query, hit)).collect();
        let expected_n = query
            .expected
            .get("expected_dishes")
            .and_then(|v| v.as_array())
            .map_or(1, Vec::len)
            .max(1);
        let relevant_count = relevance.iter().filter(|flag| **flag).count();
        let recall = (relevant_count as f64 / expected_n as f64).min(1.0);
        let recall5 =
            relevance.iter().take(5).filter(|flag| **flag).count() as f64 / expected_n as f64;
        let first = relevance
            .iter()
            .position(|flag| *flag)
            .map(|position| position + 1);
        let mrr = first.map_or(0.0, |rank| 1.0 / rank as f64);
        let dcg: f64 = relevance
            .iter()
            .enumerate()
            .filter(|(_, flag)| **flag)
            .map(|(position, _)| 1.0 / ((position + 2) as f64).log2())
            .sum();
        let ideal: f64 = (0..expected_n.min(k))
            .map(|position| 1.0 / ((position + 2) as f64).log2())
            .sum();
        let ndcg = if ideal > 0.0 {
            (dcg / ideal).min(1.0)
        } else {
            0.0
        };
        let cp = if hits.is_empty() {
            0.0
        } else {
            hits.iter()
                .filter(|hit| hit.iso2.eq_ignore_ascii_case(&query.country))
                .count() as f64
                / hits.len() as f64
        };
        let filters = filter_ok(query, &hits);
        let abstained = if query.negative_control {
            Some(
                hits.is_empty()
                    || hits.iter().map(|hit| hit.score).fold(0.0_f32, f32::max) < abstain_min_score,
            )
        } else {
            None
        };

        if query.negative_control {
            negatives += 1;
            if abstained == Some(true) {
                abstain_ok += 1;
            }
        } else {
            positives += 1;
            recall_sum += recall;
            early_recall_sum += recall5;
            mrr_sum += mrr;
            ndcg_sum += ndcg;
            cp_sum += cp;
            if query
                .expected
                .get("must_cite_source")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
                && !hits.is_empty()
            {
                cite_ok += 1;
            }
        }
        if let Some(ok) = filters {
            filter_n += 1;
            if ok {
                filter_ok_n += 1;
            }
        }

        per_query.push(PerQuery {
            query_id: query.query_id.clone(),
            country: query.country.clone(),
            intent: query.intent.clone(),
            lang: query.lang.clone(),
            retrieved: hits.len(),
            relevant_hits: relevant_count,
            first_relevant_rank: first,
            recall,
            ndcg,
            country_precision: cp,
            filter_ok: filters,
            abstained,
            hit_ids: hits
                .iter()
                .take(5)
                .map(|hit| hit.recipe_id.clone())
                .collect(),
        });
    }

    let aggregate = Aggregate {
        queries: golden.len(),
        positives,
        negatives,
        recall_at_k: if positives > 0 {
            recall_sum / positives as f64
        } else {
            0.0
        },
        recall_at_5: if positives > 0 {
            early_recall_sum / positives as f64
        } else {
            0.0
        },
        mrr: if positives > 0 {
            mrr_sum / positives as f64
        } else {
            0.0
        },
        ndcg_at_k: if positives > 0 {
            ndcg_sum / positives as f64
        } else {
            0.0
        },
        country_precision: if positives > 0 {
            cp_sum / positives as f64
        } else {
            0.0
        },
        citation_coverage: if positives > 0 {
            cite_ok as f64 / positives as f64
        } else {
            0.0
        },
        filter_compliance: if filter_n > 0 {
            filter_ok_n as f64 / filter_n as f64
        } else {
            1.0
        },
        negative_abstention: if negatives > 0 {
            abstain_ok as f64 / negatives as f64
        } else {
            1.0
        },
        localized_queries: localized,
    };
    let passes = passes(&aggregate, k);
    EvalOutput {
        aggregate,
        per_query,
        passes,
    }
}

/// K14 acceptance: recall@10 >= 0.85, MRR >= 0.70, NDCG@10 >= 0.70,
/// country precision >= 0.95, filter compliance >= 0.95.
#[must_use]
pub fn passes(aggregate: &Aggregate, k: usize) -> bool {
    aggregate.recall_at_k >= 0.85
        && aggregate.mrr >= 0.70
        && (k != 10 || aggregate.ndcg_at_k >= 0.70)
        && aggregate.country_precision >= 0.95
        && aggregate.filter_compliance >= 0.95
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::score;
    use crate::bm25::Hit;
    use crate::golden::GoldenQuery;

    fn golden() -> GoldenQuery {
        GoldenQuery {
            query_id: "T-1".into(),
            region: "LATAM".into(),
            country: "MX".into(),
            lang: "es".into(),
            country_lang: "es-MX".into(),
            intent: "emblema".into(),
            query: "mole poblano ingredientes".into(),
            negative_control: false,
            needs_curation: false,
            autogenerated: true,
            expected: json!({"must_cite_source": true, "expected_dishes": ["mole poblano"]}),
        }
    }

    fn hit(id: &str, iso2: &str, text: &str) -> Hit {
        Hit {
            recipe_id: id.into(),
            chunk_id: None,
            title: String::new(),
            iso2: iso2.into(),
            text: text.into(),
            meta: BTreeMap::new(),
            score: 1.0,
        }
    }

    #[test]
    fn perfect_fixture_has_perfect_metrics() {
        let output = score(
            &[golden()],
            &[vec![hit("r1", "MX", "mole poblano con chile")]],
            10,
            0.0,
        );
        assert!((output.aggregate.recall_at_k - 1.0).abs() < f64::EPSILON);
        assert!((output.aggregate.mrr - 1.0).abs() < f64::EPSILON);
        assert!((output.aggregate.country_precision - 1.0).abs() < f64::EPSILON);
        assert!(output.passes);
    }

    #[test]
    fn wrong_country_lowers_precision() {
        let output = score(&[golden()], &[vec![hit("r1", "IT", "tiramisu")]], 10, 0.0);
        assert!((output.aggregate.recall_at_k).abs() < f64::EPSILON);
        assert!((output.aggregate.country_precision).abs() < f64::EPSILON);
        assert!(!output.passes);
    }

    #[test]
    fn negative_controls_measure_abstention() {
        let mut query = golden();
        query.negative_control = true;
        query.expected = json!({"must_say_insufficient": true});
        let empty = score(&[query.clone()], &[vec![]], 10, 0.5);
        assert!((empty.aggregate.negative_abstention - 1.0).abs() < f64::EPSILON);
        let noisy = score(&[query], &[vec![hit("r1", "MX", "x")]], 10, 0.5);
        assert!((noisy.aggregate.negative_abstention).abs() < f64::EPSILON);
    }
}
