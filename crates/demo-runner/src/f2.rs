//! F2/F3: source ingestion with per-source license snapshots.
//!
//! The registry is walked in a fixed order. Every source gets a verdict, an
//! entry in `manifiesto_fuentes.json` and, when the license URL is reachable,
//! a byte-exact license snapshot. Sources whose credentials or CLIs are absent
//! are recorded with the exact reason: nothing is fabricated.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use corpus_extract::canonical::sha256_hex;
use corpus_extract::license::{classify, Verdict};
use corpus_extract::registry::{SourceKind, SourceSpec, REGISTRY};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One downloaded artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    /// Path on disk.
    pub path: String,
    /// Size in bytes.
    pub bytes: u64,
    /// SHA-256 hex.
    pub sha256: String,
}

/// Evidence of a license page capture.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseSnapshotRecord {
    /// Exact URL consulted.
    pub url: String,
    /// Local snapshot path.
    pub path: String,
    /// SHA-256 of the snapshot.
    pub sha256: String,
    /// Capture timestamp.
    pub captured_at: String,
    /// Detected verdict (may differ from the declared one: human review).
    pub verdict_detectado: String,
    /// Declared license.
    pub declarado: String,
    /// First 400 characters of the text.
    pub excerpt: String,
}

/// One source in the manifest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Source id.
    pub source_id: String,
    /// Human name.
    pub name: String,
    /// Canonical URL.
    pub url: String,
    /// Fetch mechanism.
    pub kind: String,
    /// Declared license.
    pub declared_license: String,
    /// Verdict.
    pub verdict: String,
    /// Restricted use.
    pub restricted: bool,
    /// License evidence URL.
    #[serde(default)]
    pub license_url: Option<String>,
    /// Captured snapshot.
    #[serde(default)]
    pub license_snapshot: Option<LicenseSnapshotRecord>,
    /// Downloaded files.
    #[serde(default)]
    pub files: Vec<FileRecord>,
    /// Resolved commit (GitHub).
    #[serde(default)]
    pub commit: Option<String>,
    /// Status literal.
    #[serde(default)]
    pub status: Option<String>,
    /// Notes and errors.
    #[serde(default)]
    pub notes: Option<String>,
    /// Fetch timestamp.
    #[serde(default)]
    pub fetched_at: Option<String>,
}

/// The source manifest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// Contract prompt id.
    #[serde(default)]
    pub prompt_id: String,
    /// Generation timestamp.
    #[serde(default)]
    pub generated_at: String,
    /// Sources.
    #[serde(default)]
    pub sources: Vec<ManifestEntry>,
}

impl Manifest {
    /// Loads the manifest or starts an empty one.
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// Persists the manifest atomically.
    fn save(&mut self, path: &Path) -> Result<()> {
        self.prompt_id = corpus_extract::types::PROMPT_ID.to_string();
        self.generated_at = now_rfc3339();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut temporary = path.as_os_str().to_os_string();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, serde_json::to_string_pretty(&self)?)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Updates or inserts one source.
    fn upsert(&mut self, spec: &SourceSpec, update: impl FnOnce(&mut ManifestEntry)) {
        if let Some(entry) = self
            .sources
            .iter_mut()
            .find(|entry| entry.source_id == spec.id)
        {
            update(entry);
        } else {
            let mut entry = ManifestEntry {
                source_id: spec.id.to_string(),
                name: spec.name.to_string(),
                url: spec_url(spec),
                kind: spec.kind.as_str().to_string(),
                declared_license: spec.declared_license.to_string(),
                verdict: spec.verdict.as_str().to_string(),
                restricted: spec.restricted,
                license_url: spec.license_url.map(str::to_string),
                ..ManifestEntry::default()
            };
            update(&mut entry);
            self.sources.push(entry);
        }
    }
}

/// Phase selecting which source kinds are in scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum IngestPhase {
    /// Kaggle/Hugging Face/GitHub datasets.
    Bulk,
    /// Documental harvest (HTTP texts, Gutenberg, Internet Archive).
    Crawl,
}

