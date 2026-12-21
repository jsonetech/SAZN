//! `corpus-dedupe` CLI: F6 over `recipes_norm.jsonl`.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::needless_pass_by_value
)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use corpus_dedupe::{dedupe_recipes, DedupeConfig};
use corpus_extract::reader::{read_jsonl, write_jsonl};
use corpus_extract::types::NormalizedRecipe;

#[derive(Parser)]
#[command(
    name = "corpus-dedupe",
    version,
    about = "SAZN corpus F6: MinHash/LSH dedupe"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Dedupe a normalized recipes JSONL.
    Run(RunArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Input `recipes_norm.jsonl`.
    #[arg(long)]
    input: PathBuf,
    /// Output directory.
    #[arg(long)]
    output: PathBuf,
    /// Duplicate Jaccard threshold in basis points.
    #[arg(long, default_value_t = 9_000)]
    dup_bp: u32,
    /// Variant Jaccard threshold in basis points.
    #[arg(long, default_value_t = 6_500)]
    variant_bp: u32,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Run(args) => run(args),
    }
}

fn run(args: RunArgs) -> anyhow::Result<()> {
    let recipes: Vec<NormalizedRecipe> = read_jsonl(&args.input)?;
    let config = DedupeConfig {
        dup_bp: args.dup_bp,
        variant_bp: args.variant_bp,
        ..DedupeConfig::default()
    };
    let report = dedupe_recipes(&recipes, &config);
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(
        &args.output.join("dedupe_results.jsonl"),
        &report.resultados,
    )?;
    write_jsonl(&args.output.join("dedupe_edges.jsonl"), &report.edges)?;
    write_jsonl(
        &args.output.join("dedupe_clusters.jsonl"),
        &report.cluster_list,
    )?;
    std::fs::write(
        args.output.join("dedupe_report.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "total_recetas": report.total_recetas,
            "duplicados_eliminados": report.duplicados_eliminados,
            "variantes_agrupadas": report.variantes_agrupadas,
            "unicas": report.unicas,
            "clusters": report.clusters,
            "ratio_duplicados_bp": report.ratio_duplicados_bp,
            "k11_ok": report.k11_ok,
            "k11_threshold_bp": 800,
            "config": {"dup_bp": config.dup_bp, "variant_bp": config.variant_bp,
                        "max_candidates": config.max_candidates,
                        "step_shingle": config.step_shingle,
                        "ingredient_shingle": config.ingredient_shingle}
        }))?,
    )?;
    println!(
        "{}",
        serde_json::json!({
            "recipes": report.total_recetas,
            "duplicates": report.duplicados_eliminados,
            "variants": report.variantes_agrupadas,
            "unique": report.unicas,
            "clusters": report.clusters,
            "k11_ratio_bp": report.ratio_duplicados_bp,
            "k11_ok": report.k11_ok
        })
    );
    if !report.k11_ok {
        eprintln!(
            "K11_MISS: duplicate ratio {} bp > 800 bp; rerun with dup_bp=9200 (contract §4.1)",
            report.ratio_duplicados_bp
        );
    }
    Ok(())
}
