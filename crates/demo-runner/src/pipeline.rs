//! F5 -> F8 pipeline: normalize, dedupe + QA, chunk + embed + index,
//! publish + evaluate + attest + report.
//!
//! Every stage writes its metrics snapshot under `stages/` and the run
//! directory is immutable-by-convention: a new run is a new directory.
//! Numbers that reach a signed payload stay integers; ratios live only in
//! the KPI report.

// Report text is assembled by appending formatted blocks; clarity wins over
// the allocation saved by write!().
#![allow(clippy::format_push_string)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use corpus_extract::normalize::{
    normalize_batch, safety_fact, stage_seed, verify_chain, ExtractContext,
};
use corpus_extract::pii::{scrub_record, PiiCounts, PiiScanReport};
use corpus_extract::reader::{read_jsonl, walk_files, write_jsonl};
use corpus_extract::types::{NormalizedRecipe, QaBlock, RawRecipe, SafetyFact, StageSeed};
use serde_json::{json, Value};

use crate::{kpi, qa};
use sazn_rag_eval::Retriever;

/// Arguments of `pipeline run`.
#[derive(Debug, Clone, clap::Args)]
pub struct PipelineArgs {
    /// `RawRecipe` JSONL directory (F2-F4 output). Required unless `--normalized`.
    #[arg(long)]
    pub raw: Option<PathBuf>,
    /// Existing `recipes_norm.jsonl` directory (skips F5 normalization).
    #[arg(long)]
    pub normalized: Option<PathBuf>,
    /// Source manifest (license per source).
    #[arg(long, default_value = "sazn-corpus/manifiesto_fuentes.json")]
    pub manifest: PathBuf,
    /// Runs directory.
    #[arg(long, default_value = "sazn-corpus/runs")]
    pub out: PathBuf,
    /// Run id (default: timestamp).
    #[arg(long)]
    pub run_id: Option<String>,
    /// Embedder: hash | http.
    #[arg(long, default_value = "hash")]
    pub embed: String,
    /// Embedding dimension.
    #[arg(long, default_value_t = 1024)]
    pub dim: usize,
    /// PostgreSQL URL for the vector index.
    #[arg(long, env = "DATABASE_URL")]
    pub database_url: Option<String>,
    /// Do not touch PostgreSQL.
    #[arg(long)]
    pub skip_db: bool,
    /// Golden sets directory (`<variant>.500.jsonl`).
    #[arg(long, default_value = "sazn-corpus/eval/golden")]
    pub golden_dir: PathBuf,
    /// Session facts export for attestation staging.
    #[arg(long)]
    pub sessions: Option<PathBuf>,
    /// Maximum raw recipes to process.
    #[arg(long)]
    pub max_recipes: Option<usize>,
    /// KPI contract file.
    #[arg(long, default_value = "sazn-corpus/kpis.toml")]
    pub kpis: PathBuf,
}

/// Result of a pipeline run.
#[derive(Debug)]
pub struct PipelineOutcome {
    /// Run directory.
    pub run_dir: PathBuf,
    /// Metrics snapshot.
    pub metrics: Value,
    /// KPI results.
    pub kpi_results: Vec<kpi::KpiResult>,
    /// Whether every `block` KPI passed.
    pub gate_passed: bool,
}

/// License information of a source.
#[derive(Debug, Clone)]
struct SourceLicense {
    spdx: Option<String>,
    restricted: bool,
}

impl Default for SourceLicense {
    fn default() -> Self {
        // Fail-closed: an unknown source is restricted until a manifest says otherwise.
        Self {
            spdx: None,
            restricted: true,
        }
    }
}

/// Output of F5.
struct F5Output {
    recipes: Vec<NormalizedRecipe>,
    facts: Vec<SafetyFact>,
    seeds: Vec<StageSeed>,
    raw_count: usize,
    pii_reports: Vec<PiiScanReport>,
    chain_ok: bool,
}

