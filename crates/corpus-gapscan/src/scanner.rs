//! Gap detection engine: coverage x tiers x thresholds -> prioritized frontier.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::countries::{all_home_countries, country_meta, threshold_for, tier_of, variant_of};

/// One row of `informe_cobertura_por_pais.csv`
/// (`iso2,variante,tier,recetas,umbral,deficit,estado`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageRow {
    /// ISO2 country.
    pub iso2: String,
    /// Owning variant.
    pub variante: String,
    /// Tier.
    pub tier: String,
    /// Recipes ingested.
    pub recetas: usize,
    /// Threshold for this country.
    pub umbral: usize,
    /// `umbral - recetas`.
    pub deficit: i64,
    /// `OK`, `DEFICIT` or `VACIO`.
    pub estado: String,
}

/// Parses the coverage CSV (header required, simple fields).
///
/// # Errors
///
/// Returns an error when the header is missing or the file cannot be read.
pub fn read_coverage(path: &std::path::Path) -> anyhow::Result<Vec<CoverageRow>> {
    let raw = std::fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        if index == 0 || line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() < 7 {
            continue;
        }
        rows.push(CoverageRow {
            iso2: fields.first().copied().unwrap_or_default().to_string(),
            variante: fields.get(1).copied().unwrap_or_default().to_string(),
            tier: fields.get(2).copied().unwrap_or_default().to_string(),
            recetas: fields
                .get(3)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            umbral: fields
                .get(4)
                .and_then(|value| value.parse().ok())
                .unwrap_or(20),
            deficit: fields
                .get(5)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            estado: fields.get(6).copied().unwrap_or("DEFICIT").to_string(),
        });
    }
    Ok(rows)
}

/// Serializes coverage rows to the canonical CSV.
#[must_use]
pub fn coverage_csv(rows: &[CoverageRow]) -> String {
    use std::fmt::Write as _;
    let mut csv = String::from("iso2,variante,tier,recetas,umbral,deficit,estado\n");
    for row in rows {
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{}",
            row.iso2, row.variante, row.tier, row.recetas, row.umbral, row.deficit, row.estado
        );
    }
    csv
}

/// One source of the tier manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierSource {
    /// Source id.
    #[serde(alias = "source_id", default)]
    pub fuente_id: String,
    /// Tier A-E.
    #[serde(default = "default_tier")]
    pub tier: String,
    /// Source type.
    #[serde(default)]
    pub tipo: String,
    /// License verdict.
    #[serde(default, alias = "verdict")]
    pub veredicto: String,
    /// Countries the source covers.
    #[serde(default)]
    pub cobertura_paises: Vec<String>,
    /// Estimated volume.
    #[serde(default)]
    pub volumen_estimado: usize,
    /// `activa`, `pausada` or `retirada`.
    #[serde(default = "default_estado")]
    pub estado: String,
}

/// Default tier.
fn default_tier() -> String {
    "A".to_string()
}

/// Default source state.
fn default_estado() -> String {
    "activa".to_string()
}

/// Loads tiers from a manifest-shaped JSON (array or `{"sources": [...]}`).
///
/// # Errors
///
/// Returns an error when the file cannot be read or parsed.
pub fn read_tiers(path: &std::path::Path) -> anyhow::Result<Vec<TierSource>> {
    let raw = std::fs::read_to_string(path)?;
    let value: serde_json::Value = serde_json::from_str(&raw)?;
    if value.is_array() {
        return Ok(serde_json::from_value(value)?);
    }
    let sources = value
        .get("sources")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Array(vec![]));
    Ok(serde_json::from_value(sources)?)
}

/// Category deficits that add query families.
#[derive(Debug, Clone, Copy, Default)]
pub struct CatGap {
    /// Desserts below target.
    pub postres: bool,
    /// Little-known dishes below target.
    pub poco_conocidos: bool,
    /// Safety coverage below target.
    pub seguridad: bool,
}

/// Action recommended for a country.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GapAction {
    /// Score >= 75: directed discovery.
    DescubrimientoDirigido,
    /// Score >= 30: run the frontier.
    EjecutarFrontier,
    /// Score >= 10: widen the crawl.
    AmpliarCrawl,
    /// Score >= 0: review existing sources.
    RevisarFuentesExistentes,
}

