//! F0: repository truth check.
//!
//! Scans the SAZN workspace (and NexusZT when a local checkout is given),
//! extracts the closed receipt-kind registry, numeric thresholds, endpoints
//! and migrations, and emits `SAZN_REPO_FACTS.md`, `facts.json` and
//! `informe_discrepancias.md`. No facts are invented: a token that is not
//! found is reported as missing.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

/// Arguments of the F0 phase.
#[derive(Debug, Clone, clap::Args)]
pub struct F0Args {
    /// SAZN checkout to scan.
    #[arg(long, default_value = ".")]
    pub sazn: PathBuf,
    /// NexusZT checkout to scan (optional).
    #[arg(long)]
    pub nexuszt: Option<PathBuf>,
    /// Output directory.
    #[arg(long, default_value = "sazn-corpus/00_repo")]
    pub out: PathBuf,
}

/// One kind code extracted from a source tree.
#[derive(Debug, Clone, Serialize)]
pub struct KindFact {
    /// Repository label.
    pub repo: String,
    /// Variant name.
    pub variant: String,
    /// Numeric code.
    pub code: u32,
    /// File where it was found.
    pub file: String,
}

/// One token hit.
#[derive(Debug, Clone, Serialize)]
pub struct TokenHit {
    /// Token searched.
    pub token: String,
    /// File relative to the checkout.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// Trimmed snippet.
    pub snippet: String,
}

/// Facts document.
#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    /// Contract prompt id.
    pub prompt_id: String,
    /// Generation timestamp.
    pub generated_at: String,
    /// SAZN commit.
    pub sazn_commit: String,
    /// Workspace version.
    pub workspace_version: String,
    /// NexusZT commit (or reason).
    pub nexuszt_commit: String,
    /// Receipt kind codes.
    pub receipt_kinds: Vec<KindFact>,
    /// Migrations of the server crate.
    pub migrations: Vec<String>,
    /// Workspace crates.
    pub crates: Vec<String>,
    /// Token hits in SAZN.
    pub hits_sazn: Vec<TokenHit>,
    /// Token hits in NexusZT.
    pub hits_nexuszt: Vec<TokenHit>,
    /// Numeric thresholds found verbatim.
    pub thresholds: Vec<TokenHit>,
    /// Documented discrepancies.
    pub discrepancies: Vec<String>,
}

/// Tokens checked in SAZN.
const SAZN_TOKENS: &[&str] = &[
    "enum ReceiptKind",
    "SafetyEvaluation",
    "VerifiedCook",
    "SubstitutionVerified",
    "cook_session_id",
    "declared_steps",
    "step_index",
    "AlreadyAttested",
    "meets_threshold",
    "all_members",
    "payload_sha256",
    "/v1/acp/receipt",
    "/api/safety/evaluate",
    "/api/verified-cooks",
];

/// Tokens checked in NexusZT.
const NEXUS_TOKENS: &[&str] = &[
    "enum ReceiptKind",
    "VerifiedCook",
    "v1/acp/receipt",
    "payload_sha256",
];

/// Runs F0.
///
/// # Errors
///
/// Fails when the output cannot be written.
pub fn run(args: &F0Args) -> Result<Facts> {
    std::fs::create_dir_all(&args.out)?;
    let sazn = canonical(&args.sazn);
    let workspace_version = read_workspace_version(&sazn);
    let sazn_commit = git_head(&sazn).unwrap_or_else(|| "desconocido".to_string());
    let crates = list_crates(&sazn);
    let migrations = list_migrations(&sazn);
    let receipt_kinds = extract_kinds(&sazn, "SAZN");
    let hits_sazn = scan_tokens(&sazn, SAZN_TOKENS);
    let thresholds = scan_tokens(
        &sazn,
        &[
            "SUBSTITUTION_THRESHOLD_CENTI",
            "MIN_HOUSEHOLDS",
            "households_count >= 2",
            "rating_centistars >= 400",
        ],
    );

    let (nexuszt_commit, hits_nexuszt, nexus_kinds) = match &args.nexuszt {
        Some(path) if path.exists() => {
            let root = canonical(path);
            (
                git_head(&root).unwrap_or_else(|| "desconocido".to_string()),
                scan_tokens(&root, NEXUS_TOKENS),
                extract_kinds(&root, "NexusZT"),
            )
        }
        _ => (
            "no_disponible (checkout local no indicado)".to_string(),
            Vec::new(),
            Vec::new(),
        ),
    };
    let mut receipt_kinds = receipt_kinds;
    receipt_kinds.extend(nexus_kinds);

    let discrepancies = build_discrepancies(&hits_sazn, &hits_nexuszt, &receipt_kinds);
    let facts = Facts {
        prompt_id: corpus_extract::types::PROMPT_ID.to_string(),
        generated_at: now_rfc3339(),
        sazn_commit,
        workspace_version,
        nexuszt_commit,
        receipt_kinds,
        migrations,
        crates,
        hits_sazn,
        hits_nexuszt,
        thresholds,
        discrepancies,
    };

    std::fs::write(
        args.out.join("facts.json"),
        serde_json::to_string_pretty(&facts)?,
    )?;
    std::fs::write(args.out.join("SAZN_REPO_FACTS.md"), render_markdown(&facts))?;
    let mut report =
        String::from("# Discrepancias frente a SAZN-ORCHESTRATOR / SAZN-CORPUS-CRAWLER\n\n");
    report.push_str("> Regla: si el repo contradice el prompt, gana el repo. Este informe lo registra sin editar los documentos del contrato.\n\n");
    for item in &facts.discrepancies {
        let _ = writeln!(report, "- {item}");
    }
    if facts.discrepancies.is_empty() {
        report.push_str("Sin discrepancias detectadas por tokens.\n");
    }
    std::fs::write(args.out.join("informe_discrepancias.md"), report)?;
    Ok(facts)
}

