//! `corpus-attest` CLI: F8 payload preparation and NexusZT sealing.

#![allow(clippy::print_stdout, clippy::needless_pass_by_value)]

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use corpus_attest::pipeline::{execute, AttestReport, PostConfig};
use corpus_attest::store::AttestationStore;
use corpus_extract::kinds::parse_kind;
use corpus_extract::reader::read_jsonl;
use corpus_extract::types::{SessionFacts, StageInput, StageSeed};

#[derive(Parser)]
#[command(
    name = "corpus-attest",
    version,
    about = "SAZN corpus F8: canonical attestation staging/sealing"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Merge seeds with session facts, stage and optionally seal.
    Run(RunArgs),
    /// Stage already-merged `StageInput` lines (no sessions needed).
    Stage(StageArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Stage seeds JSONL from F5 (`stage_inputs.jsonl`).
    #[arg(long)]
    seeds: PathBuf,
    /// Session facts JSONL exported by `sazn-server`.
    #[arg(long)]
    sessions: PathBuf,
    /// Staging store (JSONL).
    #[arg(long, default_value = "attestations.jsonl")]
    db: PathBuf,
    /// Output directory.
    #[arg(long, default_value = "staging")]
    out: PathBuf,
    /// Kind: safety | verified | 1 | 6 | private:N.
    #[arg(long, default_value = "safety")]
    kind: String,
    /// Seal on NexusZT (otherwise dry run).
    #[arg(long)]
    seal: bool,
    /// NexusZT base URL.
    #[arg(long, env = "NEXUSZT_URL")]
    nexus_url: Option<String>,
    /// Bearer token.
    #[arg(long, env = "SAZN_NEXUS_TOKEN")]
    token: Option<String>,
    /// Ed25519 public key (hex) to verify the receipt signature.
    #[arg(long, env = "NEXUSZT_PUBKEY_HEX")]
    pubkey: Option<String>,
    /// Signature preimage: `payload_sha256` | `body_sha256`.
    #[arg(long, default_value = "payload_sha256")]
    sig_preimage: String,
    /// Abort at the first sealing failure.
    #[arg(long)]
    fail_fast: bool,
}

#[derive(Args)]
struct StageArgs {
    /// `StageInput` JSONL.
    #[arg(long)]
    input: PathBuf,
    /// Staging store (JSONL).
    #[arg(long, default_value = "attestations.jsonl")]
    db: PathBuf,
    /// Output directory for materialized bodies.
    #[arg(long, default_value = "staging")]
    out: PathBuf,
    /// Kind: safety | verified | 1 | 6.
    #[arg(long, default_value = "safety")]
    kind: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Run(args) => run(args).await,
        Command::Stage(args) => stage(args),
    }
}

async fn run(args: RunArgs) -> anyhow::Result<()> {
    let kind = parse_kind(&args.kind)?;
    let seeds: Vec<StageSeed> = read_jsonl(&args.seeds)?;
    let sessions: Vec<SessionFacts> = read_jsonl(&args.sessions)?;
    let mut store = AttestationStore::open(&args.db)?;
    let post = if args.seal {
        Some(PostConfig {
            base_url: args
                .nexus_url
                .clone()
                .ok_or_else(|| anyhow::anyhow!("--seal exige --nexus-url o NEXUSZT_URL"))?,
            token: args
                .token
                .clone()
                .ok_or_else(|| anyhow::anyhow!("--seal exige --token o SAZN_NEXUS_TOKEN"))?,
            pubkey_hex: args.pubkey.clone(),
            sig_preimage: args.sig_preimage.clone(),
        })
    } else {
        None
    };
    let report = execute(
        &seeds,
        &sessions,
        &mut store,
        kind,
        post.as_ref(),
        args.fail_fast,
    )
    .await?;
    materialize(&store, &args.out)?;
    write_reports(&report, &args.out)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !report.ok {
        anyhow::bail!("atestación incompleta (fail-closed)");
    }
    Ok(())
}

fn stage(args: StageArgs) -> anyhow::Result<()> {
    let kind = parse_kind(&args.kind)?;
    let inputs: Vec<StageInput> = read_jsonl(&args.input)?;
    let mut store = AttestationStore::open(&args.db)?;
    let mut staged = 0_usize;
    let mut already = 0_usize;
    for input in &inputs {
        match store.stage(kind, input) {
            Ok(_) => staged += 1,
            Err(corpus_attest::AttestError::AlreadyAttested) => already += 1,
            Err(error) => anyhow::bail!("{}: {error}", error.code()),
        }
    }
    materialize(&store, &args.out)?;
    println!(
        "{}",
        serde_json::json!({"staged": staged, "already_attested": already})
    );
    Ok(())
}

/// Writes pending bodies for inspection.
fn materialize(store: &AttestationStore, out: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    for record in store.pending() {
        let path = out.join(format!(
            "{}-{}.body.json",
            record.cook_session_id, record.kind_code
        ));
        std::fs::write(path, &record.body_json)?;
    }
    Ok(())
}

/// Writes the JSON and CSV attestation reports.
fn write_reports(report: &AttestReport, out: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    std::fs::write(
        out.join("informe_atestacion.json"),
        serde_json::to_string_pretty(report)?,
    )?;
    let rows = [
        ("seeds_total", report.seeds_total),
        ("matched_sessions", report.matched_sessions),
        ("staged", report.staged),
        ("already_attested_local", report.already_attested),
        ("posted", report.posted),
        ("duplicates_remote", report.duplicates_remote),
        ("rejected_400", report.rejected_400),
        ("failed_not_sealed", report.failed_not_sealed),
        ("failed_other", report.failed_other),
        ("signatures_verified", report.signatures_verified),
        ("receipt_id_mismatch", report.receipt_id_mismatch),
        ("pending_after", report.pending_after),
    ];
    let mut csv = String::from("metrica,valor\n");
    for (name, value) in rows {
        let _ = writeln!(csv, "{name},{value}");
    }
    std::fs::write(out.join("informe_atestacion.csv"), csv)?;
    Ok(())
}