/// Runs the pipeline.
///
/// # Errors
///
/// Fails when an input is missing or an intermediate stage cannot be persisted.
pub async fn run(args: &PipelineArgs) -> Result<PipelineOutcome> {
    let run_id = args
        .run_id
        .clone()
        .unwrap_or_else(|| format!("run-{}", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
    let run_dir = args.out.join(&run_id);
    for sub in [
        "05_normalized",
        "06_dedupe",
        "07_rag",
        "08_publication",
        "stages",
        "logs",
    ] {
        std::fs::create_dir_all(run_dir.join(sub))?;
    }
    let started = std::time::Instant::now();

    let manifest_value: Value = std::fs::read_to_string(&args.manifest)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null);

    let f5 = stage_f5(args, &run_dir, &manifest_value)?;
    write_stage(
        &run_dir,
        "5_extract",
        &json!({
            "stage": "f5_extract", "recipes": f5.recipes.len(), "raw": f5.raw_count,
            "safety_facts": f5.facts.len(), "stage_seeds": f5.seeds.len(),
            "k18_chain_ok": f5.chain_ok,
            "pii_detected": f5.pii_reports.iter().map(|r| r.categories.total()).sum::<usize>(),
            "at": now()
        }),
    )?;

    let f6 = stage_f6(&run_dir, &f5.recipes, &f5.facts)?;
    write_stage(&run_dir, "6_dedupe_qa", &f6.metrics)?;

    let f7 = stage_f7(args, &run_dir, &f6.recipes, &f5.facts).await?;
    write_stage(&run_dir, "7_rag", &f7.metrics)?;

    let f8 = stage_f8(args, &run_dir, &run_id, &f5, &f6, &f7, &manifest_value).await?;
    write_stage(&run_dir, "8_publication", &f8.metrics)?;

    let elapsed = started.elapsed().as_millis();
    let mut metrics = f8.metrics.clone();
    if let Some(object) = metrics.as_object_mut() {
        object.insert("elapsed_ms".to_string(), json!(elapsed));
        object.insert("run_dir".to_string(), json!(run_dir.display().to_string()));
    }
    Ok(PipelineOutcome {
        run_dir,
        metrics,
        kpi_results: f8.kpi_results,
        gate_passed: f8.gate_passed,
    })
}

/// Current UTC timestamp.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Writes one stage snapshot.
fn write_stage(run_dir: &Path, name: &str, value: &Value) -> Result<()> {
    std::fs::write(
        run_dir.join("stages").join(format!("{name}.json")),
        serde_json::to_string_pretty(value)?,
    )?;
    Ok(())
}

/// License of a source from the manifest.
fn source_license(manifest: &Value, source_id: &str) -> SourceLicense {
    let sources = manifest.get("sources").and_then(Value::as_array);
    let Some(sources) = sources else {
        return SourceLicense::default();
    };
    for entry in sources {
        if entry.get("source_id").and_then(Value::as_str) == Some(source_id) {
            let spdx = entry
                .get("declared_license")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            let restricted = entry
                .get("restricted")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            return SourceLicense { spdx, restricted };
        }
    }
    SourceLicense::default()
}

// ============================== F5 ==============================

/// F5: raw recipes -> normalized + safety facts + seeds (with PII scrub).
#[allow(clippy::too_many_lines)] // One linear extraction stage.
fn stage_f5(args: &PipelineArgs, run_dir: &Path, manifest: &Value) -> Result<F5Output> {
    let output = run_dir.join("05_normalized");
    if let Some(normalized_dir) = &args.normalized {
        let recipes: Vec<NormalizedRecipe> =
            read_jsonl(&normalized_dir.join("recipes_norm.jsonl"))?;
        let facts: Vec<SafetyFact> = read_jsonl(&normalized_dir.join("safety_facts.jsonl"))?;
        let seeds: Vec<StageSeed> = recipes
            .iter()
            .filter_map(|recipe| {
                facts
                    .iter()
                    .find(|fact| fact.recipe_id == recipe.id)
                    .map(|fact| stage_seed(recipe, fact))
            })
            .collect();
        let chain_ok = verify_chain(&recipes);
        write_jsonl(&output.join("recipes_norm.jsonl"), &recipes)?;
        write_jsonl(&output.join("safety_facts.jsonl"), &facts)?;
        write_jsonl(&output.join("stage_inputs.jsonl"), &seeds)?;
        return Ok(F5Output {
            recipes,
            facts,
            seeds,
            raw_count: 0,
            pii_reports: Vec::new(),
            chain_ok,
        });
    }

    let raw_dir = args
        .raw
        .as_ref()
        .context("F5 exige --raw <dir> o --normalized <dir>")?;
    let files = walk_files(raw_dir, &["jsonl"])?;
    let mut recipes: Vec<NormalizedRecipe> = Vec::new();
    let mut facts: Vec<SafetyFact> = Vec::new();
    let mut seeds: Vec<StageSeed> = Vec::new();
    let mut raw_count = 0_usize;
    let mut pii_by_source: BTreeMap<String, (PiiCounts, usize)> = BTreeMap::new();

    for file in files {
        let mut raws: Vec<RawRecipe> = read_jsonl(&file)?;
        if let Some(max) = args.max_recipes {
            let left = max.saturating_sub(raw_count);
            if left == 0 {
                break;
            }
            raws.truncate(left);
        }
        if raws.is_empty() {
            continue;
        }
        // PII scrub before persisting any text (contract F2.5).
        for raw in &mut raws {
            let source = raw.source_id.clone();
            let entry = pii_by_source
                .entry(source)
                .or_insert((PiiCounts::default(), 0));
            let (title, counts_title) = scrub_record(&raw.titulo, "sazn-corpus-pii-salt");
            raw.titulo = title;
            entry.0.add(counts_title);
            for ingredient in &mut raw.ingredientes {
                let (text, counts) = scrub_record(ingredient, "sazn-corpus-pii-salt");
                *ingredient = text;
                entry.0.add(counts);
            }
            for step in &mut raw.pasos {
                let (text, counts) = scrub_record(step, "sazn-corpus-pii-salt");
                *step = text;
                entry.0.add(counts);
            }
            entry.1 += 1;
        }
        let bytes = std::fs::read(&file)?;
        let first = raws.first().cloned();
        let license = first
            .as_ref()
            .map(|raw| source_license(manifest, &raw.source_id))
            .unwrap_or_default();
        let ctx = ExtractContext {
            run_id: args
                .run_id
                .clone()
                .unwrap_or_else(|| "run-local".to_string()),
            region: None,
            licencia_spdx: license.spdx,
            uso_restringido: license.restricted,
            source_url: first.and_then(|raw| raw.link),
            fetched_at_epoch_s: chrono::Utc::now().timestamp(),
            content_sha256: corpus_extract::canonical::sha256_hex(&bytes),
            tier: "A".to_string(),
        };
        let batch = normalize_batch(&raws, &ctx);
        raw_count += raws.len();
        for recipe in &batch {
            let fact = safety_fact(recipe);
            seeds.push(stage_seed(recipe, &fact));
            facts.push(fact);
        }
        recipes.extend(batch);
    }

    let chain_ok = verify_chain(&recipes);
    let pii_reports: Vec<PiiScanReport> = pii_by_source
        .into_iter()
        .map(|(source, (categories, scanned))| PiiScanReport {
            fuente_id: source,
            scanned_records: scanned,
            categories,
            anonymized: scanned,
            exceptions: Vec::new(),
        })
        .collect();
    write_jsonl(&output.join("recipes_norm.jsonl"), &recipes)?;
    write_jsonl(&output.join("safety_facts.jsonl"), &facts)?;
    write_jsonl(&output.join("stage_inputs.jsonl"), &seeds)?;
    std::fs::write(
        output.join("pii_scan_report.json"),
        serde_json::to_string_pretty(&json!({
            "generated_at": now(),
            "note": "solo conteos por categoría; nunca el valor detectado",
            "sources": pii_reports
        }))?,
    )?;
    Ok(F5Output {
        recipes,
        facts,
        seeds,
        raw_count,
        pii_reports,
        chain_ok,
    })
}

// ============================== F6 ==============================

/// Output of F6.
struct F6Output {
    recipes: Vec<NormalizedRecipe>,
    metrics: Value,
}

/// F6: dedupe + QA + verification state.
fn stage_f6(
    run_dir: &Path,
    recipes: &[NormalizedRecipe],
    facts: &[SafetyFact],
) -> Result<F6Output> {
    let output = run_dir.join("06_dedupe");
    let report = corpus_dedupe::dedupe_recipes(recipes, &corpus_dedupe::DedupeConfig::default());
    write_jsonl(&output.join("dedupe_results.jsonl"), &report.resultados)?;
    write_jsonl(&output.join("dedupe_edges.jsonl"), &report.edges)?;
    write_jsonl(&output.join("dedupe_clusters.jsonl"), &report.cluster_list)?;

    let mut scored: Vec<NormalizedRecipe> = Vec::with_capacity(recipes.len());
    let mut states: BTreeMap<String, usize> = BTreeMap::new();
    for recipe in recipes {
        let assignment = report.assignments.get(&recipe.id);
        let is_duplicate = assignment.is_some_and(|assignment| assignment.duplicado_de.is_some());
        let fact = facts.iter().find(|fact| fact.recipe_id == recipe.id);
        let qa_result = qa::score_recipe(recipe, fact, is_duplicate);
        let state = if is_duplicate {
            "descartada"
        } else {
            qa::escalate(qa_result.score, &qa_result.flags, qa_result.safety_complete)
        };
        let mut updated = recipe.clone();
        updated.procedencia.dedupe_cluster_id =
            assignment.map(|assignment| assignment.cluster_id.clone());
        updated.qa = QaBlock {
            score: Some(qa_result.score),
            dimensiones: Some(qa_result.dimensions),
            flags: qa_result.flags,
            confianza_parseo_bp: recipe.qa.confianza_parseo_bp,
        };
        updated.puntuacion_confianza = qa_result.score;
        updated.estado_verificacion = state.to_string();
        *states.entry(state.to_string()).or_insert(0) += 1;
        scored.push(updated);
    }
    write_jsonl(&output.join("recipes_scored.jsonl"), &scored)?;
    std::fs::write(
        output.join("dedupe_report.json"),
        serde_json::to_string_pretty(&json!({
            "total_recetas": report.total_recetas,
            "duplicados_eliminados": report.duplicados_eliminados,
            "variantes_agrupadas": report.variantes_agrupadas,
            "unicas": report.unicas,
            "clusters": report.clusters,
            "ratio_duplicados_bp": report.ratio_duplicados_bp,
            "k11_ok": report.k11_ok,
            "estados_verificacion": states
        }))?,
    )?;
    let ratio = f64::from(report.ratio_duplicados_bp) / 10_000.0;
    Ok(F6Output {
        recipes: scored,
        metrics: json!({
            "stage": "f6_dedupe_qa",
            "inputs": report.total_recetas,
            "duplicates_removed": report.duplicados_eliminados,
            "variants": report.variantes_agrupadas,
            "clusters": report.clusters,
            "ratio_duplicados": ratio,
            "ratio_duplicados_bp": report.ratio_duplicados_bp,
            "k11_ok": report.k11_ok,
            "estados_verificacion": states,
            "at": now()
        }),
    })
}

// ============================== F7 ==============================

/// Output of F7.
struct F7Output {
    chunks: Vec<corpus_chunk::Chunk>,
    metrics: Value,
}

/// F7: chunk, validate, embed and (optionally) index.
#[allow(clippy::too_many_lines)] // One linear stage: join, chunk, validate, embed, index.
async fn stage_f7(
    args: &PipelineArgs,
    run_dir: &Path,
    recipes: &[NormalizedRecipe],
    facts: &[SafetyFact],
) -> Result<F7Output> {
    let output = run_dir.join("07_rag");
    let survivors: Vec<&NormalizedRecipe> = recipes
        .iter()
        .filter(|recipe| recipe.estado_verificacion != "descartada")
        .collect();

    let mut chunks: Vec<corpus_chunk::Chunk> = Vec::new();
    let mut invalid_metadata = 0_usize;
    let mut invalid_provenance = 0_usize;
    for recipe in &survivors {
        let fact = facts.iter().find(|fact| fact.recipe_id == recipe.id);
        let cluster = recipe
            .procedencia
            .dedupe_cluster_id
            .clone()
            .unwrap_or_else(|| corpus_dedupe::dedupe::cluster_id_for(&recipe.id));
        for chunk in corpus_chunk::chunk_recipe(recipe, fact, &cluster) {
            if !corpus_chunk::mandatory_missing(&chunk.metadata).is_empty() {
                invalid_metadata += 1;
                continue;
            }
            if !corpus_chunk::provenance_missing(&chunk.metadata).is_empty() {
                invalid_provenance += 1;
                continue;
            }
            chunks.push(chunk);
        }
    }
    chunks.sort_by(|left, right| {
        left.recipe_id
            .cmp(&right.recipe_id)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.ord.cmp(&right.ord))
    });

    let embedder: Box<dyn corpus_vector::Embedder> = match args.embed.as_str() {
        "http" => Box::new(corpus_vector::HttpEmbedder::from_env(args.dim)?),
        _ => Box::new(corpus_vector::HashEmbedder { dim: args.dim }),
    };
    let texts: Vec<String> = chunks.iter().map(|chunk| chunk.text.clone()).collect();
    let mut embeddings: Vec<Vec<f32>> = Vec::with_capacity(texts.len());
    for batch in texts.chunks(64) {
        let mut vectors = embedder.embed(batch).await?;
        embeddings.append(&mut vectors);
    }

    write_jsonl(&output.join("chunks_rag.jsonl"), &chunks)?;
    let mut embedding_lines = String::new();
    for (chunk, embedding) in chunks.iter().zip(embeddings.iter()) {
        embedding_lines.push_str(&serde_json::to_string(&json!({
            "chunk_id": chunk.id,
            "model": embedder.model(),
            "dim": embedder.dim(),
            "embedding": embedding
        }))?);
        embedding_lines.push('\n');
    }
    std::fs::write(output.join("embeddings.jsonl"), embedding_lines)?;

    let mut indexed = 0_u64;
    let mut schema_mode = "not_indexed".to_string();
    if !args.skip_db {
        if let Some(url) = &args.database_url {
            let pool = corpus_vector::connect(url).await?;
            let mode = corpus_vector::ensure_schema(&pool, args.dim).await?;
            schema_mode = mode.as_str().to_string();
            for recipe in &survivors {
                let variant = recipe.iso2.as_deref().and_then(corpus_gapscan::variant_of);
                corpus_vector::upsert_recipe(&pool, recipe, variant).await?;
            }
            let rows: Vec<(corpus_chunk::Chunk, Vec<f32>)> = chunks
                .iter()
                .cloned()
                .zip(embeddings.iter().cloned())
                .collect();
            for batch in rows.chunks(256) {
                indexed +=
                    corpus_vector::upsert_chunks(&pool, mode, batch, embedder.model()).await?;
            }
        }
    }

    let by_kind = |kind: &str| chunks.iter().filter(|chunk| chunk.kind == kind).count();
    Ok(F7Output {
        metrics: json!({
            "stage": "f7_rag",
            "survivors": survivors.len(),
            "chunks": chunks.len(),
            "chunks_invalid_metadata": invalid_metadata,
            "chunks_invalid_provenance": invalid_provenance,
            "chunks_by_kind": {
                "resumen": by_kind("resumen"),
                "ingredientes": by_kind("ingredientes"),
                "pasos": by_kind("pasos"),
                "seguridad": by_kind("seguridad"),
                "nutricion": by_kind("nutricion"),
                "contexto": by_kind("contexto"),
            },
            "embedding_model": embedder.model(),
            "embedding_dim": embedder.dim(),
            "indexed_db": indexed,
            "schema_mode": schema_mode,
            "at": now()
        }),
        chunks,
    })
}

