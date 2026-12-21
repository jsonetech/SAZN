//! Dedupe engine: MinHash/LSH candidates, exact Jaccard confirmation,
//! SimHash title proximity and union-find clusters.
//!
//! Rules (contract §15): exact Jaccard >= 0.90 with the same `iso2` is a
//! duplicate, 0.65-0.90 is a variant (grouped, never removed), and equal
//! content across countries is an international equivalence edge.

use std::collections::{BTreeMap, BTreeSet};

use corpus_extract::types::NormalizedRecipe;
use serde::Serialize;

use crate::canonical::{canonicalize_for_compare, canonicalize_ingredient, shingle_set};
use crate::minhash::{exact_jaccard_bp, LshIndex, MinHasher, NUM_HASHES};
use crate::simhash::{compute as simhash, hamming, SimHashIndex};

/// Dedupe thresholds and knobs, all integer or fixed.
#[derive(Debug, Clone, Copy)]
pub struct DedupeConfig {
    /// Jaccard threshold (basis points) for duplicates.
    pub dup_bp: u32,
    /// Jaccard threshold (basis points) for variants.
    pub variant_bp: u32,
    /// Maximum candidates compared per record.
    pub max_candidates: usize,
    /// Shingle size for steps.
    pub step_shingle: usize,
    /// Shingle size for ingredients.
    pub ingredient_shingle: usize,
}

impl Default for DedupeConfig {
    fn default() -> Self {
        Self {
            dup_bp: 9_000,
            variant_bp: 6_500,
            max_candidates: 64,
            step_shingle: 5,
            ingredient_shingle: 2,
        }
    }
}

/// Classification of one recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DedupeDecision {
    /// No close match.
    Unica,
    /// Grouped as a variant of another recipe.
    Variante,
    /// Removed as a duplicate of a surviving recipe.
    Duplicado,
}

impl DedupeDecision {
    /// Short literal for reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unica => "unica",
            Self::Variante => "variante",
            Self::Duplicado => "duplicado",
        }
    }
}

/// Similarity edge between two recipes.
#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    /// First recipe id.
    pub a: String,
    /// Second recipe id.
    pub b: String,
    /// `duplicado`, `variante` or `equivalencia_internacional`.
    pub kind: &'static str,
    /// Exact Jaccard in basis points.
    pub jaccard_bp: u32,
}

/// Cluster assignment of one recipe.
#[derive(Debug, Clone, Serialize)]
pub struct Assignment {
    /// Surviving recipe this one duplicates, if any.
    pub duplicado_de: Option<String>,
    /// Principal variant this one belongs to, if any.
    pub variante_de: Option<String>,
    /// Cluster id (always present).
    pub cluster_id: String,
    /// Similarity that justified the assignment.
    pub jaccard_bp: u32,
}

/// One cluster of duplicates.
#[derive(Debug, Clone, Serialize)]
pub struct Cluster {
    /// Stable cluster id (`c-xxxxxxxx`).
    pub cluster_id: String,
    /// Surviving member.
    pub survivor: String,
    /// All members, sorted.
    pub members: Vec<String>,
    /// Country of the survivor.
    pub iso2: Option<String>,
    /// Cluster kind.
    pub kind: &'static str,
}

/// Per-recipe dedupe output.
#[derive(Debug, Clone, Serialize)]
pub struct DedupeResult {
    /// Recipe id.
    pub recipe_id: String,
    /// Cluster id.
    pub cluster_id: String,
    /// Principal variant id, when this is a variant.
    pub variante_principal_id: Option<String>,
    /// Duplicate of which survivor.
    pub duplicado_de: Option<String>,
    /// Variant of which principal.
    pub variante_de: Option<String>,
    /// Best exact Jaccard in basis points.
    pub jaccard_bp: u32,
    /// Title SimHash.
    pub simhash_titulo: u64,
    /// Hamming distance to the best title candidate.
    pub hamming_titulo: Option<u32>,
    /// Decision.
    pub decision: DedupeDecision,
    /// Rule that fired.
    pub regla_aplicada: String,
}

