//! `corpus-extract` CLI: source adapters and the F5 normalization phase.
//!
//! The binary is a thin shell over the library: clap owns the argument structs and
//! the machine-readable output goes to stdout by contract.
#![allow(clippy::print_stdout, clippy::needless_pass_by_value)]

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use corpus_extract::adapters;
use corpus_extract::normalize::{normalize_batch, safety_fact, stage_seed, ExtractContext};
use corpus_extract::pii::{scrub_record, PiiCounts, PiiScanReport};
use corpus_extract::reader::{read_jsonl, walk_files, write_jsonl};
use corpus_extract::sanitize::{sanitize_html, sanitize_text, PASO_MAX};
use corpus_extract::types::RawRecipe;

#[derive(Parser)]
#[command(
    name = "corpus-extract",
    version,
    about = "SAZN corpus F5: raw recipes -> normalized facts"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a bulk artifact into `RawRecipe` JSONL (F2-F4 hand-off).
    Extract(ExtractArgs),
    /// Run F5 over a directory of `RawRecipe` JSONL files.
    Run(RunArgs),
    /// Normalize a single `RawRecipe` JSONL file.
    Normalize(FileArgs),
    /// Build safety facts from a normalized JSONL.
    SafetyFacts(FileArgs),
    /// Build attestation seeds from normalized + safety JSONL.
    StageInput(StageInputArgs),
    /// Sanitize a JSONL batch (`id`,`text`) for untrusted content.
    Sanitize(SanitizeArgs),
    /// Scrub PII from a JSONL batch and emit the count-only report.
    PiiScan(PiiScanArgs),
}

#[derive(Args)]
struct ExtractArgs {
    /// Input artifact.
    #[arg(long)]
    input: PathBuf,
    /// Adapter: recipenlg | gutenberg | jsonl.
    #[arg(long)]
    adapter: String,
    /// Output JSONL of `RawRecipe`.
    #[arg(long)]
    output: PathBuf,
    /// Maximum rows to read.
    #[arg(long)]
    max_rows: Option<usize>,
    /// ISO2 country hint (never inferred).
    #[arg(long)]
    iso2: Option<String>,
    /// Source id written into every record.
    #[arg(long)]
    source_id: Option<String>,
    /// Canonical URL of the artifact.
    #[arg(long)]
    link: Option<String>,
}

#[derive(Args)]
struct RunArgs {
    /// Input directory with `RawRecipe` JSONL files.
    #[arg(long)]
    input: PathBuf,
    /// Output directory (`03_normalized`).
    #[arg(long)]
    output: PathBuf,
    /// Run id stamped on every record.
    #[arg(long, default_value = "run-local")]
    run_id: String,
    /// Regional variant.
    #[arg(long)]
    region: Option<String>,
    /// SPDX license applied to the batch (from the source manifest).
    #[arg(long)]
    licencia: Option<String>,
    /// Mark the batch as `uso_restringido`.
    #[arg(long)]
    uso_restringido: bool,
    /// Source tier.
    #[arg(long, default_value = "A")]
    tier: String,
}

#[derive(Args)]
struct FileArgs {
    /// Input JSONL.
    #[arg(long)]
    input: PathBuf,
    /// Output directory.
    #[arg(long)]
    output: PathBuf,
}

#[derive(Args)]
struct StageInputArgs {
    /// Normalized recipes JSONL.
    #[arg(long)]
    input: PathBuf,
    /// Safety facts JSONL.
    #[arg(long)]
    safety: PathBuf,
    /// Output directory.
    #[arg(long)]
    output: PathBuf,
}

#[derive(Args)]
struct SanitizeArgs {
    /// Input JSONL with `id` and `text` fields (or plain lines).
    #[arg(long)]
    input: PathBuf,
    /// Output JSONL.
    #[arg(long)]
    output: PathBuf,
    /// Content kind: text | html.
    #[arg(long, default_value = "text")]
    kind: String,
    /// Maximum length in characters.
    #[arg(long, default_value_t = PASO_MAX)]
    max_len: usize,
}

