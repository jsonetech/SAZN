//! `corpus-gapscan` CLI: F9 coverage gaps -> prioritized frontier.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::needless_pass_by_value
)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use corpus_gapscan::{
    read_coverage, read_tiers, run_gapscan, write_coverage, write_frontier, write_plan,
    write_report, CatGap,
};

#[derive(Parser)]
#[command(
    name = "corpus-gapscan",
    version,
    about = "SAZN corpus F9: gapscan + frontier"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan coverage and emit the prioritized frontier.
    Scan(ScanArgs),
}

#[derive(Args)]
struct ScanArgs {
    /// `informe_cobertura_por_pais.csv` from F8.
    #[arg(long)]
    coverage: PathBuf,
    /// Tier manifest (`manifiesto_fuentes.json`).
    #[arg(long)]
    tiers: Option<PathBuf>,
    /// Output directory.
    #[arg(long)]
    output: PathBuf,
    /// Maximum queries per country.
    #[arg(long, default_value_t = 12)]
    max_per_country: usize,
    /// Only this variant.
    #[arg(long)]
    variant: Option<String>,
    /// Add dessert query families.
    #[arg(long)]
    postres_gap: bool,
    /// Add little-known-dish query families.
    #[arg(long)]
    poco_conocidos_gap: bool,
    /// Add safety query families.
    #[arg(long)]
    seguridad_gap: bool,
    /// Maximum attempts before a query is considered exhausted.
    #[arg(long, default_value_t = 5)]
    max_attempts: u32,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Scan(args) => scan(args),
    }
}

fn scan(args: ScanArgs) -> anyhow::Result<()> {
    let coverage = if args.coverage.exists() {
        read_coverage(&args.coverage)?
    } else {
        eprintln!(
            "aviso: {} no existe; se analiza cobertura vacía",
            args.coverage.display()
        );
        Vec::new()
    };
    let tiers = match &args.tiers {
        Some(path) if path.exists() => read_tiers(path)?,
        _ => Vec::new(),
    };
    let cat = CatGap {
        postres: args.postres_gap,
        poco_conocidos: args.poco_conocidos_gap,
        seguridad: args.seguridad_gap,
    };
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let report = run_gapscan(
        &coverage,
        &tiers,
        cat,
        args.max_per_country,
        args.variant.as_deref(),
        &now,
    );

    let items: Vec<corpus_gapscan::FrontierItem> = report
        .gaps
        .iter()
        .flat_map(|gap| gap.queries.clone())
        .collect();
    let written = write_frontier(&items, &args.output)?;
    let planned = write_plan(&items, &args.output, args.max_attempts)?;
    write_report(&report, &args.output)?;
    write_coverage(&coverage, &args.output.join("informes"))?;

    println!(
        "{}",
        serde_json::json!({
            "run_id": report.run_id,
            "countries": report.total_paises,
            "below_threshold": report.paises_bajo_umbral,
            "critical": report.paises_criticos,
            "avg_priority_bp": report.gap_score_promedio_bp,
            "frontier_queries": written,
            "plan_pending": planned,
            "loop_required": report.loop_required,
            "out": args.output.display().to_string()
        })
    );
    println!("variante,paises,ok,avg_bp,queries,accion");
    for variant in &report.por_variante {
        println!(
            "{},{},{},{},{},{}",
            variant.variante,
            variant.paises,
            variant.paises_ok,
            variant.gap_avg_bp,
            variant.frontier_queries,
            variant.accion_dominante
        );
    }
    Ok(())
}
