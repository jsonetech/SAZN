//! JSONL and directory helpers shared by every phase.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::CorpusResult;

/// Reads a JSONL file into typed records, skipping empty lines.
///
/// # Errors
///
/// Returns [`crate::error::CorpusError::Io`] or
/// [`crate::error::CorpusError::Json`] with the failing line number in the
/// message.
pub fn read_jsonl<T: DeserializeOwned>(path: &Path) -> CorpusResult<Vec<T>> {
    let raw = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let value = serde_json::from_str(line).map_err(|error| {
            crate::error::CorpusError::Parse(format!(
                "{} línea {}: {error}",
                path.display(),
                index + 1
            ))
        })?;
        out.push(value);
    }
    Ok(out)
}

/// Writes typed records as JSONL, one per line.
///
/// # Errors
///
/// Propagates I/O and serialization errors.
pub fn write_jsonl<T: Serialize>(path: &Path, records: &[T]) -> CorpusResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut out = String::new();
    for record in records {
        out.push_str(&serde_json::to_string(record)?);
        out.push('\n');
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// Lists files under `dir` (recursively, sorted) whose extension matches.
///
/// # Errors
///
/// Propagates I/O errors while walking the tree.
pub fn walk_files(dir: &Path, extensions: &[&str]) -> CorpusResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    walk_into(dir, extensions, &mut out)?;
    out.sort();
    Ok(out)
}

/// Recursive helper of [`walk_files`].
fn walk_into(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) -> CorpusResult<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_into(&path, extensions, out)?;
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext))
        {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{read_jsonl, walk_files, write_jsonl};

    #[test]
    fn round_trips_jsonl() {
        let dir = std::env::temp_dir().join("sazn-corpus-jsonl-test");
        let path = dir.join("values.jsonl");
        let values = vec![1_u32, 2, 3];
        assert!(write_jsonl(&path, &values).is_ok());
        assert_eq!(read_jsonl::<u32>(&path).ok(), Some(values));
        let files = walk_files(&dir, &["jsonl"]).unwrap_or_default();
        assert!(files.contains(&path));
        std::fs::remove_dir_all(&dir).ok();
    }
}