/// Aggregate report.
#[derive(Debug, Clone, Serialize)]
pub struct DedupeReport {
    /// Input records.
    pub total_recetas: usize,
    /// Removed duplicates.
    pub duplicados_eliminados: usize,
    /// Grouped variants.
    pub variantes_agrupadas: usize,
    /// Unique records.
    pub unicas: usize,
    /// Clusters (including singletons).
    pub clusters: usize,
    /// Duplicate ratio in basis points.
    pub ratio_duplicados_bp: u32,
    /// K11: ratio <= 8 %.
    pub k11_ok: bool,
    /// Similarity edges.
    pub edges: Vec<Edge>,
    /// Per-recipe assignments.
    pub assignments: BTreeMap<String, Assignment>,
    /// Clusters with more than one member.
    pub cluster_list: Vec<Cluster>,
    /// Per-recipe results, sorted by id.
    pub resultados: Vec<DedupeResult>,
}

/// Precomputed signals of one recipe.
struct Signals {
    id: String,
    title_simhash: u64,
    shingle_set: BTreeSet<u64>,
    signature: Vec<u64>,
    score: i32,
    license_rank: u8,
    title_len: usize,
    iso2: Option<String>,
}

/// Runs dedupe over a batch of normalized recipes.
#[must_use]
#[allow(clippy::too_many_lines)] // One documented pass over the contract's stages; splitting would obscure the order.
pub fn dedupe_recipes(recipes: &[NormalizedRecipe], config: &DedupeConfig) -> DedupeReport {
    // 1) Canonical order by stable id (contract E3).
    let mut ordered: Vec<&NormalizedRecipe> = recipes.iter().collect();
    ordered.sort_by(|left, right| left.id.cmp(&right.id));

    let hasher = MinHasher::new(NUM_HASHES, 0x5A2E_1F3C);
    let signals: Vec<Signals> = ordered
        .iter()
        .map(|recipe| {
            let title_canon = canonicalize_for_compare(&recipe.titulo_normalizado);
            let title_simhash = simhash(&title_canon);
            let mut combined: BTreeSet<u64> = BTreeSet::new();
            let ingredients = recipe
                .ingredientes
                .iter()
                .map(|ingredient| canonicalize_ingredient(&ingredient.nombre_canonico))
                .collect::<Vec<_>>()
                .join(" ");
            combined.extend(shingle_set(&ingredients, config.ingredient_shingle));
            let steps = recipe
                .pasos
                .iter()
                .map(|step| canonicalize_for_compare(&step.texto))
                .collect::<Vec<_>>()
                .join(" ");
            combined.extend(shingle_set(&steps, config.step_shingle));
            let signature = hasher.signature(&combined);
            Signals {
                id: recipe.id.clone(),
                title_simhash,
                shingle_set: combined,
                signature,
                score: recipe.puntuacion_confianza,
                license_rank: license_rank(recipe.licencia_spdx.as_deref()),
                title_len: recipe.titulo_normalizado.chars().count(),
                iso2: recipe.iso2.clone(),
            }
        })
        .collect();

    // 2) Indexes.
    let mut title_index = SimHashIndex::new();
    let mut lsh = LshIndex::new();
    for (index, signal) in signals.iter().enumerate() {
        title_index.insert(signal.title_simhash, index);
        lsh.insert(signal.signature.clone(), index);
    }

    // 3) Candidate pairs with exact confirmation.
    let mut edges: Vec<Edge> = Vec::new();
    let mut best: Vec<Option<(u32, usize, u32)>> = vec![None; signals.len()]; // (jaccard, other, hamming)
    for (index, signal) in signals.iter().enumerate() {
        let mut candidates: BTreeSet<usize> = lsh.query(&signal.signature);
        candidates.extend(title_index.query(signal.title_simhash, 3));
        let mut candidates: Vec<usize> = candidates
            .into_iter()
            .filter(|candidate| *candidate < index)
            .collect();
        if candidates.len() > config.max_candidates {
            candidates.truncate(config.max_candidates);
        }
        for other_index in candidates {
            let Some(other) = signals.get(other_index) else {
                continue;
            };
            let same_iso = match (&signal.iso2, &other.iso2) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => true,
            };
            let jaccard = exact_jaccard_bp(&signal.shingle_set, &other.shingle_set);
            if jaccard < config.variant_bp {
                continue;
            }
            let distance = hamming(signal.title_simhash, other.title_simhash);
            let kind = if jaccard >= config.dup_bp && same_iso {
                "duplicado"
            } else if same_iso {
                "variante"
            } else {
                "equivalencia_internacional"
            };
            edges.push(Edge {
                a: other.id.clone(),
                b: signal.id.clone(),
                kind,
                jaccard_bp: jaccard,
            });
            let slot = best.get_mut(index).and_then(Option::as_mut);
            let replace = match slot {
                Some((current, current_other, _)) => {
                    jaccard > *current || (jaccard == *current && other_index < *current_other)
                }
                None => true,
            };
            if replace {
                if let Some(entry) = best.get_mut(index) {
                    *entry = Some((jaccard, other_index, distance));
                }
            }
        }
    }

    // 4) Union-find over duplicate edges.
    let mut union = UnionFind::new(signals.len());
    for edge in &edges {
        if edge.kind != "duplicado" {
            continue;
        }
        if let (Some(a), Some(b)) = (position(&signals, &edge.a), position(&signals, &edge.b)) {
            union.union(a, b);
        }
    }

    // 5) Groups and survivors.
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..signals.len() {
        groups.entry(union.find(index)).or_default().push(index);
    }

    let mut assignments: BTreeMap<String, Assignment> = BTreeMap::new();
    let mut cluster_list: Vec<Cluster> = Vec::new();
    let mut decisions: BTreeMap<String, DedupeDecision> = BTreeMap::new();

    for members in groups.values() {
        if members.len() < 2 {
            continue;
        }
        let survivor = members
            .iter()
            .copied()
            .max_by(|left, right| {
                let left_key = signals.get(*left).map(survivor_key).unwrap_or_default();
                let right_key = signals.get(*right).map(survivor_key).unwrap_or_default();
                left_key.cmp(&right_key)
            })
            .unwrap_or(0);
        let survivor_id = signals
            .get(survivor)
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let cluster_id = cluster_id_for(&survivor_id);
        for member in members {
            if *member == survivor {
                continue;
            }
            let Some(signal) = signals.get(*member) else {
                continue;
            };
            decisions.insert(signal.id.clone(), DedupeDecision::Duplicado);
            assignments.insert(
                signal.id.clone(),
                Assignment {
                    duplicado_de: Some(survivor_id.clone()),
                    variante_de: None,
                    cluster_id: cluster_id.clone(),
                    jaccard_bp: best
                        .get(*member)
                        .and_then(|entry| *entry)
                        .map_or(0, |(jaccard, _, _)| jaccard),
                },
            );
        }
        assignments
            .entry(survivor_id.clone())
            .or_insert_with(|| Assignment {
                duplicado_de: None,
                variante_de: None,
                cluster_id: cluster_id.clone(),
                jaccard_bp: 10_000,
            });
        cluster_list.push(Cluster {
            cluster_id,
            survivor: survivor_id,
            members: members
                .iter()
                .filter_map(|m| signals.get(*m).map(|s| s.id.clone()))
                .collect(),
            iso2: signals.get(survivor).and_then(|s| s.iso2.clone()),
            kind: "duplicado",
        });
    }

    // 6) Variant edges (never remove).
    for edge in &edges {
        if edge.kind != "variante" {
            continue;
        }
        let (Some(a), Some(b)) = (position(&signals, &edge.a), position(&signals, &edge.b)) else {
            continue;
        };
        let (left_key, right_key) = (
            signals.get(a).map(survivor_key).unwrap_or_default(),
            signals.get(b).map(survivor_key).unwrap_or_default(),
        );
        let (principal, variant) = if left_key >= right_key {
            (a, b)
        } else {
            (b, a)
        };
        let principal_id = signals
            .get(principal)
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let variant_id = signals
            .get(variant)
            .map(|s| s.id.clone())
            .unwrap_or_default();
        if decisions.get(&variant_id) == Some(&DedupeDecision::Duplicado) {
            continue;
        }
        decisions.insert(variant_id.clone(), DedupeDecision::Variante);
        assignments.insert(
            variant_id.clone(),
            Assignment {
                duplicado_de: None,
                variante_de: Some(principal_id.clone()),
                cluster_id: cluster_id_for(&principal_id),
                jaccard_bp: edge.jaccard_bp,
            },
        );
    }

    // 7) Singletons: every recipe gets a cluster id.
    for signal in &signals {
        assignments
            .entry(signal.id.clone())
            .or_insert_with(|| Assignment {
                duplicado_de: None,
                variante_de: None,
                cluster_id: cluster_id_for(&signal.id),
                jaccard_bp: 0,
            });
        decisions
            .entry(signal.id.clone())
            .or_insert(DedupeDecision::Unica);
    }

    // 8) Per-recipe results.
    let resultados: Vec<DedupeResult> = signals
        .iter()
        .enumerate()
        .map(|(index, signal)| {
            let assignment = assignments.get(&signal.id);
            let decision = decisions
                .get(&signal.id)
                .copied()
                .unwrap_or(DedupeDecision::Unica);
            DedupeResult {
                recipe_id: signal.id.clone(),
                cluster_id: assignment.map(|a| a.cluster_id.clone()).unwrap_or_default(),
                variante_principal_id: assignment.and_then(|a| a.variante_de.clone()),
                duplicado_de: assignment.and_then(|a| a.duplicado_de.clone()),
                variante_de: assignment.and_then(|a| a.variante_de.clone()),
                jaccard_bp: assignment.map_or(0, |a| a.jaccard_bp),
                simhash_titulo: signal.title_simhash,
                hamming_titulo: best
                    .get(index)
                    .and_then(|entry| *entry)
                    .map(|(_, _, distance)| distance),
                decision,
                regla_aplicada: rule_for(decision, assignment.map_or(0, |a| a.jaccard_bp)),
            }
        })
        .collect();

    let duplicados = resultados
        .iter()
        .filter(|r| r.decision == DedupeDecision::Duplicado)
        .count();
    let variantes = resultados
        .iter()
        .filter(|r| r.decision == DedupeDecision::Variante)
        .count();
    let unicas = resultados
        .iter()
        .filter(|r| r.decision == DedupeDecision::Unica)
        .count();
    let cluster_total = resultados
        .iter()
        .map(|r| r.cluster_id.clone())
        .collect::<BTreeSet<_>>()
        .len();
    let ratio = u32::try_from(
        duplicados
            .saturating_mul(10_000)
            .checked_div(resultados.len())
            .unwrap_or(0),
    )
    .unwrap_or(0);

    DedupeReport {
        total_recetas: resultados.len(),
        duplicados_eliminados: duplicados,
        variantes_agrupadas: variantes,
        unicas,
        clusters: cluster_total,
        ratio_duplicados_bp: ratio,
        k11_ok: ratio <= 800,
        edges,
        assignments,
        cluster_list,
        resultados,
    }
}

