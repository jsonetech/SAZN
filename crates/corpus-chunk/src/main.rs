//! `corpus-chunk` CLI: F7 chunking with fail-closed metadata validation.

#![allow(clippy::print_stdout, clippy::needless_pass_by_value)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use corpus_chunk::chunker::{chunk_recipe, mandatory_missing, provenance_missing, Chunk};
use corpus_extract::reader::{read_jsonl, write_jsonl};
use corpus_extract::types::{NormalizedRecipe, SafetyFact};

#[derive(Parser)]
#[command(name = "corpus-chunk", version, about = "SAZN corpus F7: RAG chunking")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate chunks for a normalized recipes JSONL.
    Run(RunArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Input `recipes_norm.jsonl`.
    #[arg(long)]
    input: PathBuf,
    /// Safety facts JSONL (optional but recommended).
    #[arg(long)]
    safety: Option<PathBuf>,
    /// Dedupe results JSONL from F6 (fills `dedupe_cluster_id`).
    #[arg(long)]
    clusters: Option<PathBuf>,
    /// Output directory.
    #[arg(long)]
    output: PathBuf,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Run(args) => run(args),
    }
}

fn run(args: RunArgs) -> anyhow::Result<()> {
    let recipes: Vec<NormalizedRecipe> = read_jsonl(&args.input)?;
    let safety: Vec<SafetyFact> = match &args.safety {
        Some(path) if path.exists() => read_jsonl(path)?,
        _ => Vec::new(),
    };
    let cluster_map = match &args.clusters {
        Some(path) if path.exists() => read_clusters(path)?,
        _ => BTreeMap::new(),
    };

    let mut chunks: Vec<Chunk> = Vec::new();
    let mut invalid_metadata = 0_usize;
    let mut invalid_provenance = 0_usize;
    for recipe in &recipes {
        let fact = safety.iter().find(|fact| fact.recipe_id == recipe.id);
        let cluster_id = cluster_map
            .get(&recipe.id)
            .cloned()
            .or_else(|| recipe.procedencia.dedupe_cluster_id.clone())
            .unwrap_or_else(|| corpus_dedupe::dedupe::cluster_id_for(&recipe.id));
        for chunk in chunk_recipe(recipe, fact, &cluster_id) {
            if !mandatory_missing(&chunk.metadata).is_empty() {
                invalid_metadata += 1;
                continue;
            }
            if !provenance_missing(&chunk.metadata).is_empty() {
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

    let by_kind = |kind: &str| chunks.iter().filter(|chunk| chunk.kind == kind).count();
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(&args.output.join("chunks_rag.jsonl"), &chunks)?;
    let report = serde_json::json!({
        "recipes": recipes.len(),
        "chunks": chunks.len(),
        "invalid_metadata": invalid_metadata,
        "invalid_provenance": invalid_provenance,
        "by_kind": {
            "resumen": by_kind("resumen"),
            "ingredientes": by_kind("ingredientes"),
            "pasos": by_kind("pasos"),
            "seguridad": by_kind("seguridad"),
            "nutricion": by_kind("nutricion"),
            "contexto": by_kind("contexto"),
        },
        "all_chunks_have_text_sha256": chunks.iter().all(|chunk| chunk.text_sha256.len() == 64),
        "all_chunks_have_recipe_id": chunks.iter().all(|chunk| !chunk.recipe_id.is_empty()),
        "k10_partial_target": 4_000_000_u64,
        "k10_partial_ok": u64::try_from(chunks.len()).unwrap_or(0) >= 4_000_000,
    });
    std::fs::write(
        args.output.join("chunk_report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    println!("{}", serde_json::to_string(&report)?);
    if invalid_metadata > 0 || invalid_provenance > 0 {
        anyhow::bail!("E_CHUNK_METADATA_MISSING: {invalid_metadata} metadata / {invalid_provenance} provenance");
    }
    Ok(())
}

/// Reads `dedupe_results.jsonl` into `recipe_id -> cluster_id`.
fn read_clusters(path: &std::path::Path) -> anyhow::Result<BTreeMap<String, String>> {
    let raw = std::fs::read_to_string(path)?;
    let mut out = BTreeMap::new();
    for line in raw.lines().filter(|line| !line.trim().is_empty()) {
        let value: serde_json::Value = serde_json::from_str(line)?;
        if let (Some(id), Some(cluster)) = (
            value.get("recipe_id").and_then(|v| v.as_str()),
            value.get("cluster_id").and_then(|v| v.as_str()),
        ) {
            out.insert(id.to_string(), cluster.to_string());
        }
    }
    Ok(out)
}
