//! Release packaging: RO-Crate descriptor and SHA-256 manifest.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use serde_json::{json, Value};

/// One hashed artifact.
struct Artifact {
    path: String,
    bytes: u64,
    sha256: String,
}

/// Hashes every file under `dir` (sorted) and writes `ro-crate-metadata.json`
/// plus `manifest.sha256`.
///
/// # Errors
///
/// Propagates I/O and serialization errors.
pub fn package(dir: &Path, run_id: &str) -> Result<Value> {
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    files.sort();
    let mut artifacts = Vec::with_capacity(files.len());
    for path in files {
        let bytes = std::fs::read(&path)?;
        let size = u64::try_from(bytes.len()).unwrap_or(0);
        artifacts.push(Artifact {
            path: path
                .strip_prefix(dir)
                .unwrap_or(&path)
                .display()
                .to_string(),
            bytes: size,
            sha256: corpus_extract::canonical::sha256_hex(&bytes),
        });
    }

    let graph: Vec<Value> = artifacts
        .iter()
        .map(|artifact| {
            json!({
                "@id": artifact.path,
                "@type": "File",
                "contentSize": artifact.bytes,
                "sha256": artifact.sha256
            })
        })
        .collect();
    let crate_doc = json!({
        "@context": "https://w3id.org/ro/crate/1.1/context",
        "@graph": [
            {"@id": "ro-crate-metadata.json", "@type": "CreativeWork",
             "about": {"@id": "./"}, "conformsTo": {"@id": "https://w3id.org/ro/crate/1.1"}},
            {"@id": "./", "@type": "Dataset",
             "name": format!("SAZN corpus {run_id}"),
             "datePublished": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
             "license": "https://spdx.org/licenses/BUSL-1.1",
             "hasPart": graph}
        ]
    });
    std::fs::write(
        dir.join("ro-crate-metadata.json"),
        serde_json::to_string_pretty(&crate_doc)?,
    )?;

    let mut manifest = String::new();
    for artifact in &artifacts {
        let _ = writeln!(manifest, "{}  {}", artifact.sha256, artifact.path);
    }
    std::fs::write(dir.join("manifest.sha256"), manifest)?;
    Ok(json!({"artifacts": artifacts.len(), "dir": dir.display().to_string()}))
}

/// Recursive file listing.
fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn packages_a_small_directory() {
        let dir = std::env::temp_dir().join("sazn-release-test");
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(dir.join("a.json"), "{}").ok();
        let report = super::package(&dir, "run-test").unwrap_or_else(|_| unreachable!());
        assert_eq!(
            report.get("artifacts").and_then(serde_json::Value::as_u64),
            Some(1)
        );
        assert!(dir.join("manifest.sha256").exists());
        assert!(dir.join("ro-crate-metadata.json").exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