/// Survival key: score, license rank, title length, then smaller id.
fn survivor_key(signal: &Signals) -> (i32, u8, usize, std::cmp::Reverse<String>) {
    (
        signal.score,
        signal.license_rank,
        signal.title_len,
        std::cmp::Reverse(signal.id.clone()),
    )
}

/// Rank of the license for survival: public/open first.
fn license_rank(license: Option<&str>) -> u8 {
    let value = license.unwrap_or("");
    if value.starts_with("CC0")
        || value.contains("Public")
        || value.starts_with("MIT")
        || value.starts_with("Apache")
    {
        2
    } else {
        u8::from(value.contains("NC") || value.contains("ND") || value.contains("Non"))
    }
}

/// Position of a recipe id in the ordered signals.
fn position(signals: &[Signals], id: &str) -> Option<usize> {
    signals.iter().position(|signal| signal.id == id)
}

/// Stable cluster id derived from the principal id.
#[must_use]
pub fn cluster_id_for(id: &str) -> String {
    let hash = corpus_extract::canonical::sha256_hex(id.as_bytes());
    format!("c-{}", hash.chars().take(8).collect::<String>())
}

/// Human rule literal for the report.
fn rule_for(decision: DedupeDecision, jaccard_bp: u32) -> String {
    match decision {
        DedupeDecision::Duplicado => format!("jaccard_bp={jaccard_bp}>=9000+mismo_pais"),
        DedupeDecision::Variante => format!("6500<=jaccard_bp={jaccard_bp}<9000"),
        DedupeDecision::Unica => format!("jaccard_bp={jaccard_bp}<6500_o_sin_candidatos"),
    }
}

