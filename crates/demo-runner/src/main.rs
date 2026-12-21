//! `demo-runner` CLI: phases F0-F4, the F5-F8 pipeline, KPI gate and release.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::needless_pass_by_value
)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use demo_runner::{f0, f1, f2, f4, kpi, pipeline, release};

#[derive(Parser)]
#[command(
    name = "demo-runner",
    version,
    about = "SAZN corpus phase orchestrator (F0-F9)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)] // Parsed once at startup; boxing would only complicate clap.
enum Command {
    /// F0: repository truth check.
    F0(f0::F0Args),
    /// F1: environment check.
    F1(f1::F1Args),
    /// F2/F3: source ingestion (`--phase bulk|crawl`).
    F2(f2::F2Args),
    /// F4: external enrichment.
    F4(f4::F4Args),
    /// F5-F8 pipeline run.
    Pipeline(pipeline::PipelineArgs),
    /// Evaluate the KPI contract against a metrics snapshot.
    Kpi(KpiArgs),
    /// Package a run publication as RO-Crate + manifest.
    Release(ReleaseArgs),
}

#[derive(Args)]
struct KpiArgs {
    /// KPI contract.
    #[arg(long, default_value = "sazn-corpus/kpis.toml")]
    config: PathBuf,
    /// Metrics snapshot JSON.
    #[arg(long)]
    metrics: PathBuf,
}

#[derive(Args)]
struct ReleaseArgs {
    /// Run directory (contains `08_publication`).
    #[arg(long)]
    run: PathBuf,
    /// Run id.
    #[arg(long, default_value = "run-local")]
    run_id: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::F0(args) => {
            let facts = f0::run(&args)?;
            println!(
                "{}",
                serde_json::json!({
                    "sazn_commit": facts.sazn_commit,
                    "workspace_version": facts.workspace_version,
                    "nexuszt_commit": facts.nexuszt_commit,
                    "receipt_kinds": facts.receipt_kinds.len(),
                    "migrations": facts.migrations.len(),
                    "crates": facts.crates.len(),
                    "discrepancies": facts.discrepancies.len(),
                    "out": args.out.display().to_string()
                })
            );
        }
        Command::F1(args) => {
            let report = f1::run(&args)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::F2(args) => {
            let report = f2::run(&args).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::F4(args) => {
            let report = f4::run(&args).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::Pipeline(args) => {
            let outcome = pipeline::run(&args).await?;
            println!("{}", serde_json::to_string_pretty(&outcome.metrics)?);
            println!(
                "kpi gate: {}",
                if outcome.gate_passed {
                    "PASS"
                } else {
                    "FAIL (ver GATE_FAILED.json)"
                }
            );
            if !outcome.gate_passed {
                std::process::exit(2);
            }
        }
        Command::Kpi(args) => {
            let defs = kpi::parse_kpis(&std::fs::read_to_string(&args.config)?);
            let metrics: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&args.metrics)?)?;
            let results = kpi::evaluate(&defs, &metrics);
            println!("{}", serde_json::to_string_pretty(&results)?);
            if !kpi::gate_passed(&results) {
                std::process::exit(2);
            }
        }
        Command::Release(args) => {
            let report = release::package(&args.run.join("08_publication"), &args.run_id)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
    }
    Ok(())
}
