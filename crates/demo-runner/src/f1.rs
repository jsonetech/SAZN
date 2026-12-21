//! F1: environment check.
//!
//! Records which tools and credentials are present (never their values),
//! the platform and the available disk. A missing tool is a warning, not a
//! silent omission; disk is reported as unavailable when it cannot be measured
//! without an extra dependency.

use std::path::PathBuf;

use anyhow::Result;
use serde_json::{json, Map, Value};

/// Arguments of the F1 phase.
#[derive(Debug, Clone, clap::Args)]
pub struct F1Args {
    /// Output directory.
    #[arg(long, default_value = "sazn-corpus/01_env")]
    pub out: PathBuf,
}

/// Tools checked by the contract.
const TOOLS: &[&str] = &[
    "git",
    "cargo",
    "rustc",
    "just",
    "rg",
    "curl",
    "psql",
    "tesseract",
    "kaggle",
    "huggingface-cli",
    "python",
    "node",
];

/// Environment variables the pipeline may consume.
const ENV_VARS: &[&str] = &[
    "KAGGLE_USERNAME",
    "KAGGLE_KEY",
    "HF_TOKEN",
    "HUGGINGFACE_TOKEN",
    "SAZN_NEXUS_TOKEN",
    "DATABASE_URL",
    "NEXUSZT_URL",
    "FDC_API_KEY",
    "GITHUB_TOKEN",
    "SAZN_EMBED_URL",
    "SAZN_EMBED_MODEL",
    "SAZN_EMBED_KEY",
    "NEXUSZT_PUBKEY_HEX",
    "SAZN_PII_SALT",
];

/// Runs F1 and writes `entorno.json`.
///
/// # Errors
///
/// Fails when the output cannot be written.
pub fn run(args: &F1Args) -> Result<Value> {
    std::fs::create_dir_all(&args.out)?;
    let mut tools = Map::new();
    let mut warnings: Vec<String> = Vec::new();
    for tool in TOOLS {
        let path = find_binary(tool);
        let version = path.as_ref().and_then(|binary| version_of(binary));
        if path.is_none() {
            warnings.push(format!("binario no encontrado: {tool}"));
        }
        tools.insert(
            (*tool).to_string(),
            json!({"present": path.is_some(), "path": path, "version": version}),
        );
    }
    let mut env = Map::new();
    for variable in ENV_VARS {
        env.insert(
            (*variable).to_string(),
            json!({"present": std::env::var(variable).is_ok()}),
        );
    }
    let report = json!({
        "generated_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "tools": tools,
        "env": env,
        "disk": {
            "available_bytes": Value::Null,
            "total_bytes": Value::Null,
            "available_gib": Value::Null,
            "no_disponible": "fs2 no está declarado en el workspace; medir el disco desde el CLI es deuda declarada (SAZN-ORCHESTRATOR F1)"
        },
        "warnings": warnings
    });
    std::fs::write(
        args.out.join("entorno.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// Finds an executable in `PATH` (Windows extensions included).
fn find_binary(name: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct.display().to_string());
        }
        for extension in ["exe", "cmd", "bat", "ps1"] {
            let candidate = dir.join(format!("{name}.{extension}"));
            if candidate.is_file() {
                return Some(candidate.display().to_string());
            }
        }
    }
    None
}

/// First line of `<tool> --version`.
fn version_of(binary: &str) -> Option<String> {
    let output = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next().unwrap_or("").trim().to_string();
    if first.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return stderr.lines().next().map(|line| line.trim().to_string());
    }
    Some(first)
}

#[cfg(test)]
mod tests {
    use super::find_binary;

    #[test]
    fn finds_a_binary_that_must_exist() {
        // cargo runs the tests, so it is on PATH.
        assert!(find_binary("cargo").is_some());
        assert!(find_binary("definitely-not-a-real-tool-xyz").is_none());
    }
}