/// Absolute path without symlinks when possible.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Current UTC timestamp.
fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// `git -C <repo> rev-parse HEAD`, when git is available.
fn git_head(repo: &Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

/// Reads `version` from `[workspace.package]`.
fn read_workspace_version(root: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        return "desconocido".to_string();
    };
    let mut in_section = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[workspace.package]";
            continue;
        }
        if in_section {
            if let Some(rest) = trimmed.strip_prefix("version") {
                if let Some(value) = rest.split('=').nth(1) {
                    return value.trim().trim_matches('"').to_string();
                }
            }
        }
    }
    "desconocido".to_string()
}

/// Sorted crate directory names.
fn list_crates(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            if entry.path().join("Cargo.toml").exists() {
                out.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

/// Migration file names of the server crate.
fn list_migrations(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("crates/sazn-server/migrations")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.to_lowercase().ends_with(".sql") {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

/// Walks the source tree, skipping build and VCS directories.
fn source_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                "target" | ".git" | "node_modules" | "dist" | ".next"
            ) {
                continue;
            }
            source_files(&path, out);
        } else if matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("rs" | "sql" | "toml" | "md")
        ) {
            out.push(path);
        }
    }
}

/// First four hits per token.
fn scan_tokens(root: &Path, tokens: &[&str]) -> Vec<TokenHit> {
    let mut files = Vec::new();
    source_files(root, &mut files);
    files.sort();
    let mut hits: Vec<TokenHit> = Vec::new();
    for file in files {
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        for token in tokens {
            let mut count = 0_usize;
            for (index, line) in content.lines().enumerate() {
                if line.contains(token) {
                    count += 1;
                    if count <= 4 {
                        hits.push(TokenHit {
                            token: (*token).to_string(),
                            file: file
                                .strip_prefix(root)
                                .unwrap_or(&file)
                                .display()
                                .to_string(),
                            line: index + 1,
                            snippet: line.trim().chars().take(160).collect(),
                        });
                    }
                }
            }
        }
    }
    hits
}

/// Extracts `Variant = N` pairs from `enum ReceiptKind` blocks and their code maps.
fn extract_kinds(root: &Path, label: &str) -> Vec<KindFact> {
    let mut files = Vec::new();
    source_files(root, &mut files);
    files.sort();
    let mut out: Vec<KindFact> = Vec::new();
    for file in files {
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        let Some(position) = content.find("enum ReceiptKind") else {
            continue;
        };
        let block: String = content
            .get(position..)
            .unwrap_or("")
            .lines()
            .take(120)
            .collect::<Vec<_>>()
            .join("\n");
        for line in block.lines() {
            let trimmed = line.trim();
            // Patterns: `Self::VerifiedCook => 6,` and `VerifiedCook = 6,`.
            let parsed = trimmed
                .strip_prefix("Self::")
                .and_then(|rest| rest.split_once("=>"))
                .or_else(|| {
                    if trimmed.starts_with(|c: char| c.is_ascii_uppercase()) {
                        trimmed.split_once('=')
                    } else {
                        None
                    }
                });
            let Some((variant, code)) = parsed else {
                continue;
            };
            let variant = variant.trim().trim_end_matches(',').to_string();
            let code = code.trim().trim_end_matches(',').parse::<u32>().ok();
            let Some(code) = code else {
                continue;
            };
            if variant.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !out
                    .iter()
                    .any(|fact| fact.repo == label && fact.variant == variant)
            {
                out.push(KindFact {
                    repo: label.to_string(),
                    variant,
                    code,
                    file: file
                        .strip_prefix(root)
                        .unwrap_or(&file)
                        .display()
                        .to_string(),
                });
            }
        }
    }
    out
}

