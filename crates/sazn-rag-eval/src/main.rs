//! `sazn-rag-eval` CLI: validate/generate golden sets and evaluate retrieval.

#![allow(clippy::print_stdout, clippy::needless_pass_by_value)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use sazn_rag_eval::bm25::{load_docs, Bm25, Hit, Retriever};
use sazn_rag_eval::golden::{load_golden, validate_golden};
use sazn_rag_eval::metrics::{score, EvalOutput};
use sazn_rag_eval::regions::{generation_report, golden_full};

#[derive(Parser)]
#[command(name = "sazn-rag-eval", version, about = "SAZN corpus RAG evaluation")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate a golden set JSONL.
    Validate(ValidateArgs),
    /// Generate the 500-query golden set of a variant.
    Generate(GenerateArgs),
    /// Evaluate retrieval against a golden set.
    Evaluate(EvaluateArgs),
}

#[derive(Args)]
struct ValidateArgs {
    /// Golden set JSONL.
    #[arg(long)]
    file: PathBuf,
    /// Region code.
    #[arg(long)]
    region: String,
    /// Minimum queries per country (0 disables the check in the report).
    #[arg(long, default_value_t = 0)]
    target_per_country: usize,
}

#[derive(Args)]
struct GenerateArgs {
    /// Region code (`LATAM`, `AFRICA`, `SEA`, `MENA`, `EAST_ASIA`, `EU`).
    #[arg(long)]
    region: String,
    /// Output JSONL.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Args)]
struct EvaluateArgs {
    /// Golden set JSONL.
    #[arg(long)]
    golden: PathBuf,
    /// Chunks JSONL (BM25 mode).
    #[arg(long)]
    index: Option<PathBuf>,
    /// Retriever: bm25 | pg.
    #[arg(long, default_value = "bm25")]
    retriever: String,
    /// PostgreSQL URL (pg mode).
    #[arg(long, env = "DATABASE_URL")]
    database_url: Option<String>,
    /// Embedder for pg mode: hash | http.
    #[arg(long)]
    embed: Option<String>,
    /// Embedding dimension.
    #[arg(long, default_value_t = 1024)]
    dim: usize,
    /// Country filter (product mode).
    #[arg(long)]
    iso2: Option<String>,
    /// Apply the country hard filter (otherwise country precision is measured).
    #[arg(long)]
    apply_country_filter: bool,
    /// Include restricted chunks.
    #[arg(long)]
    include_restricted: bool,
    /// Top-k.
    #[arg(long, default_value_t = 10)]
    k: usize,
    /// Score below which a negative control is considered abstained.
    #[arg(long, default_value_t = 0.0)]
    abstain_min_score: f32,
    /// Output directory.
    #[arg(long)]
    out: PathBuf,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Validate(args) => validate(args),
        Command::Generate(args) => generate(args),
        Command::Evaluate(args) => evaluate(args).await,
    }
}

fn validate(args: ValidateArgs) -> anyhow::Result<()> {
    let entries = load_golden(&args.file)?;
    let region = args.region.to_uppercase();
    let allowed = corpus_gapscan::home_countries(&region);
    let report = validate_golden(&entries, &region, &allowed)?;
    let deficits: Vec<String> = allowed
        .iter()
        .filter(|country| {
            report.per_country.get(**country).copied().unwrap_or(0) < args.target_per_country
        })
        .map(|country| {
            format!(
                "{country}: {}/{}",
                report.per_country.get(*country).copied().unwrap_or(0),
                args.target_per_country
            )
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "region": region,
            "total": report.total,
            "per_country": report.per_country,
            "per_intent": report.per_intent,
            "needs_curation": report.needs_curation,
            "deficits": deficits
        }))?
    );
    Ok(())
}

fn generate(args: GenerateArgs) -> anyhow::Result<()> {
    let queries = golden_full(&args.region);
    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut out = String::new();
    for query in &queries {
        out.push_str(&serde_json::to_string(query)?);
        out.push('\n');
    }
    std::fs::write(&args.out, out)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&generation_report(&queries))?
    );
    Ok(())
}