impl GapAction {
    /// Literal for reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DescubrimientoDirigido => "DescubrimientoDirigido",
            Self::EjecutarFrontier => "EjecutarFrontier",
            Self::AmpliarCrawl => "AmpliarCrawl",
            Self::RevisarFuentesExistentes => "RevisarFuentesExistentes",
        }
    }

    /// Classification from a priority in basis points (`0..=10_000`).
    #[must_use]
    pub const fn from_priority_bp(priority_bp: u32) -> Self {
        if priority_bp >= 7_500 {
            Self::DescubrimientoDirigido
        } else if priority_bp >= 3_000 {
            Self::EjecutarFrontier
        } else if priority_bp >= 1_000 {
            Self::AmpliarCrawl
        } else {
            Self::RevisarFuentesExistentes
        }
    }
}

/// One prioritized discovery query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FrontierItem {
    /// Deterministic query id.
    pub query_id: String,
    /// Target country.
    pub iso2: String,
    /// Owning variant.
    pub variante: String,
    /// Country tier.
    pub tier: String,
    /// Current recipes.
    pub recetas: usize,
    /// Threshold.
    pub umbral: usize,
    /// Deficit.
    pub deficit: i64,
    /// Query family id.
    pub family: String,
    /// Language of the query.
    pub lang: String,
    /// Query text.
    pub query: String,
    /// Priority in basis points.
    pub priority_bp: u32,
    /// License gate: only a W1 seed may download text.
    pub license_gate: String,
    /// Creation timestamp (provided by the caller for determinism).
    pub created_at: String,
}

/// Gap of one country.
#[derive(Debug, Clone, Serialize)]
pub struct CountryGap {
    /// ISO2.
    pub iso2: String,
    /// Owning variant.
    pub variante: String,
    /// Tier.
    pub tier: String,
    /// Current recipes.
    pub recetas: usize,
    /// Threshold.
    pub umbral: usize,
    /// Deficit.
    pub deficit: i64,
    /// Priority in basis points.
    pub priority_bp: u32,
    /// Recommended action.
    pub accion: GapAction,
    /// Generated queries.
    pub queries: Vec<FrontierItem>,
}

/// Summary per variant.
#[derive(Debug, Clone, Serialize)]
pub struct VariantSummary {
    /// Variant code.
    pub variante: String,
    /// Countries analyzed.
    pub paises: usize,
    /// Countries already at threshold.
    pub paises_ok: usize,
    /// Average priority.
    pub gap_avg_bp: u32,
    /// Frontier queries.
    pub frontier_queries: usize,
    /// Most frequent action.
    pub accion_dominante: String,
}

/// Full report.
#[derive(Debug, Clone, Serialize)]
pub struct GapScanReport {
    /// Run id.
    pub run_id: String,
    /// Timestamp.
    pub timestamp: String,
    /// Countries analyzed.
    pub total_paises: usize,
    /// Countries below threshold.
    pub paises_bajo_umbral: usize,
    /// Countries with priority >= 5000.
    pub paises_criticos: usize,
    /// Average priority.
    pub gap_score_promedio_bp: u32,
    /// Total queries generated.
    pub frontier_total_queries: usize,
    /// Whether the gapscan loop would run again (any country > 1000 bp).
    pub loop_required: bool,
    /// Per-variant summary.
    pub por_variante: Vec<VariantSummary>,
    /// Per-country gaps (sorted by priority desc, then iso2).
    pub gaps: Vec<CountryGap>,
}

/// One query family.
pub struct Family {
    /// Family id.
    pub id: &'static str,
    /// Template with `{c}` (local name), `{e}` (English name) and `{lang}`.
    pub template: &'static str,
}

/// Query families of the discovery engine (contract §21).
pub const FAMILIES: &[Family] = &[
    Family {
        id: "tradicional_local",
        template: "recetas tradicionales {c} filetype:pdf dominio publico",
    },
    Family {
        id: "tradicional_en",
        template: "traditional {e} recipes public domain cookbook pdf",
    },
    Family {
        id: "archive",
        template: "site:archive.org {e} cookbook recipes",
    },
    Family {
        id: "national_library",
        template: "national library {e} digitized cookbooks",
    },
    Family {
        id: "kaggle",
        template: "kaggle dataset recipes {e} cuisine",
    },
    Family {
        id: "huggingface",
        template: "huggingface dataset recipes {e} cuisine",
    },
    Family {
        id: "postres",
        template: "vintage {e} pastry dessert cookbook pdf",
    },
    Family {
        id: "reposteria_local",
        template: "repostería tradicional {c} recetario pdf",
    },
    Family {
        id: "poco_conocido",
        template: "forgotten regional dishes {e} ethnography recipes",
    },
    Family {
        id: "community",
        template: "community cookbook {e} church charity",
    },
    Family {
        id: "seguridad",
        template: "site:fda.gov cooking temperature {e} pdf",
    },
];