/// Arguments of F2.
#[derive(Debug, Clone, clap::Args)]
pub struct F2Args {
    /// Raw output directory.
    #[arg(long, default_value = "sazn-corpus/02_raw")]
    pub out: PathBuf,
    /// Manifest path.
    #[arg(long, default_value = "sazn-corpus/manifiesto_fuentes.json")]
    pub manifest: PathBuf,
    /// Only these source ids.
    #[arg(long = "only")]
    pub only: Vec<String>,
    /// Plan only: no download.
    #[arg(long)]
    pub dry_run: bool,
    /// Skip sources already ingested.
    #[arg(long)]
    pub resume: bool,
    /// Skip W2 sources.
    #[arg(long)]
    pub skip_w2: bool,
    /// Maximum bytes per HTTP artifact.
    #[arg(long, default_value_t = 50_000_000)]
    pub max_bytes: u64,
    /// Ingest phase.
    #[arg(long, value_enum, default_value_t = IngestPhase::Crawl)]
    pub phase: IngestPhase,
    /// Internet Archive metadata rows (crawl phase).
    #[arg(long, default_value_t = 20)]
    pub ia_rows: usize,
}

/// Runs F2.
///
/// # Errors
///
/// Fails when the manifest cannot be persisted.
#[allow(clippy::too_many_lines)] // One linear ingest loop over the registry.
pub async fn run(args: &F2Args) -> Result<Value> {
    std::fs::create_dir_all(&args.out)?;
    let mut manifest = Manifest::load(&args.manifest);
    let client = reqwest::Client::builder()
        .user_agent(
            "SAZN-Corpus-Crawler/3.0 (+https://github.com/jsonetech/SAZN; corpus@jsonetech)",
        )
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    let mut ingested = 0_usize;
    let mut errors = 0_usize;

    for spec in REGISTRY {
        if !args.only.is_empty() && !args.only.iter().any(|id| id == spec.id) {
            continue;
        }
        let in_scope = match args.phase {
            IngestPhase::Bulk => matches!(
                spec.kind,
                SourceKind::Kaggle
                    | SourceKind::HuggingFace
                    | SourceKind::GitHub
                    | SourceKind::Manual
            ),
            IngestPhase::Crawl => matches!(spec.kind, SourceKind::Http),
        };
        if !in_scope {
            continue;
        }
        if args.resume {
            let done = manifest
                .sources
                .iter()
                .find(|entry| entry.source_id == spec.id)
                .is_some_and(|entry| {
                    entry.status.as_deref() == Some("ingested")
                        && entry
                            .files
                            .iter()
                            .all(|file| Path::new(&file.path).exists())
                });
            if done {
                continue;
            }
        }
        if !spec.verdict.allows_text_ingest() {
            manifest.upsert(spec, |entry| {
                entry.status = Some("metadata_only".to_string());
                entry.notes = Some(format!(
                    "{}: solo metadatos/URL; no se descarga texto",
                    spec.verdict.as_str()
                ));
            });
            manifest.save(&args.manifest)?;
            continue;
        }
        if args.skip_w2 && spec.verdict == Verdict::W2 {
            manifest.upsert(spec, |entry| {
                entry.status = Some("skipped_w2".to_string());
                entry.notes = Some("W2 omitido por --skip-w2".to_string());
            });
            manifest.save(&args.manifest)?;
            continue;
        }
        if args.dry_run {
            manifest.upsert(spec, |entry| {
                entry.status = Some("dry_run".to_string());
                entry.notes = Some(format!("plan: {:?} {}", spec.kind, spec.locator));
            });
            manifest.save(&args.manifest)?;
            continue;
        }
        if let Some(missing) = spec
            .requires_env
            .iter()
            .find(|key| std::env::var(key).is_err())
        {
            errors += 1;
            manifest.upsert(spec, |entry| {
                entry.status = Some("error_missing_env".to_string());
                entry.notes = Some(format!("falta variable de entorno {missing}"));
            });
            manifest.save(&args.manifest)?;
            continue;
        }
        if matches!(
            spec.kind,
            SourceKind::GitHub | SourceKind::Kaggle | SourceKind::HuggingFace
        ) && args.only.is_empty()
        {
            // Bulk clients/checkouts can be multi-GB: they need explicit
            // selection. This is an operational guard, not a license decision.
            manifest.upsert(spec, |entry| {
                entry.status = Some("skipped_use_only".to_string());
                entry.notes = Some(
                    "fuente bulk: requiere --only <id> (guardia operativa de tamaño)".to_string(),
                );
            });
            manifest.save(&args.manifest)?;
            continue;
        }

        let snapshot = capture_license(&client, spec, &args.out).await;
        let outcome = fetch_source(&client, spec, &args.out, args.max_bytes).await;
        manifest.upsert(spec, |entry| {
            entry.fetched_at = Some(now_rfc3339());
            if let Some(snapshot) = snapshot {
                if snapshot.verdict_detectado != spec.verdict.as_str() {
                    entry.notes = Some(format!(
                        "veredicto detectado {} != declarado {}; revisión humana requerida",
                        snapshot.verdict_detectado,
                        spec.verdict.as_str()
                    ));
                }
                entry.license_snapshot = Some(snapshot);
            }
            match outcome {
                Ok((commit, files)) => {
                    entry.commit = commit;
                    entry.files = files;
                    entry.status = Some("ingested".to_string());
                    ingested += 1;
                }
                Err(error) => {
                    entry.status = Some("error".to_string());
                    entry.notes = Some(format!("{error:#}"));
                    errors += 1;
                }
            }
        });
        manifest.save(&args.manifest)?;
    }

    let ia = if args.phase == IngestPhase::Crawl {
        harvest_internet_archive(&client, &args.out, args.ia_rows).await
    } else {
        Value::Null
    };

    Ok(json!({
        "phase": format!("{:?}", args.phase),
        "ingested": ingested,
        "errors": errors,
        "sources_in_manifest": manifest.sources.len(),
        "manifest": args.manifest.display().to_string(),
        "internet_archive": ia,
    }))
}