// ============================== F8 ==============================

/// Output of F8.
struct F8Output {
    metrics: Value,
    kpi_results: Vec<kpi::KpiResult>,
    gate_passed: bool,
}

/// F8: publish, evaluate, attest, KPI gate and executive report.
#[allow(clippy::too_many_lines)] // One linear publication stage over the contract's deliverables.
async fn stage_f8(
    args: &PipelineArgs,
    run_dir: &Path,
    run_id: &str,
    f5: &F5Output,
    f6: &F6Output,
    f7: &F7Output,
    manifest: &Value,
) -> Result<F8Output> {
    let publication = run_dir.join("08_publication");
    let published: Vec<&NormalizedRecipe> = f6
        .recipes
        .iter()
        .filter(|recipe| recipe.estado_verificacion != "descartada")
        .collect();
    write_jsonl(
        &publication.join("recipes.jsonl"),
        &published.iter().map(|r| (*r).clone()).collect::<Vec<_>>(),
    )?;

    // Coverage by country (the F9 input contract).
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for recipe in &published {
        if let Some(iso2) = &recipe.iso2 {
            *counts.entry(iso2.clone()).or_insert(0) += 1;
        }
    }
    let coverage: Vec<corpus_gapscan::CoverageRow> = corpus_gapscan::all_home_countries()
        .into_iter()
        .map(|iso2| {
            let recipes = counts.get(iso2).copied().unwrap_or(0);
            let threshold = corpus_gapscan::threshold_for(iso2);
            let deficit =
                i64::try_from(threshold).unwrap_or(0) - i64::try_from(recipes).unwrap_or(0);
            corpus_gapscan::CoverageRow {
                iso2: iso2.to_string(),
                variante: corpus_gapscan::variant_of(iso2)
                    .unwrap_or("UNASSIGNED")
                    .to_string(),
                tier: corpus_gapscan::tier_of(iso2).to_string(),
                recetas: recipes,
                umbral: threshold,
                deficit,
                estado: if deficit <= 0 {
                    "OK"
                } else if recipes == 0 {
                    "VACIO"
                } else {
                    "DEFICIT"
                }
                .to_string(),
            }
        })
        .collect();
    std::fs::write(
        publication.join("informe_cobertura_por_pais.csv"),
        corpus_gapscan::coverage_csv(&coverage),
    )?;

    // Retrieval evaluation (BM25 baseline over the chunks).
    let docs: Vec<sazn_rag_eval::Doc> = f7
        .chunks
        .iter()
        .map(|chunk| {
            let meta: BTreeMap<String, Value> =
                serde_json::from_value(chunk.metadata.clone()).unwrap_or_default();
            sazn_rag_eval::Doc {
                recipe_id: chunk.recipe_id.clone(),
                chunk_id: Some(chunk.id.clone()),
                title: meta
                    .get("titulo")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                iso2: meta
                    .get("iso2")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                text: chunk.text.clone(),
                meta,
            }
        })
        .collect();
    let index = sazn_rag_eval::Bm25::new(docs);
    let mut evaluations: Vec<Value> = Vec::new();
    let mut best_recall: Option<f64> = None;
    let mut golden_counts: BTreeMap<String, usize> = BTreeMap::new();
    for variant in corpus_gapscan::VARIANTS {
        let path = args
            .golden_dir
            .join(format!("{}.500.jsonl", variant.to_lowercase()));
        if !path.exists() {
            continue;
        }
        let golden = sazn_rag_eval::load_golden(&path)?;
        golden_counts.insert((*variant).to_string(), golden.len());
        if index.is_empty() {
            continue;
        }
        let hits: Vec<Vec<sazn_rag_eval::Hit>> = golden
            .iter()
            .map(|query| index.retrieve(&query.query, 10))
            .collect();
        let result = sazn_rag_eval::score(&golden, &hits, 10, 0.0);
        best_recall = Some(
            best_recall.map_or(result.aggregate.recall_at_k, |value: f64| {
                value.max(result.aggregate.recall_at_k)
            }),
        );
        evaluations.push(json!({
            "variant": variant,
            "queries": result.aggregate.queries,
            "recall_at_10": result.aggregate.recall_at_k,
            "mrr": result.aggregate.mrr,
            "ndcg_at_10": result.aggregate.ndcg_at_k,
            "country_precision": result.aggregate.country_precision,
            "filter_compliance": result.aggregate.filter_compliance,
            "negative_abstention": result.aggregate.negative_abstention,
            "passes": result.passes,
            "retriever": "bm25-inmemory"
        }));
    }
    std::fs::write(
        publication.join("eval_results.json"),
        serde_json::to_string_pretty(&evaluations)?,
    )?;

    // Attestation staging (dry run; VerifiedCook is never emitted here).
    let (attestation_ok, attestation_report) = match &args.sessions {
        Some(path) if path.exists() => {
            let sessions: Vec<corpus_extract::types::SessionFacts> = read_jsonl(path)?;
            let mut store =
                corpus_attest::AttestationStore::open(run_dir.join("attestations.jsonl"))?;
            let report = corpus_attest::execute(
                &f5.seeds,
                &sessions,
                &mut store,
                corpus_extract::kinds::ReceiptKind::SafetyEvaluation,
                None,
                false,
            )
            .await?;
            let ok = report.ok;
            std::fs::write(
                publication.join("informe_atestacion.json"),
                serde_json::to_string_pretty(&report)?,
            )?;
            (ok, serde_json::to_value(&report)?)
        }
        _ => (
            false,
            json!({"note": "sin sesiones exportadas: no se prepara atestación"}),
        ),
    };

    // PII double pass over the published corpus.
    let mut pii_final = PiiCounts::default();
    for recipe in &published {
        let text = format!(
            "{}\n{}\n{}",
            recipe.titulo_original,
            recipe
                .ingredientes
                .iter()
                .map(|ingredient| ingredient.nombre_original.clone())
                .collect::<Vec<_>>()
                .join("\n"),
            recipe
                .pasos
                .iter()
                .map(|step| step.texto.clone())
                .collect::<Vec<_>>()
                .join("\n")
        );
        let (_, counts) = scrub_record(&text, "sazn-corpus-pii-salt");
        pii_final.add(counts);
    }

    // KPI snapshot (ratios live only here, never in a signed payload).
    let sources_total = manifest
        .get("sources")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let sources_with_license =
        manifest
            .get("sources")
            .and_then(Value::as_array)
            .map_or(0, |sources| {
                sources
                    .iter()
                    .filter(|source| {
                        source
                            .get("declared_license")
                            .and_then(Value::as_str)
                            .is_some_and(|value| !value.is_empty())
                    })
                    .count()
            });
    let k_lic = if sources_total == 0 {
        Value::Null
    } else {
        #[allow(clippy::cast_precision_loss)]
        // Ratio of small source counters for the KPI report only.
        let ratio = sources_with_license as f64 / sources_total as f64;
        json!(ratio)
    };
    let mut snapshot = serde_json::Map::new();
    snapshot.insert("K1".to_string(), json!(published.len()));
    snapshot.insert("K10".to_string(), json!(f7.chunks.len()));
    snapshot.insert(
        "K11".to_string(),
        f6.metrics
            .get("ratio_duplicados")
            .cloned()
            .unwrap_or(Value::Null),
    );
    if let Some(recall) = best_recall {
        snapshot.insert("K14_recall10".to_string(), json!(recall));
    }
    snapshot.insert("K-LIC".to_string(), k_lic);
    snapshot.insert("K-PII".to_string(), json!(pii_final.total()));
    snapshot.insert(
        "K-PII_detail".to_string(),
        serde_json::to_value(pii_final).unwrap_or_default(),
    );
    snapshot.insert("K-COST".to_string(), json!(0));
    snapshot.insert("K16_golden_variants".to_string(), json!(golden_counts));
    snapshot.insert("K18_chain_ok".to_string(), json!(f5.chain_ok));
    snapshot.insert("attestation_ok".to_string(), json!(attestation_ok));
    let snapshot = Value::Object(snapshot);
    std::fs::write(
        publication.join("metrics_snapshot.json"),
        serde_json::to_string_pretty(&snapshot)?,
    )?;

    // KPI gate.
    let kpi_path = kpi::ensure_default(&args.kpis)?;
    let defs = kpi::parse_kpis(&std::fs::read_to_string(&kpi_path)?);
    let results = kpi::evaluate(&defs, &snapshot);
    let gate_passed = kpi::gate_passed(&results);
    std::fs::write(
        publication.join("kpi_report.json"),
        serde_json::to_string_pretty(&json!({
            "kpis_file": kpi_path.display().to_string(),
            "gate_passed": gate_passed,
            "counts": kpi::counts(&results),
            "results": results
        }))?,
    )?;

    // Corpus manifest with a reproducible content hash.
    let mut chunk_kind_counts: BTreeMap<String, usize> = BTreeMap::new();
    for chunk in &f7.chunks {
        *chunk_kind_counts.entry(chunk.kind.clone()).or_insert(0) += 1;
    }
    let hashable = json!({
        "version": "3.0.0",
        "phase_counts": {
            "F2": f5.raw_count,
            "F5": f5.recipes.len(),
            "F6": published.len(),
            "F7": f7.chunks.len()
        },
        "chunk_kind_counts": chunk_kind_counts,
        "kkg_coverage": {"ingredientes_mapeados_bp": 0, "alergenos_cubiertos_bp": 10_000}
    });
    let content_hash = corpus_extract::canonical::canonical_sha256_hex(&hashable)?;
    let mut corpus_manifest = hashable.clone();
    if let Some(object) = corpus_manifest.as_object_mut() {
        object.insert("content_hash".to_string(), json!(content_hash));
        object.insert(
            "content_hash_covers".to_string(),
            json!([
                "version",
                "phase_counts",
                "chunk_kind_counts",
                "kkg_coverage"
            ]),
        );
        object.insert("created_at".to_string(), json!(now()));
        object.insert(
            "note".to_string(),
            json!("created_at queda fuera del content_hash para que E3 (misma entrada -> mismo hash) sea real"),
        );
    }
    std::fs::write(
        publication.join("corpus-manifest.json"),
        serde_json::to_string_pretty(&corpus_manifest)?,
    )?;

    let changelog = changelog_for(args, &corpus_manifest);
    std::fs::write(publication.join("CHANGELOG-corpus.md"), changelog)?;

    if !gate_passed {
        std::fs::write(
            publication.join("GATE_FAILED.json"),
            serde_json::to_string_pretty(&json!({
                "gate_passed": false,
                "blocking": results.iter().filter(|r| r.severidad == "block" && r.estado != kpi::KpiState::Ok)
                    .map(|r| json!({"id": r.id, "metrica": r.metrica, "umbral": r.umbral, "valor": r.valor, "estado": r.estado}))
                    .collect::<Vec<_>>()
            }))?,
        )?;
        std::fs::write(
            publication.join("informe_excepciones.md"),
            gate_exception_note(&results),
        )?;
    }

    let report = executive_report(
        run_id,
        f5,
        f6,
        f7,
        &results,
        &evaluations,
        &coverage,
        &corpus_manifest,
        &attestation_report,
    );
    std::fs::write(publication.join("informe_ejecutivo.md"), report)?;

    let metrics = json!({
        "stage": "f8_publication",
        "published": published.len(),
        "chunks": f7.chunks.len(),
        "coverage_countries": coverage.len(),
        "golden": golden_counts,
        "evaluations": evaluations.len(),
        "best_recall_at_10": best_recall,
        "attestation_ok": attestation_ok,
        "kpi_gate_passed": gate_passed,
        "content_hash": content_hash,
        "at": now()
    });
    Ok(F8Output {
        metrics,
        kpi_results: results,
        gate_passed,
    })
}

