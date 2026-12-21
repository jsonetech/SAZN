//! KPI contract: `kpis.toml` as an executable gate.
//!
//! The TOML subset is deliberately small (`[[kpi]]` tables of `key = "value"`
//! pairs) and parsed in-tree: no TOML dependency is declared in the workspace.
//! A KPI is evaluated against the run's metrics snapshot through its
//! `metrica` binding; the free-text `formula` is documentation. A `block` KPI
//! that cannot be evaluated is treated as a failure (`E_KPI_NOT_EVALUABLE`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

/// One KPI definition.
#[derive(Debug, Clone, Default, Serialize)]
pub struct KpiDef {
    /// KPI id (`K1`, `K-LIC`, ...).
    pub id: String,
    /// Human name.
    pub nombre: String,
    /// Documented formula.
    pub formula: String,
    /// Metrics-snapshot key the KPI is evaluated on (defaults to `id`).
    pub metrica: String,
    /// Threshold literal (`>= 3000000`, `<= 0.08`, `== 1.0`).
    pub umbral: String,
    /// `block` or `warn`.
    pub severidad: String,
    /// Phase (`F0..F9` or `continuo`).
    pub fase: String,
}

/// Evaluation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum KpiState {
    /// Threshold met.
    Ok,
    /// Threshold missed.
    Fail,
    /// Metric absent from the snapshot.
    NotEvaluable,
}

/// Result of one KPI.
#[derive(Debug, Clone, Serialize)]
pub struct KpiResult {
    /// KPI id.
    pub id: String,
    /// Metrics key.
    pub metrica: String,
    /// Threshold literal.
    pub umbral: String,
    /// Observed value (absent when not evaluable).
    pub valor: Option<f64>,
    /// State.
    pub estado: KpiState,
    /// Severity.
    pub severidad: String,
    /// Phase.
    pub fase: String,
}

/// Parses the TOML subset.
#[must_use]
pub fn parse_kpis(raw: &str) -> Vec<KpiDef> {
    let mut out: Vec<KpiDef> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "[[kpi]]" {
            out.push(KpiDef::default());
            continue;
        }
        let Some(current) = out.last_mut() else {
            continue;
        };
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim().trim_matches('"').to_string();
        match key {
            "id" => current.id = value,
            "nombre" => current.nombre = value,
            "formula" => current.formula = value,
            "metrica" => current.metrica = value,
            "umbral" => current.umbral = value,
            "severidad" => current.severidad = value,
            "fase" => current.fase = value,
            _ => {}
        }
    }
    for kpi in &mut out {
        if kpi.metrica.is_empty() {
            kpi.metrica = kpi.id.clone();
        }
        if kpi.severidad.is_empty() {
            kpi.severidad = "block".to_string();
        }
    }
    out
}

/// Compares a value against a threshold literal.
fn check(value: f64, threshold: &str) -> Option<bool> {
    let threshold = threshold.trim();
    let (operator, rest) = if let Some(rest) = threshold.strip_prefix(">=") {
        (">=", rest)
    } else if let Some(rest) = threshold.strip_prefix("<=") {
        ("<=", rest)
    } else if let Some(rest) = threshold.strip_prefix("==") {
        ("==", rest)
    } else if let Some(rest) = threshold.strip_prefix('>') {
        (">", rest)
    } else if let Some(rest) = threshold.strip_prefix('<') {
        ("<", rest)
    } else {
        ("==", threshold)
    };
    let target: f64 = rest.trim().parse().ok()?;
    Some(match operator {
        ">=" => value >= target,
        "<=" => value <= target,
        ">" => value > target,
        "<" => value < target,
        _ => (value - target).abs() < 1e-9,
    })
}

/// Evaluates every KPI against the metrics snapshot.
#[must_use]
pub fn evaluate(defs: &[KpiDef], metrics: &Value) -> Vec<KpiResult> {
    defs.iter()
        .map(|kpi| {
            let value = metrics.get(&kpi.metrica).and_then(Value::as_f64);
            let (state, valor) = match value {
                Some(value) => match check(value, &kpi.umbral) {
                    Some(true) => (KpiState::Ok, Some(value)),
                    Some(false) => (KpiState::Fail, Some(value)),
                    None => (KpiState::NotEvaluable, None),
                },
                None => (KpiState::NotEvaluable, None),
            };
            KpiResult {
                id: kpi.id.clone(),
                metrica: kpi.metrica.clone(),
                umbral: kpi.umbral.clone(),
                valor,
                estado: state,
                severidad: kpi.severidad.clone(),
                fase: kpi.fase.clone(),
            }
        })
        .collect()
}