async fn evaluate(args: EvaluateArgs) -> anyhow::Result<()> {
    let golden = load_golden(&args.golden)?;
    let result: EvalOutput = if args.retriever == "pg" {
        evaluate_pg(&args, &golden).await?
    } else {
        let index_path = args
            .index
            .clone()
            .ok_or_else(|| anyhow::anyhow!("modo bm25 exige --index"))?;
        let index = Bm25::new(load_docs(&index_path)?);
        let hits: Vec<Vec<Hit>> = golden
            .iter()
            .map(|query| index.retrieve(&query.query, args.k))
            .collect();
        score(&golden, &hits, args.k, args.abstain_min_score)
    };

    std::fs::create_dir_all(&args.out)?;
    std::fs::write(
        args.out.join("metrics.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "golden": args.golden.display().to_string(),
            "k": args.k,
            "retriever": args.retriever,
            "country_filter_applied": args.apply_country_filter,
            "aggregate": result.aggregate,
            "passes_thresholds": result.passes
        }))?,
    )?;
    let mut csv = String::from("query_id,country,intent,lang,retrieved,relevant_hits,first_relevant_rank,recall,ndcg,country_precision,filter_ok,abstained\n");
    for row in &result.per_query {
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{:?},{:.3},{:.3},{:.3},{:?},{:?}",
            row.query_id,
            row.country,
            row.intent,
            row.lang,
            row.retrieved,
            row.relevant_hits,
            row.first_relevant_rank,
            row.recall,
            row.ndcg,
            row.country_precision,
            row.filter_ok,
            row.abstained
        );
    }
    std::fs::write(args.out.join("per_query.csv"), csv)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "aggregate": result.aggregate, "passes_thresholds": result.passes, "out": args.out.display().to_string()
        }))?
    );
    if !result.passes {
        anyhow::bail!("K14_MISS: la recuperación no alcanza los umbrales del contrato");
    }
    Ok(())
}

async fn evaluate_pg(
    args: &EvaluateArgs,
    golden: &[sazn_rag_eval::golden::GoldenQuery],
) -> anyhow::Result<EvalOutput> {
    let url = args
        .database_url
        .clone()
        .ok_or_else(|| anyhow::anyhow!("--retriever pg exige DATABASE_URL"))?;
    let embed_spec = args
        .embed
        .clone()
        .ok_or_else(|| anyhow::anyhow!("--retriever pg exige --embed"))?;
    let pool = corpus_vector::connect(&url).await?;
    let embedder: Arc<dyn corpus_vector::Embedder> = match embed_spec.as_str() {
        "http" => Arc::new(corpus_vector::HttpEmbedder::from_env(args.dim)?),
        "hash" => Arc::new(corpus_vector::HashEmbedder { dim: args.dim }),
        other => anyhow::bail!("embedder desconocido: {other}"),
    };
    let retriever = corpus_vector::PgHybridRetriever {
        pool,
        embedder,
        filter: corpus_vector::Filter {
            iso2: args.iso2.clone(),
            tipo_plato: None,
            tiempo_max: None,
            allergen_mask: None,
            include_restricted: args.include_restricted,
        },
        mode: corpus_vector::SchemaMode::ArrayFallback,
    };

    let mut hits_per_query: Vec<Vec<Hit>> = Vec::with_capacity(golden.len());
    for query in golden {
        let ctx = corpus_vector::QueryCtx {
            iso2: if args.apply_country_filter {
                Some(query.country.clone())
            } else {
                None
            },
            tiempo_max: None,
            allergen_mask: None,
            include_restricted: args.include_restricted,
        };
        let hits =
            corpus_vector::AsyncRetriever::retrieve_ctx(&retriever, &query.query, args.k, ctx)
                .await?;
        hits_per_query.push(
            hits.into_iter()
                .map(|hit| Hit {
                    recipe_id: hit.recipe_id,
                    chunk_id: hit.chunk_id,
                    title: hit.title,
                    iso2: hit.iso2,
                    text: hit.text,
                    meta: hit.meta,
                    score: hit.score,
                })
                .collect(),
        );
    }
    Ok(score(
        golden,
        &hits_per_query,
        args.k,
        args.abstain_min_score,
    ))
}