/// Countries with a known W1 seed source (license weight 1.0).
const GENERIC_W1: &[&str] = &[
    "MX", "BR", "AR", "PE", "CO", "CL", "ES", "FR", "IT", "DE", "GB", "US", "CA", "CN", "JP", "KR",
    "IN", "ZA", "AU", "NG", "GH", "SN", "ET", "KE", "MA", "EG", "TR", "IR", "SA", "AE", "LB", "TH",
    "VN", "ID", "PH", "MY", "SG", "PL", "SE", "NO", "DK", "FI", "IE", "PT", "GR", "NL", "BE", "AT",
    "CH", "CZ", "HU", "RO", "UA",
];

/// License weight in basis points.
#[must_use]
pub fn licence_weight_bp(iso2: &str) -> u32 {
    if GENERIC_W1.contains(&iso2) {
        10_000
    } else {
        3_000
    }
}

/// Tier weight in basis points.
#[must_use]
pub fn tier_weight_bp(tier: &str) -> u32 {
    match tier {
        "T1" => 10_000,
        "T2" => 6_000,
        _ => 3_000,
    }
}

/// Composite priority: `0.45*deficit + 0.25*tier + 0.20*category + 0.10*license`
/// in basis points.
#[must_use]
pub fn priority_bp(deficit: i64, umbral: usize, tier: &str, cat_w_bp: u32, lic_w_bp: u32) -> u32 {
    let umbral_u64 = u64::try_from(umbral).unwrap_or(1);
    let deficit_u64 = u64::try_from(deficit.max(0)).unwrap_or(0).min(umbral_u64);
    let deficit_norm_bp = if umbral_u64 == 0 {
        0
    } else {
        deficit_u64
            .saturating_mul(10_000)
            .checked_div(umbral_u64)
            .unwrap_or(0)
    };
    let weighted = 45_u64
        .saturating_mul(deficit_norm_bp)
        .saturating_add(25_u64.saturating_mul(u64::from(tier_weight_bp(tier))))
        .saturating_add(20_u64.saturating_mul(u64::from(cat_w_bp)))
        .saturating_add(10_u64.saturating_mul(u64::from(lic_w_bp)));
    u32::try_from(weighted.checked_div(100).unwrap_or(0)).unwrap_or(10_000)
}

/// Hash of a query, first 10 hex chars.
fn query_hash(input: &str) -> String {
    corpus_extract::canonical::sha256_hex(input.as_bytes())
        .chars()
        .take(10)
        .collect()
}

/// Generates the frontier of one country.
#[must_use]
pub fn country_frontier(
    row: &CoverageRow,
    cat: CatGap,
    max_per_country: usize,
    now: &str,
) -> Vec<FrontierItem> {
    let meta = country_meta(&row.iso2);
    let mut families: Vec<&Family> = FAMILIES
        .iter()
        .filter(|family| {
            matches!(
                family.id,
                "tradicional_local" | "tradicional_en" | "archive" | "national_library"
            )
        })
        .collect();
    if cat.postres {
        families.extend(
            FAMILIES
                .iter()
                .filter(|family| matches!(family.id, "postres" | "reposteria_local")),
        );
    }
    if cat.poco_conocidos {
        families.extend(
            FAMILIES
                .iter()
                .filter(|family| matches!(family.id, "poco_conocido" | "community")),
        );
    }
    if cat.seguridad {
        families.extend(FAMILIES.iter().filter(|family| family.id == "seguridad"));
    }
    families.extend(
        FAMILIES
            .iter()
            .filter(|family| matches!(family.id, "kaggle" | "huggingface")),
    );

    let mut seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    families.retain(|family| seen.insert(family.id));

    let active = u8::from(cat.postres) + u8::from(cat.poco_conocidos) + u8::from(cat.seguridad);
    let cat_w_bp = u32::from(active)
        .saturating_mul(10_000)
        .checked_div(3)
        .unwrap_or(0);
    let lic_w_bp = licence_weight_bp(&row.iso2);
    let priority = priority_bp(row.deficit, row.umbral, &row.tier, cat_w_bp, lic_w_bp);

    families
        .into_iter()
        .take(max_per_country)
        .map(|family| {
            let query = family
                .template
                .replace("{c}", meta.local)
                .replace("{e}", meta.en)
                .replace("{lang}", meta.lang);
            FrontierItem {
                query_id: format!("GS-{}-{}-{}", row.variante, row.iso2, query_hash(&query)),
                iso2: row.iso2.clone(),
                variante: row.variante.clone(),
                tier: row.tier.clone(),
                recetas: row.recetas,
                umbral: row.umbral,
                deficit: row.deficit,
                family: family.id.to_string(),
                lang: meta.lang.to_string(),
                query,
                priority_bp: priority,
                license_gate: if lic_w_bp >= 10_000 {
                    "W1_semilla_disponible".to_string()
                } else {
                    "W3_descubrir_y_verificar".to_string()
                },
                created_at: now.to_string(),
            }
        })
        .collect()
}