/// Whether every `block` KPI passed (a `NotEvaluable` block KPI fails).
#[must_use]
pub fn gate_passed(results: &[KpiResult]) -> bool {
    results
        .iter()
        .filter(|result| result.severidad == "block")
        .all(|result| result.estado == KpiState::Ok)
}

/// Writes the default `kpis.toml` when the run has none.
///
/// # Errors
///
/// Propagates I/O errors.
pub fn ensure_default(path: &Path) -> anyhow::Result<PathBuf> {
    if path.exists() {
        return Ok(path.to_path_buf());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, DEFAULT_KPIS)?;
    Ok(path.to_path_buf())
}

/// Default KPI contract of the corpus pipeline.
pub const DEFAULT_KPIS: &str = r#"# KPI contract of the SAZN corpus pipeline (integer domain).
# Each entry binds an id to a metric of the run snapshot. `formula` documents
# how the metric is computed; `metrica` is the executable binding.

[[kpi]]
id = "K1"
nombre = "Volumen bruto ingerido"
formula = "count(recipes where estado != 'descartada')"
metrica = "K1"
umbral = ">= 3000000"
severidad = "block"
fase = "F8"

[[kpi]]
id = "K10"
nombre = "Chunks RAG"
formula = "count(chunks)"
metrica = "K10"
umbral = ">= 5000000"
severidad = "block"
fase = "F8"

[[kpi]]
id = "K11"
nombre = "Duplicados tras dedupe"
formula = "1 - (dedupe_unicos / dedupe_entrada)"
metrica = "K11"
umbral = "<= 0.08"
severidad = "block"
fase = "F6"

[[kpi]]
id = "K14"
nombre = "Recall@10 híbrido"
formula = "mean(hit_at_10) over golden_set"
metrica = "K14_recall10"
umbral = ">= 0.85"
severidad = "block"
fase = "F8"

[[kpi]]
id = "K-LIC"
nombre = "Cobertura de licencias"
formula = "fuentes_con_license_spdx / fuentes_totales"
metrica = "K-LIC"
umbral = "== 1.0"
severidad = "block"
fase = "F1"

[[kpi]]
id = "K-PII"
nombre = "Entidades PII detectables en el corpus final firmado"
formula = "count(entities) over pii_scan_report(final_signed_corpus)"
metrica = "K-PII"
umbral = "== 0"
severidad = "block"
fase = "F8"

[[kpi]]
id = "K-COST"
nombre = "Coste acumulado del run"
formula = "sum(cost_usd)"
metrica = "K-COST"
umbral = "<= 400"
severidad = "warn"
fase = "continuo"
"#;

/// Counts states for a compact report.
#[must_use]
pub fn counts(results: &[KpiResult]) -> BTreeMap<&'static str, usize> {
    let mut out = BTreeMap::new();
    for result in results {
        let key = match result.estado {
            KpiState::Ok => "ok",
            KpiState::Fail => "fail",
            KpiState::NotEvaluable => "not_evaluable",
        };
        *out.entry(key).or_insert(0) += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{evaluate, gate_passed, parse_kpis, KpiState, DEFAULT_KPIS};

    #[test]
    fn parses_the_default_contract() {
        let defs = parse_kpis(DEFAULT_KPIS);
        assert_eq!(defs.len(), 7);
        let k11 = defs
            .iter()
            .find(|kpi| kpi.id == "K11")
            .unwrap_or_else(|| unreachable!());
        assert_eq!(k11.metrica, "K11");
        assert_eq!(k11.umbral, "<= 0.08");
        assert_eq!(k11.severidad, "block");
    }

    #[test]
    fn evaluates_thresholds() {
        let defs = parse_kpis("[[kpi]]\nid = \"X\"\numbral = \">= 10\"\nseveridad = \"block\"\n[[kpi]]\nid = \"Y\"\numbral = \"== 1.0\"\nseveridad = \"warn\"\n");
        let metrics = json!({"X": 10, "Y": 1.0});
        let results = evaluate(&defs, &metrics);
        assert_eq!(
            results.first().map(|result| result.estado),
            Some(KpiState::Ok)
        );
        assert!(gate_passed(&results));
    }

    #[test]
    fn missing_metric_is_not_evaluable_and_blocks() {
        let defs = parse_kpis("[[kpi]]\nid = \"X\"\numbral = \">= 10\"\nseveridad = \"block\"\n");
        let results = evaluate(&defs, &json!({}));
        assert_eq!(
            results.first().map(|result| result.estado),
            Some(KpiState::NotEvaluable)
        );
        assert!(!gate_passed(&results));
    }

    #[test]
    fn warn_kpi_does_not_block() {
        let defs = parse_kpis("[[kpi]]\nid = \"X\"\numbral = \">= 10\"\nseveridad = \"warn\"\n");
        let results = evaluate(&defs, &json!({"X": 1}));
        assert!(gate_passed(&results));
    }
}
