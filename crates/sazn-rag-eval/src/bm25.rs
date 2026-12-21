//! Deterministic BM25 baseline over chunk JSONL.
//!
//! This is the lexical reference retriever: the real K14 number must come
//! from `corpus-vector` (PostgreSQL hybrid: lexical + dense + RRF).

// BM25 scores are evaluation numbers: integer counts become f64 locally and
// the hit score is an f32. Neither ever reaches a signed payload.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::Value;

/// Indexed document (one RAG chunk).
#[derive(Debug, Clone)]
pub struct Doc {
    /// Parent recipe id.
    pub recipe_id: String,
    /// Chunk id.
    pub chunk_id: Option<String>,
    /// Recipe title.
    pub title: String,
    /// Country ISO2.
    pub iso2: String,
    /// Chunk text.
    pub text: String,
    /// Chunk metadata.
    pub meta: BTreeMap<String, Value>,
}

/// Retrieval hit.
#[derive(Debug, Clone)]
pub struct Hit {
    /// Parent recipe id.
    pub recipe_id: String,
    /// Chunk id.
    pub chunk_id: Option<String>,
    /// Recipe title.
    pub title: String,
    /// Country ISO2.
    pub iso2: String,
    /// Chunk text.
    pub text: String,
    /// Chunk metadata.
    pub meta: BTreeMap<String, Value>,
    /// Similarity score.
    pub score: f32,
}

/// Synchronous retriever interface.
pub trait Retriever {
    /// Returns the top `k` hits of a query.
    fn retrieve(&self, query: &str, k: usize) -> Vec<Hit>;
}

/// Loads chunks from `chunks_rag.jsonl`.
///
/// # Errors
///
/// Fails on I/O or JSON errors.
pub fn load_docs(path: &Path) -> anyhow::Result<Vec<Doc>> {
    let raw = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(line)
            .map_err(|error| anyhow::anyhow!("chunk línea {}: {error}", index + 1))?;
        let metadata = value.get("metadata").cloned().unwrap_or(Value::Null);
        let meta: BTreeMap<String, Value> = serde_json::from_value(metadata).unwrap_or_default();
        out.push(Doc {
            recipe_id: value
                .get("recipe_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            chunk_id: value.get("id").and_then(Value::as_str).map(str::to_string),
            title: meta
                .get("titulo")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            iso2: meta
                .get("iso2")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            text: value
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            meta,
        });
    }
    Ok(out)
}

/// Tokenizes with the shared culinary normalization.
#[must_use]
pub fn tokenize(input: &str) -> Vec<String> {
    corpus_extract::core_bridge::normalize_text(input)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| token.chars().count() >= 2)
        .map(str::to_string)
        .collect()
}

/// BM25 index (k1 = 1.2, b = 0.75).
#[allow(clippy::cast_precision_loss)] // Term counts become f64 only inside the BM25 score.
pub struct Bm25 {
    docs: Vec<Doc>,
    df: HashMap<String, usize>,
    tf: Vec<HashMap<String, usize>>,
    lens: Vec<usize>,
    avgdl: f64,
}

impl Bm25 {
    /// Builds the index.
    #[must_use]
    pub fn new(docs: Vec<Doc>) -> Self {
        let mut df: HashMap<String, usize> = HashMap::new();
        let mut tf = Vec::with_capacity(docs.len());
        let mut lens = Vec::with_capacity(docs.len());
        for doc in &docs {
            let tokens = tokenize(&format!("{} {}", doc.title, doc.text));
            let mut counts: HashMap<String, usize> = HashMap::new();
            for token in &tokens {
                *counts.entry(token.clone()).or_insert(0) += 1;
            }
            for key in counts.keys() {
                *df.entry(key.clone()).or_insert(0) += 1;
            }
            lens.push(tokens.len());
            tf.push(counts);
        }
        let avgdl = if docs.is_empty() {
            1.0
        } else {
            lens.iter().sum::<usize>() as f64 / docs.len() as f64
        };
        Self {
            docs,
            df,
            tf,
            lens,
            avgdl,
        }
    }

    /// Whether there is nothing to search.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// Number of indexed documents.
    #[must_use]
    pub fn len(&self) -> usize {
        self.docs.len()
    }
}

impl Retriever for Bm25 {
    fn retrieve(&self, query: &str, k: usize) -> Vec<Hit> {
        let k1 = 1.2_f64;
        let b = 0.75_f64;
        let query_tokens = tokenize(query);
        let n = self.docs.len() as f64;
        let mut scored: Vec<(usize, f64)> = Vec::new();
        for (index, doc_tf) in self.tf.iter().enumerate() {
            let mut score = 0.0;
            for token in &query_tokens {
                let Some(frequency) = doc_tf.get(token) else {
                    continue;
                };
                let df = *self.df.get(token).unwrap_or(&0) as f64;
                let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                let dl = self.lens.get(index).copied().unwrap_or(0) as f64;
                let numerator = *frequency as f64 * (k1 + 1.0);
                let denominator = *frequency as f64 + k1 * (1.0 - b + b * dl / self.avgdl);
                score += idf * numerator / denominator;
            }
            if score > 0.0 {
                scored.push((index, score));
            }
        }
        scored.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(left.0.cmp(&right.0))
        });
        scored
            .into_iter()
            .take(k)
            .filter_map(|(index, score)| {
                let doc = self.docs.get(index)?;
                Some(Hit {
                    recipe_id: doc.recipe_id.clone(),
                    chunk_id: doc.chunk_id.clone(),
                    title: doc.title.clone(),
                    iso2: doc.iso2.clone(),
                    text: doc.text.clone(),
                    meta: doc.meta.clone(),
                    score: score as f32,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{tokenize, Bm25, Doc, Retriever};
    use std::collections::BTreeMap;

    fn doc(id: &str, iso2: &str, title: &str, text: &str) -> Doc {
        Doc {
            recipe_id: id.into(),
            chunk_id: None,
            title: title.into(),
            iso2: iso2.into(),
            text: text.into(),
            meta: BTreeMap::new(),
        }
    }

    #[test]
    fn ranks_the_matching_recipe_first() {
        let index = Bm25::new(vec![
            doc(
                "r1",
                "MX",
                "Mole poblano",
                "mole poblano con chile mulato y chocolate",
            ),
            doc("r2", "IT", "Tiramisù", "mascarpone huevo café"),
        ]);
        let hits = index.retrieve("ingredientes mole poblano", 10);
        assert_eq!(hits.first().map(|hit| hit.recipe_id.as_str()), Some("r1"));
        assert!(!index.is_empty());
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn tokenizer_drops_accents_and_short_tokens() {
        let tokens = tokenize("Ají de gallina, 2 cdas");
        assert!(tokens.contains(&"aji".to_string()));
        assert!(!tokens.contains(&"2".to_string()));
    }
}