/// Fills countries absent from the coverage file with empty rows.
#[must_use]
pub fn complete_coverage(rows: &[CoverageRow]) -> Vec<CoverageRow> {
    let mut out = rows.to_vec();
    let present: std::collections::BTreeSet<String> =
        rows.iter().map(|row| row.iso2.clone()).collect();
    for iso2 in all_home_countries() {
        if present.contains(iso2) {
            continue;
        }
        let umbral = threshold_for(iso2);
        out.push(CoverageRow {
            iso2: iso2.to_string(),
            variante: variant_of(iso2).unwrap_or("UNASSIGNED").to_string(),
            tier: tier_of(iso2).to_string(),
            recetas: 0,
            umbral,
            deficit: i64::try_from(umbral).unwrap_or(0),
            estado: "VACIO".to_string(),
        });
    }
    out.sort_by(|left, right| left.iso2.cmp(&right.iso2));
    out
}

/// Runs the gap scan.
#[allow(clippy::too_many_lines)] // One deterministic pass: rows -> gaps -> summaries.
#[must_use]
pub fn run_gapscan(
    coverage: &[CoverageRow],
    tiers: &[TierSource],
    cat: CatGap,
    max_per_country: usize,
    variant_filter: Option<&str>,
    now: &str,
) -> GapScanReport {
    let rows = complete_coverage(coverage);
    let mut gaps: Vec<CountryGap> = Vec::new();

    for row in &rows {
        if let Some(wanted) = variant_filter {
            if !row.variante.eq_ignore_ascii_case(wanted) {
                continue;
            }
        }
        let (queries, priority) = if row.deficit <= 0 {
            (Vec::new(), 0)
        } else {
            let queries = country_frontier(row, cat, max_per_country, now);
            let priority = queries.first().map_or(0, |query| query.priority_bp);
            (queries, priority)
        };
        let available: Vec<String> = tiers
            .iter()
            .filter(|source| {
                source.estado == "activa" && source.cobertura_paises.contains(&row.iso2)
            })
            .map(|source| source.fuente_id.clone())
            .collect();
        gaps.push(CountryGap {
            iso2: row.iso2.clone(),
            variante: row.variante.clone(),
            tier: row.tier.clone(),
            recetas: row.recetas,
            umbral: row.umbral,
            deficit: row.deficit,
            priority_bp: priority,
            accion: GapAction::from_priority_bp(priority),
            queries,
        });
        let _ = available;
    }

    gaps.sort_by(|left, right| {
        right
            .priority_bp
            .cmp(&left.priority_bp)
            .then_with(|| right.deficit.cmp(&left.deficit))
            .then_with(|| left.iso2.cmp(&right.iso2))
    });

    let variants: Vec<VariantSummary> = crate::countries::VARIANTS
        .iter()
        .map(|variant| {
            let subset: Vec<&CountryGap> =
                gaps.iter().filter(|gap| gap.variante == *variant).collect();
            let ok = subset.iter().filter(|gap| gap.priority_bp == 0).count();
            let average = if subset.is_empty() {
                0
            } else {
                let sum: u64 = subset.iter().map(|gap| u64::from(gap.priority_bp)).sum();
                u32::try_from(
                    sum.checked_div(u64::try_from(subset.len()).unwrap_or(1))
                        .unwrap_or(0),
                )
                .unwrap_or(0)
            };
            let queries = subset.iter().map(|gap| gap.queries.len()).sum();
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for gap in &subset {
                *counts.entry(gap.accion.as_str()).or_insert(0) += 1;
            }
            let dominant = counts
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map_or("SinAccion", |(name, _)| name);
            VariantSummary {
                variante: (*variant).to_string(),
                paises: subset.len(),
                paises_ok: ok,
                gap_avg_bp: average,
                frontier_queries: queries,
                accion_dominante: dominant.to_string(),
            }
        })
        .collect();

    let total_queries: usize = gaps.iter().map(|gap| gap.queries.len()).sum();
    let below = gaps.iter().filter(|gap| gap.priority_bp > 0).count();
    let critical = gaps.iter().filter(|gap| gap.priority_bp >= 5_000).count();
    let average = if gaps.is_empty() {
        0
    } else {
        let sum: u64 = gaps.iter().map(|gap| u64::from(gap.priority_bp)).sum();
        u32::try_from(
            sum.checked_div(u64::try_from(gaps.len()).unwrap_or(1))
                .unwrap_or(0),
        )
        .unwrap_or(0)
    };
    let run_id = format!("gap-{}", query_hash(now));

    GapScanReport {
        run_id,
        timestamp: now.to_string(),
        total_paises: gaps.len(),
        paises_bajo_umbral: below,
        paises_criticos: critical,
        gap_score_promedio_bp: average,
        frontier_total_queries: total_queries,
        loop_required: gaps.iter().any(|gap| gap.priority_bp > 1_000),
        por_variante: variants,
        gaps,
    }
}