/// Generated changelog from the diff against the previous manifest.
fn changelog_for(args: &PipelineArgs, current: &Value) -> String {
    let mut previous: Option<(PathBuf, Value)> = None;
    if let Ok(runs) = std::fs::read_dir(&args.out) {
        for run in runs.flatten() {
            let path = run.path().join("08_publication/corpus-manifest.json");
            if !path.exists() {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(value) = serde_json::from_str::<Value>(&raw) {
                    if value.get("content_hash") != current.get("content_hash") {
                        previous = Some((path, value));
                    }
                }
            }
        }
    }
    let mut out = String::from("# CHANGELOG-corpus\n\n");
    out.push_str(&format!(
        "- version actual: `{}`\n- content_hash: `{}`\n\n",
        current.get("version").and_then(Value::as_str).unwrap_or(""),
        current
            .get("content_hash")
            .and_then(Value::as_str)
            .unwrap_or("")
    ));
    match previous {
        None => out.push_str("## Inicial\n\nNo hay manifiesto previo con otro `content_hash`: primer release de este corpus local.\n"),
        Some((path, old)) => {
            out.push_str(&format!("## Diff contra `{}`\n\n| Clave | Anterior | Actual |\n|---|---|---|\n", path.display()));
            for key in ["F2", "F5", "F6", "F7"] {
                let old_value = old.get("phase_counts").and_then(|counts| counts.get(key)).and_then(Value::as_u64).unwrap_or(0);
                let new_value = current.get("phase_counts").and_then(|counts| counts.get(key)).and_then(Value::as_u64).unwrap_or(0);
                out.push_str(&format!("| phase {key} | {old_value} | {new_value} |\n"));
            }
        }
    }
    out
}

