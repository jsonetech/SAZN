//! Writers of the F9 deliverables: frontier, persistent plan, report.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::scanner::{CoverageRow, FrontierItem, GapScanReport};

/// Persistent state of one frontier query (contract E8).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrontierStateEntry {
    /// Attempts so far.
    pub attempts: u32,
    /// `pending`, `in_progress`, `done`, `exhausted` or `blocked`.
    pub status: String,
    /// Last attempt timestamp.
    pub last_tried_at: Option<String>,
}

impl Default for FrontierStateEntry {
    fn default() -> Self {
        Self {
            attempts: 0,
            status: "pending".to_string(),
            last_tried_at: None,
        }
    }
}

/// Writes `frontier.jsonl` and returns the number of queries.
///
/// # Errors
///
/// Propagates I/O and serialization errors.
pub fn write_frontier(items: &[FrontierItem], dir: &Path) -> anyhow::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let mut out = String::new();
    for item in items {
        out.push_str(&serde_json::to_string(item)?);
        out.push('\n');
    }
    std::fs::write(dir.join("frontier.jsonl"), out)?;
    Ok(items.len())
}

/// Merges the frontier into the persistent state and writes
/// `plan_crawling.jsonl` (pending queries, prioritized).
///
/// # Errors
///
/// Propagates I/O and serialization errors.
pub fn write_plan(items: &[FrontierItem], dir: &Path, max_attempts: u32) -> anyhow::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let state_path = dir.join("frontier_state.json");
    let mut state: BTreeMap<String, FrontierStateEntry> = if state_path.exists() {
        serde_json::from_str(&std::fs::read_to_string(&state_path)?)?
    } else {
        BTreeMap::new()
    };
    for item in items {
        state.entry(item.query_id.clone()).or_default();
    }
    let mut plan: Vec<&FrontierItem> = items
        .iter()
        .filter(|item| {
            state
                .get(&item.query_id)
                .is_some_and(|entry| entry.status == "pending" && entry.attempts < max_attempts)
        })
        .collect();
    plan.sort_by(|left, right| {
        right
            .priority_bp
            .cmp(&left.priority_bp)
            .then_with(|| right.deficit.cmp(&left.deficit))
            .then_with(|| left.query.cmp(&right.query))
    });
    let mut out = String::new();
    for item in &plan {
        out.push_str(&serde_json::to_string(item)?);
        out.push('\n');
    }
    std::fs::write(dir.join("plan_crawling.jsonl"), out)?;
    std::fs::write(state_path, serde_json::to_string_pretty(&state)?)?;
    Ok(plan.len())
}

/// Writes `gap_scan_report.json`.
///
/// # Errors
///
/// Propagates I/O and serialization errors.
pub fn write_report(report: &GapScanReport, dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("gap_scan_report.json"),
        serde_json::to_string_pretty(report)?,
    )?;
    Ok(())
}

/// Writes `informe_cobertura_por_pais.csv` (canonical coverage contract).
///
/// # Errors
///
/// Propagates I/O errors.
pub fn write_coverage(rows: &[CoverageRow], dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("informe_cobertura_por_pais.csv"),
        crate::scanner::coverage_csv(rows),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{write_plan, FrontierStateEntry};

    #[test]
    fn plan_respects_the_persistent_state() {
        let dir = std::env::temp_dir().join("sazn-gapscan-plan-test");
        std::fs::create_dir_all(&dir).ok();
        let state = serde_json::json!({"Q1": FrontierStateEntry { attempts: 3, status: "exhausted".into(), last_tried_at: None }});
        std::fs::write(
            dir.join("frontier_state.json"),
            serde_json::to_string(&state).unwrap_or_default(),
        )
        .ok();
        let items = vec![
            crate::scanner::FrontierItem {
                query_id: "Q1".into(),
                iso2: "MX".into(),
                variante: "LATAM".into(),
                tier: "T1".into(),
                recetas: 0,
                umbral: 150,
                deficit: 150,
                family: "archive".into(),
                lang: "es".into(),
                query: "site:archive.org Mexico cookbook recipes".into(),
                priority_bp: 9_000,
                license_gate: "W1_semilla_disponible".into(),
                created_at: "2026-12-21T00:00:00Z".into(),
            },
            crate::scanner::FrontierItem {
                query_id: "Q2".into(),
                iso2: "PE".into(),
                variante: "LATAM".into(),
                tier: "T1".into(),
                recetas: 0,
                umbral: 150,
                deficit: 150,
                family: "archive".into(),
                lang: "es".into(),
                query: "site:archive.org Peru cookbook recipes".into(),
                priority_bp: 8_000,
                license_gate: "W1_semilla_disponible".into(),
                created_at: "2026-12-21T00:00:00Z".into(),
            },
        ];
        let planned = write_plan(&items, &dir, 5).unwrap_or(0);
        assert_eq!(planned, 1);
        let plan = std::fs::read_to_string(dir.join("plan_crawling.jsonl")).unwrap_or_default();
        assert!(plan.contains("\"Q2\""));
        assert!(!plan.contains("\"Q1\""));
        std::fs::remove_dir_all(&dir).ok();
    }
}