/// Canonical URL of a source.
fn spec_url(spec: &SourceSpec) -> String {
    match spec.kind {
        SourceKind::GitHub => format!("https://github.com/{}", spec.locator),
        SourceKind::Kaggle => format!("https://www.kaggle.com/datasets/{}", spec.locator),
        SourceKind::HuggingFace => format!(
            "https://huggingface.co/datasets/{}",
            spec.locator.split('|').next().unwrap_or(spec.locator)
        ),
        SourceKind::Http | SourceKind::Manual => spec.locator.to_string(),
    }
}

/// Current UTC timestamp.
fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Captures the license page of a source.
async fn capture_license(
    client: &reqwest::Client,
    spec: &SourceSpec,
    out: &Path,
) -> Option<LicenseSnapshotRecord> {
    let url = spec.license_url?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let bytes = response.bytes().await.ok()?;
    let directory = out.join("licenses");
    std::fs::create_dir_all(&directory).ok()?;
    let path = directory.join(format!("{}.license.snapshot", spec.id));
    std::fs::write(&path, &bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).to_string();
    let excerpt: String = text.chars().take(400).collect();
    let detected = classify(Some(spec.declared_license), &excerpt);
    Some(LicenseSnapshotRecord {
        url: url.to_string(),
        path: path.display().to_string(),
        sha256: sha256_hex(&bytes),
        captured_at: now_rfc3339(),
        verdict_detectado: detected.as_str().to_string(),
        declarado: spec.declared_license.to_string(),
        excerpt,
    })
}