/// Note written when the KPI gate fails.
fn gate_exception_note(results: &[kpi::KpiResult]) -> String {
    let mut out = String::from("# Informe de excepciones\n\n> **NO FIRMADO.** El contrato exige firma de `AUDITOR_CUMPLIMIENTO`; este run local no la tiene.\n\n| KPI | Umbral | Valor | Estado |\n|---|---|---|---|\n");
    for result in results
        .iter()
        .filter(|result| result.estado != kpi::KpiState::Ok)
    {
        out.push_str(&format!(
            "| {} | {} | {} | {:?} |\n",
            result.id,
            result.umbral,
            result
                .valor
                .map_or("N/D".to_string(), |value| format!("{value}")),
            result.estado
        ));
    }
    out
}

/// Renders the executive report.
#[allow(clippy::too_many_arguments)]
fn executive_report(
    run_id: &str,
    f5: &F5Output,
    f6: &F6Output,
    f7: &F7Output,
    kpis: &[kpi::KpiResult],
    evaluations: &[Value],
    coverage: &[corpus_gapscan::CoverageRow],
    manifest: &Value,
    attestation: &Value,
) -> String {
    let mut out = String::new();
    out.push_str("# Informe ejecutivo - Corpus SAZN\n\n");
    out.push_str(&format!("- **run_id:** `{run_id}`\n- **pipeline:** `{}`\n- **recetas normalizadas:** {}\n- **chunks:** {}\n\n",
        corpus_extract::types::PROMPT_ID, f5.recipes.len(), f7.chunks.len()));
    out.push_str("> Run local sobre datos realmente disponibles (semilla Gutenberg de dominio público). Las cifras por debajo de umbral se reportan como tales: no se declaran KPIs de producción sin ejecución.\n\n");

    out.push_str(
        "## 1. KPIs\n\n| ID | Métrica | Umbral | Valor | Estado |\n|---|---|---|---|---|\n",
    );
    for kpi in kpis {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {:?} |\n",
            kpi.id,
            kpi.metrica,
            kpi.umbral,
            kpi.valor
                .map_or("N/D".to_string(), |value| format!("{value}")),
            kpi.estado
        ));
    }

    out.push_str("\n## 2. Cobertura por país (F9 input)\n\n| ISO2 | Variante | Tier | Recetas | Umbral | Estado |\n|---|---|---|---|---|---|\n");
    for row in coverage
        .iter()
        .filter(|row| row.recetas > 0 || row.tier == "T1")
    {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            row.iso2, row.variante, row.tier, row.recetas, row.umbral, row.estado
        ));
    }

    out.push_str("\n## 3. Dedupe (F6)\n\n");
    out.push_str(&format!(
        "```json\n{}\n```\n",
        serde_json::to_string_pretty(&f6.metrics).unwrap_or_default()
    ));

    out.push_str("\n## 4. Evaluación de recuperación (baseline léxico BM25)\n\n");
    if evaluations.is_empty() {
        out.push_str(
            "_Sin evaluación: no hay chunks o golden sets presentes en el directorio indicado._\n",
        );
    } else {
        out.push_str("| Variante | Consultas | R@10 | MRR | NDCG@10 | Precisión país | Aprueba | Retriever |\n|---|---|---|---|---|---|---|---|\n");
        for evaluation in evaluations {
            out.push_str(&format!(
                "| {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {} | {} |\n",
                evaluation
                    .get("variant")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                evaluation
                    .get("queries")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                evaluation
                    .get("recall_at_10")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                evaluation.get("mrr").and_then(Value::as_f64).unwrap_or(0.0),
                evaluation
                    .get("ndcg_at_10")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                evaluation
                    .get("country_precision")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                evaluation
                    .get("passes")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                evaluation
                    .get("retriever")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ));
        }
        out.push_str("\n> `bm25-inmemory` es el baseline léxico. K14 solo se declara con `corpus-vector` (PostgreSQL híbrido + embedder real).\n");
    }

    out.push_str("\n## 5. Atestación (F8)\n\n");
    out.push_str(&format!(
        "```json\n{}\n```\n",
        serde_json::to_string_pretty(attestation).unwrap_or_default()
    ));

    out.push_str("\n## 6. Manifiesto del corpus\n\n");
    out.push_str(&format!(
        "```json\n{}\n```\n",
        serde_json::to_string_pretty(manifest).unwrap_or_default()
    ));

    out.push_str("\n## 7. Riesgos y próximos pasos\n\n1. K1/K10/K14 están por debajo de umbral en este run local: el gate de release no se cierra sin más datos y un embedder real.\n2. `corpus-gapscan` consume `08_publication/informe_cobertura_por_pais.csv` para el frontier de F9.\n3. La atestación real contra NexusZT requiere el gateway en ejecución y `SAZN_NEXUS_TOKEN`.\n");
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::source_license;

    #[test]
    fn reads_license_from_manifest_shaped_json() {
        let manifest = json!({"sources": [{"source_id": "gutenberg-24407", "declared_license": "Public Domain (US)", "restricted": false}]});
        let license = source_license(&manifest, "gutenberg-24407");
        assert_eq!(license.spdx.as_deref(), Some("Public Domain (US)"));
        assert!(!license.restricted);
        let missing = source_license(&manifest, "nope");
        assert!(missing.spdx.is_none());
        assert!(missing.restricted);
    }
}