/// Discrepancies between the contract and the repository.
fn build_discrepancies(sazn: &[TokenHit], nexus: &[TokenHit], kinds: &[KindFact]) -> Vec<String> {
    let mut out = Vec::new();
    for token in [
        "cook_session_id",
        "declared_steps",
        "step_index",
        "AlreadyAttested",
        "meets_threshold",
    ] {
        if !sazn.iter().any(|hit| hit.token == token) {
            out.push(format!(
                "SAZN: token `{token}` no encontrado (verificar manualmente)"
            ));
        }
    }
    if !nexus.is_empty() && !nexus.iter().any(|hit| hit.token == "v1/acp/receipt") {
        out.push(
            "NexusZT: token `v1/acp/receipt` no encontrado (verificar manualmente)".to_string(),
        );
    }
    if !kinds.iter().any(|kind| kind.code == 1) {
        out.push("No se extrajo ReceiptKind con código 1 (SafetyEvaluation)".to_string());
    }
    if !kinds.iter().any(|kind| kind.code == 6) {
        out.push("No se extrajo ReceiptKind con código 6 (VerifiedCook)".to_string());
    }
    // Known, verified contract-vs-repo differences (documented, not hidden).
    out.push("`sazn-core` expone `detectors::parse_quantity(&str) -> Option<Quantity>` (solo cantidad), no el `parse_quantity::parse` con unidad y nombre que asume SAZN-ORCHESTRATOR §F5: el pipeline separa unidad y nombre en `corpus_extract::core_bridge`.".to_string());
    out.push("`serde_jcs` no está declarado en el workspace: la canonicalización RFC 8785 del dominio entero se implementa en `corpus_extract::canonical` (claves ASCII ordenadas, sin flotantes, probada byte a byte).".to_string());
    out.push("Los crates `corpus-regions`, `corpus-eval` y `corpus-index` del documento se implementan como módulos dentro de los 8 crates pedidos (`sazn-rag-eval` y `corpus-vector`), no como crates separados.".to_string());
    out.push("El registro upstream de `nexus-acp` nombra el código 1 `Decision`; SAZN lo registra como `SafetyEvaluation` (mismo código, nombre de producto distinto).".to_string());
    out
}

/// Renders the facts Markdown.
fn render_markdown(facts: &Facts) -> String {
    let mut out = String::from("# SAZN_REPO_FACTS\n\n");
    let _ = writeln!(out, "- prompt_id: `{}`", facts.prompt_id);
    let _ = writeln!(out, "- generado: `{}`", facts.generated_at);
    let _ = writeln!(out, "- SAZN commit: `{}`", facts.sazn_commit);
    let _ = writeln!(out, "- workspace version: `{}`", facts.workspace_version);
    let _ = writeln!(out, "- NexusZT commit: `{}`\n", facts.nexuszt_commit);

    let _ = writeln!(
        out,
        "## ReceiptKind extraídos\n\n| Repo | Variante | Código | Fichero |\n|---|---|---|---|"
    );
    for kind in &facts.receipt_kinds {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            kind.repo, kind.variant, kind.code, kind.file
        );
    }
    let _ = writeln!(out, "\n## Migraciones SAZN\n");
    for migration in &facts.migrations {
        let _ = writeln!(out, "- `{migration}`");
    }
    let _ = writeln!(out, "\n## Crates SAZN\n");
    for krate in &facts.crates {
        let _ = writeln!(out, "- `{krate}`");
    }
    let _ = writeln!(
        out,
        "\n## Umbrales numéricos\n\n| Token | Fichero:línea | Extracto |\n|---|---|---|"
    );
    for hit in &facts.thresholds {
        let _ = writeln!(
            out,
            "| `{}` | {}:{} | `{}` |",
            hit.token,
            hit.file,
            hit.line,
            hit.snippet.replace('|', "\\|")
        );
    }
    let _ = writeln!(
        out,
        "\n## Tokens SAZN\n\n| Token | Fichero:línea | Extracto |\n|---|---|---|"
    );
    for hit in &facts.hits_sazn {
        let _ = writeln!(
            out,
            "| `{}` | {}:{} | `{}` |",
            hit.token,
            hit.file,
            hit.line,
            hit.snippet.replace('|', "\\|")
        );
    }
    let _ = writeln!(
        out,
        "\n## Tokens NexusZT\n\n| Token | Fichero:línea | Extracto |\n|---|---|---|"
    );
    for hit in &facts.hits_nexuszt {
        let _ = writeln!(
            out,
            "| `{}` | {}:{} | `{}` |",
            hit.token,
            hit.file,
            hit.line,
            hit.snippet.replace('|', "\\|")
        );
    }
    let _ = writeln!(out, "\n## Discrepancias / verificación manual\n");
    for discrepancy in &facts.discrepancies {
        let _ = writeln!(out, "- {discrepancy}");
    }
    let _ = writeln!(
        out,
        "\n## Facts machine-readable\n\n`facts.json` acompaña a este documento.\n"
    );
    out
}