#[derive(Args)]
struct PiiScanArgs {
    /// Input JSONL with `id` and `text` fields (or plain lines).
    #[arg(long)]
    input: PathBuf,
    /// Output JSONL with scrubbed text.
    #[arg(long)]
    output: PathBuf,
    /// Report path (counts only).
    #[arg(long)]
    report: PathBuf,
    /// Source id for the report.
    #[arg(long)]
    source_id: String,
    /// Project salt for irreversible author hashing.
    #[arg(long, env = "SAZN_PII_SALT", default_value = "sazn-corpus-pii-salt")]
    salt: String,
}

#[allow(clippy::print_stdout)] // The CLI's machine output is its contract.
fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Extract(args) => extract(args),
        Command::Run(args) => run_f5(args),
        Command::Normalize(args) => normalize_file(args),
        Command::SafetyFacts(args) => safety_file(args),
        Command::StageInput(args) => stage_file(args),
        Command::Sanitize(args) => sanitize_file(args),
        Command::PiiScan(args) => pii_scan(args),
    }
}

fn extract(args: ExtractArgs) -> anyhow::Result<()> {
    let raw = std::fs::read_to_string(&args.input)?;
    let source = args
        .source_id
        .clone()
        .unwrap_or_else(|| args.adapter.clone());
    let records = match args.adapter.as_str() {
        "recipenlg" => adapters::recipenlg(&raw, args.max_rows.unwrap_or(usize::MAX)),
        "gutenberg" => {
            adapters::gutenberg_txt(&raw, &source, args.iso2.as_deref(), args.link.as_deref())
        }
        "jsonl" => adapters::jsonl_generic(&raw),
        other => anyhow::bail!("adapter desconocido: {other}"),
    };
    write_jsonl(&args.output, &records)?;
    println!(
        "{}",
        serde_json::json!({"adapter": args.adapter, "records": records.len(), "out": args.output.display().to_string()})
    );
    Ok(())
}

fn run_f5(args: RunArgs) -> anyhow::Result<()> {
    let files = walk_files(&args.input, &["jsonl"])?;
    let mut normalized = Vec::new();
    let mut facts = Vec::new();
    let mut seeds = Vec::new();
    for file in files {
        let records: Vec<RawRecipe> = read_jsonl(&file)?;
        let bytes = std::fs::read(&file)?;
        let ctx = ExtractContext {
            run_id: args.run_id.clone(),
            region: args.region.clone(),
            licencia_spdx: args.licencia.clone(),
            uso_restringido: args.uso_restringido,
            source_url: None,
            fetched_at_epoch_s: chrono::Utc::now().timestamp(),
            content_sha256: corpus_extract::canonical::sha256_hex(&bytes),
            tier: args.tier.clone(),
        };
        let batch = normalize_batch(&records, &ctx);
        for recipe in &batch {
            let fact = safety_fact(recipe);
            seeds.push(stage_seed(recipe, &fact));
            facts.push(fact);
        }
        normalized.extend(batch);
    }
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(&args.output.join("recipes_norm.jsonl"), &normalized)?;
    write_jsonl(&args.output.join("safety_facts.jsonl"), &facts)?;
    write_jsonl(&args.output.join("stage_inputs.jsonl"), &seeds)?;
    let chain_ok = corpus_extract::normalize::verify_chain(&normalized);
    println!(
        "{}",
        serde_json::json!({
            "recipes": normalized.len(),
            "safety_facts": facts.len(),
            "stage_seeds": seeds.len(),
            "k18_chain_ok": chain_ok,
            "out": args.output.display().to_string()
        })
    );
    if !chain_ok {
        anyhow::bail!("E_HASH_MISMATCH: record_hash chain is not verifiable");
    }
    Ok(())
}