/// Deterministic union-find with path halving.
struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(size: usize) -> Self {
        Self {
            parent: (0..size).collect(),
            rank: vec![0; size],
        }
    }

    fn find(&mut self, index: usize) -> usize {
        let mut current = index;
        while let Some(parent) = self.parent.get(current) {
            if *parent == current {
                break;
            }
            current = *parent;
        }
        let root = current;
        let mut current = index;
        while let Some(parent) = self.parent.get(current) {
            if *parent == current {
                break;
            }
            let next = *parent;
            if let Some(slot) = self.parent.get_mut(current) {
                *slot = root;
            }
            current = next;
        }
        root
    }

    fn union(&mut self, left: usize, right: usize) {
        let left_root = self.find(left);
        let right_root = self.find(right);
        if left_root == right_root {
            return;
        }
        let left_rank = self.rank.get(left_root).copied().unwrap_or(0);
        let right_rank = self.rank.get(right_root).copied().unwrap_or(0);
        match left_rank.cmp(&right_rank) {
            std::cmp::Ordering::Less => {
                if let Some(slot) = self.parent.get_mut(left_root) {
                    *slot = right_root;
                }
            }
            std::cmp::Ordering::Greater => {
                if let Some(slot) = self.parent.get_mut(right_root) {
                    *slot = left_root;
                }
            }
            std::cmp::Ordering::Equal => {
                if let Some(slot) = self.parent.get_mut(right_root) {
                    *slot = left_root;
                }
                if let Some(slot) = self.rank.get_mut(left_root) {
                    *slot = slot.saturating_add(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use corpus_extract::types::{
        NormalizedIngredient, NormalizedRecipe, NormalizedStep, NormalizedTimes, NormalizedYield,
        NutritionFacts, Provenance, QaBlock, SafetySummary, SourceRef,
    };

    use super::{dedupe_recipes, DedupeConfig, DedupeDecision};

    fn ingredient(name: &str) -> NormalizedIngredient {
        NormalizedIngredient {
            orden: 1,
            nombre_original: name.into(),
            nombre_canonico: name.into(),
            cantidad_num: Some(100),
            cantidad_den: Some(1),
            cantidad_mg: Some(100_000),
            unidad: Some("g".into()),
            cantidad_original: "100 g".into(),
            unidad_original: "g".into(),
            sistema_original: "metrico".into(),
            fuente_conversion: "sazn-core".into(),
            confianza_mapeo_bp: 9_000,
            alergenos: Vec::new(),
            grupo: "principal".into(),
            es_opcional: false,
        }
    }

    fn step(text: &str) -> NormalizedStep {
        NormalizedStep {
            orden: 1,
            step_index: 0,
            es_obligatorio: true,
            texto: text.into(),
            tecnica: "otro".into(),
            tiempo_min: None,
            temperatura: None,
            senales_sensoriales: Vec::new(),
            punto_critico_seguridad: None,
            confianza_bp: 8_000,
        }
    }

    fn recipe(
        id: &str,
        title: &str,
        ingredients: &[&str],
        steps: &[&str],
        iso2: &str,
    ) -> NormalizedRecipe {
        NormalizedRecipe {
            id: id.into(),
            hash_contenido: "a".repeat(64),
            schema_version: "3.0.0".into(),
            titulo_original: title.into(),
            titulo_normalizado: title.to_lowercase(),
            idioma_original: Some("es".into()),
            pais_hint: Some(iso2.into()),
            iso2: Some(iso2.into()),
            tipo_plato: "comida_casera_diaria".into(),
            categoria_postre: None,
            momento_comida: "comida".into(),
            perfil_conocimiento: "regional_conocido".into(),
            ingredientes: ingredients.iter().map(|name| ingredient(name)).collect(),
            pasos: steps.iter().map(|text| step(text)).collect(),
            declared_steps: steps.len(),
            tiempos: NormalizedTimes::default(),
            rendimiento: NormalizedYield::default(),
            nutricion_por_racion: NutritionFacts::default(),
            etiquetas_dieteticas: Vec::new(),
            alergenos_big14: Vec::new(),
            seguridad_alimentaria: SafetySummary {
                temp_interna_min_millic: Some(74_000),
                veredicto_safety_preeliminar: "CAUTION".into(),
                autoridad_referencia: "USDA FSIS".into(),
                no_disponible: Vec::new(),
                version_reglas: "safety-rules-3.0.0".into(),
            },
            dificultad: "media".into(),
            contexto_cultural: None,
            fuente: SourceRef::default(),
            procedencia: Provenance {
                agente_ingesta: "test".into(),
                pipeline_version: "3.0.0".into(),
                run_id: "run".into(),
                derivation_chain: Vec::new(),
                dedupe_cluster_id: None,
            },
            licencia_spdx: Some("CC-BY-4.0".into()),
            uso_restringido: false,
            estado_verificacion: "cruda".into(),
            puntuacion_confianza: 80,
            qa: QaBlock::default(),
            record_hash: "b".repeat(64),
            prev_record_hash: None,
        }
    }

    #[test]
    fn exact_duplicates_are_merged() {
        let a = recipe(
            "a",
            "Mole poblano",
            &["chile mulato", "chocolate", "almendra"],
            &["asar los chiles", "moler con especias", "cocer con caldo"],
            "MX",
        );
        let b = recipe(
            "b",
            "Mole poblano",
            &["chile mulato", "chocolate", "almendra"],
            &["asar los chiles", "moler con especias", "cocer con caldo"],
            "MX",
        );
        let c = recipe(
            "c",
            "Tiramisu",
            &["mascarpone", "cafe", "huevo"],
            &["batir yemas", "montar claras", "montar capas"],
            "IT",
        );
        let report = dedupe_recipes(&[a, b, c], &DedupeConfig::default());
        assert_eq!(report.duplicados_eliminados, 1);
        assert_eq!(report.cluster_list.len(), 1);
        // 1/3 duplicated = 3333 bp: K11 is a corpus-scale KPI and fails here.
        assert_eq!(report.ratio_duplicados_bp, 3_333);
        assert!(!report.k11_ok);
        let removed = report
            .resultados
            .iter()
            .filter(|r| r.decision == DedupeDecision::Duplicado)
            .count();
        assert_eq!(removed, 1);
    }

    #[test]
    fn different_dishes_are_not_merged() {
        let a = recipe(
            "a",
            "Mole poblano",
            &["chile mulato", "chocolate"],
            &["asar chiles", "moler"],
            "MX",
        );
        let c = recipe(
            "c",
            "Tiramisu",
            &["mascarpone", "cafe"],
            &["batir yemas", "montar"],
            "IT",
        );
        let report = dedupe_recipes(&[a, c], &DedupeConfig::default());
        assert_eq!(report.duplicados_eliminados, 0);
        assert!(report.edges.is_empty());
    }

    #[test]
    fn runs_are_deterministic() {
        let a = recipe(
            "a",
            "Mole poblano",
            &["chile mulato", "chocolate"],
            &["asar chiles", "moler"],
            "MX",
        );
        let b = recipe(
            "b",
            "Mole Poblano",
            &["chile mulato", "chocolate"],
            &["asar chiles", "moler"],
            "MX",
        );
        let first = dedupe_recipes(&[a.clone(), b.clone()], &DedupeConfig::default());
        let second = dedupe_recipes(&[b, a], &DedupeConfig::default());
        assert_eq!(first.duplicados_eliminados, second.duplicados_eliminados);
        assert_eq!(first.assignments.len(), second.assignments.len());
        for (id, assignment) in &first.assignments {
            assert_eq!(
                second.assignments.get(id).map(|a| &a.cluster_id),
                Some(&assignment.cluster_id)
            );
        }
    }

    #[test]
    fn every_recipe_gets_a_cluster() {
        let a = recipe("a", "Mole poblano", &["chile mulato"], &["moler"], "MX");
        let report = dedupe_recipes(&[a], &DedupeConfig::default());
        assert_eq!(report.assignments.len(), 1);
        assert!(report
            .assignments
            .values()
            .all(|assignment| assignment.cluster_id.starts_with("c-")));
    }
}