#[cfg(test)]
mod tests {
    use super::{complete_coverage, priority_bp, read_coverage, run_gapscan, CatGap, CoverageRow};

    const NOW: &str = "2026-12-21T00:00:00Z";

    fn row(iso2: &str, recipes: usize) -> CoverageRow {
        let umbral = super::threshold_for(iso2);
        CoverageRow {
            iso2: iso2.into(),
            variante: super::variant_of(iso2).unwrap_or("LATAM").into(),
            tier: super::tier_of(iso2).into(),
            recetas: recipes,
            umbral,
            deficit: i64::try_from(umbral).unwrap_or(0) - i64::try_from(recipes).unwrap_or(0),
            estado: if recipes >= umbral {
                "OK".into()
            } else {
                "DEFICIT".into()
            },
        }
    }

    #[test]
    fn empty_coverage_still_reports_every_home_country() {
        let rows = complete_coverage(&[]);
        assert_eq!(rows.len(), super::all_home_countries().len());
        assert!(rows
            .iter()
            .all(|row| row.recetas == 0 && row.estado == "VACIO"));
    }

    #[test]
    fn priority_is_monotonic_in_the_deficit() {
        let low = priority_bp(10, 150, "T1", 0, 10_000);
        let high = priority_bp(140, 150, "T1", 0, 10_000);
        assert!(high > low);
        assert!(high <= 10_000);
    }

    #[test]
    fn scan_is_deterministic_and_prioritized() {
        let coverage = vec![row("MX", 10), row("ES", 100), row("PE", 0)];
        let first = run_gapscan(&coverage, &[], CatGap::default(), 8, None, NOW);
        let second = run_gapscan(&coverage, &[], CatGap::default(), 8, None, NOW);
        let first_json = serde_json::to_string(&first.gaps).unwrap_or_default();
        let second_json = serde_json::to_string(&second.gaps).unwrap_or_default();
        assert_eq!(first_json, second_json);
        assert!(first.frontier_total_queries > 0);
        let priorities: Vec<u32> = first.gaps.iter().map(|gap| gap.priority_bp).collect();
        let mut sorted = priorities.clone();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(priorities, sorted);
    }

    #[test]
    fn satisfies_country_filter_and_categories() {
        let coverage = vec![row("NG", 0)];
        let cat = CatGap {
            postres: true,
            poco_conocidos: true,
            seguridad: true,
        };
        let report = run_gapscan(&coverage, &[], cat, 12, Some("AFRICA"), NOW);
        // complete_coverage fills every missing home country of the variant.
        assert_eq!(
            report.total_paises,
            crate::countries::home_countries("AFRICA").len()
        );
        assert!(report.gaps.iter().all(|gap| gap.variante == "AFRICA"));
        let nigeria = report
            .gaps
            .iter()
            .find(|gap| gap.iso2 == "NG")
            .unwrap_or_else(|| unreachable!());
        let families: Vec<&str> = nigeria
            .queries
            .iter()
            .map(|query| query.family.as_str())
            .collect();
        assert!(families.contains(&"postres"));
        assert!(families.contains(&"seguridad"));
        assert!(families.contains(&"tradicional_local"));
    }

    #[test]
    fn coverage_csv_round_trips() {
        let dir = std::env::temp_dir().join("sazn-gapscan-test");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("coverage.csv");
        std::fs::write(
            &path,
            "iso2,variante,tier,recetas,umbral,deficit,estado\nMX,LATAM,T1,10,150,140,DEFICIT\n",
        )
        .ok();
        let rows = read_coverage(&path).unwrap_or_default();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.first().map(|row| row.umbral), Some(150));
        std::fs::remove_dir_all(&dir).ok();
    }
}