/// Fetches one source.
async fn fetch_source(
    client: &reqwest::Client,
    spec: &SourceSpec,
    out: &Path,
    max_bytes: u64,
) -> Result<(Option<String>, Vec<FileRecord>)> {
    let directory = out.join(spec.id);
    std::fs::create_dir_all(&directory)?;
    match spec.kind {
        SourceKind::Http => {
            let files = fetch_http(client, spec.locator, &directory, max_bytes).await?;
            Ok((None, files))
        }
        SourceKind::GitHub => {
            let url = format!("https://github.com/{}.git", spec.locator);
            let target = directory.join("repo");
            if target.join(".git").exists() {
                let _ = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&target)
                    .args(["pull", "--ff-only"])
                    .output();
            } else {
                let output = std::process::Command::new("git")
                    .args(["clone", "--depth", "1", &url])
                    .arg(&target)
                    .output()
                    .context("git clone")?;
                anyhow::ensure!(
                    output.status.success(),
                    "git clone falló: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            let commit = std::process::Command::new("git")
                .arg("-C")
                .arg(&target)
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
            Ok((commit, Vec::new()))
        }
        SourceKind::Kaggle => {
            let output = std::process::Command::new("kaggle")
                .args(["datasets", "download", "-d", spec.locator, "-p"])
                .arg(&directory)
                .arg("--unzip")
                .output()
                .context("kaggle CLI ausente")?;
            anyhow::ensure!(
                output.status.success(),
                "kaggle download falló: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            Ok((None, Vec::new()))
        }
        SourceKind::HuggingFace => {
            let (repo, file) = spec
                .locator
                .split_once('|')
                .context("locator HF debe ser repo|fichero")?;
            let output = std::process::Command::new("huggingface-cli")
                .args([
                    "download",
                    repo,
                    file,
                    "--repo-type",
                    "dataset",
                    "--local-dir",
                ])
                .arg(&directory)
                .output()
                .context("huggingface-cli ausente")?;
            anyhow::ensure!(
                output.status.success(),
                "huggingface-cli falló: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            Ok((None, Vec::new()))
        }
        SourceKind::Manual => anyhow::bail!("fuente manual: {}", spec.notes),
    }
}

/// Downloads an HTTP artifact (with a size cap) and hashes it.
async fn fetch_http(
    client: &reqwest::Client,
    url: &str,
    directory: &Path,
    max_bytes: u64,
) -> Result<Vec<FileRecord>> {
    let response = client.get(url).send().await?.error_for_status()?;
    if let Some(length) = response.content_length() {
        anyhow::ensure!(
            length <= max_bytes,
            "artefacto de {length} bytes > máximo {max_bytes}"
        );
    }
    let bytes = response.bytes().await?;
    anyhow::ensure!(
        bytes.len() as u64 <= max_bytes,
        "artefacto supera el máximo de {max_bytes} bytes"
    );
    let name = url
        .rsplit('/')
        .next()
        .unwrap_or("download.bin")
        .split('?')
        .next()
        .unwrap_or("download.bin");
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = directory.join(if safe.is_empty() {
        "download.bin".to_string()
    } else {
        safe
    });
    std::fs::write(&path, &bytes)?;
    Ok(vec![FileRecord {
        path: path.display().to_string(),
        bytes: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
    }])
}

/// Fetches Internet Archive cookbook identifiers (metadata only).
async fn harvest_internet_archive(client: &reqwest::Client, out: &Path, rows: usize) -> Value {
    let url = format!(
        "https://archive.org/advancedsearch.php?q=subject%3ACookbooks&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=year&rows={rows}&page=1&output=json"
    );
    match client.get(&url).send().await {
        Ok(response) => match response.error_for_status() {
            Ok(response) => match response.json::<Value>().await {
                Ok(value) => {
                    let path = out.join("ia_cookbooks.json");
                    std::fs::write(
                        &path,
                        serde_json::to_string_pretty(&value).unwrap_or_default(),
                    )
                    .ok();
                    let count = value
                        .get("response")
                        .and_then(|r| r.get("numFound"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    json!({"ok": true, "num_found": count, "path": path.display().to_string(), "metadata_only": true})
                }
                Err(error) => {
                    json!({"ok": false, "error": format!("JSON de archive.org: {error}")})
                }
            },
            Err(error) => json!({"ok": false, "error": format!("HTTP archive.org: {error}")}),
        },
        Err(error) => json!({"ok": false, "error": format!("red archive.org: {error}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::Manifest;

    #[test]
    fn manifest_round_trips() {
        let dir = std::env::temp_dir().join("sazn-f2-manifest-test");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("manifest.json");
        std::fs::remove_file(&path).ok();
        let mut manifest = Manifest::load(&path);
        assert!(manifest.sources.is_empty());
        let spec =
            corpus_extract::registry::by_id("gutenberg-24407").unwrap_or_else(|| unreachable!());
        manifest.upsert(spec, |entry| entry.status = Some("dry_run".into()));
        assert!(manifest.save(&path).is_ok());
        let reloaded = Manifest::load(&path);
        assert_eq!(reloaded.sources.len(), 1);
        assert_eq!(
            reloaded.sources.first().map(|entry| entry.verdict.as_str()),
            Some("W1")
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