fn normalize_file(args: FileArgs) -> anyhow::Result<()> {
    let records: Vec<RawRecipe> = read_jsonl(&args.input)?;
    let bytes = std::fs::read(&args.input)?;
    let ctx = ExtractContext {
        run_id: "run-local".into(),
        region: None,
        licencia_spdx: None,
        uso_restringido: true,
        source_url: None,
        fetched_at_epoch_s: chrono::Utc::now().timestamp(),
        content_sha256: corpus_extract::canonical::sha256_hex(&bytes),
        tier: "A".into(),
    };
    let batch = normalize_batch(&records, &ctx);
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(&args.output.join("recipes_norm.jsonl"), &batch)?;
    println!("{}", serde_json::json!({"recipes": batch.len()}));
    Ok(())
}

fn safety_file(args: FileArgs) -> anyhow::Result<()> {
    let records: Vec<corpus_extract::types::NormalizedRecipe> = read_jsonl(&args.input)?;
    let facts: Vec<_> = records.iter().map(safety_fact).collect();
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(&args.output.join("safety_facts.jsonl"), &facts)?;
    println!("{}", serde_json::json!({"safety_facts": facts.len()}));
    Ok(())
}

fn stage_file(args: StageInputArgs) -> anyhow::Result<()> {
    let recipes: Vec<corpus_extract::types::NormalizedRecipe> = read_jsonl(&args.input)?;
    let facts: Vec<corpus_extract::types::SafetyFact> = read_jsonl(&args.safety)?;
    let mut seeds = Vec::new();
    for recipe in &recipes {
        if let Some(fact) = facts.iter().find(|fact| fact.recipe_id == recipe.id) {
            seeds.push(stage_seed(recipe, fact));
        }
    }
    std::fs::create_dir_all(&args.output)?;
    write_jsonl(&args.output.join("stage_inputs.jsonl"), &seeds)?;
    println!("{}", serde_json::json!({"stage_seeds": seeds.len()}));
    Ok(())
}

fn sanitize_file(args: SanitizeArgs) -> anyhow::Result<()> {
    let raw = std::fs::read_to_string(&args.input)?;
    let mut out = String::new();
    for (index, line) in raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        let (id, text) = match serde_json::from_str::<serde_json::Value>(line) {
            Ok(value) => (
                value
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| format!("row-{index}"), str::to_string),
                value
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            ),
            Err(_) => (format!("row-{index}"), line.to_string()),
        };
        let report = if args.kind == "html" {
            sanitize_html(&text, args.max_len)
        } else {
            sanitize_text(&text, args.max_len)
        };
        out.push_str(&serde_json::to_string(&serde_json::json!({
            "id": id,
            "text": report.text,
            "flags": report.flags,
            "quarantined": report.quarantine,
            "truncated": report.truncated,
            "original_len": report.original_len
        }))?);
        out.push('\n');
    }
    write_file(Path::new(&args.output), &out)?;
    Ok(())
}

fn pii_scan(args: PiiScanArgs) -> anyhow::Result<()> {
    let raw = std::fs::read_to_string(&args.input)?;
    let mut out = String::new();
    let mut total = PiiCounts::default();
    let mut scanned = 0_usize;
    let mut anonymized = 0_usize;
    for (index, line) in raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        let (id, text) = match serde_json::from_str::<serde_json::Value>(line) {
            Ok(value) => (
                value
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| format!("row-{index}"), str::to_string),
                value
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            ),
            Err(_) => (format!("row-{index}"), line.to_string()),
        };
        let (scrubbed, counts) = scrub_record(&text, &args.salt);
        if counts.total() > 0 {
            anonymized += 1;
        }
        total.add(counts);
        scanned += 1;
        out.push_str(&serde_json::to_string(
            &serde_json::json!({"id": id, "text": scrubbed}),
        )?);
        out.push('\n');
    }
    write_file(Path::new(&args.output), &out)?;
    let report = PiiScanReport {
        fuente_id: args.source_id,
        scanned_records: scanned,
        categories: total,
        anonymized,
        exceptions: Vec::new(),
    };
    write_file(
        Path::new(&args.report),
        &serde_json::to_string_pretty(&report)?,
    )?;
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}

fn write_file(path: &Path, content: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, content)?;
    Ok(())
}
