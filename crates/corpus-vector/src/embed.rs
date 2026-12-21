//! Text embedding backends.
//!
//! Embeddings are machine vectors, not verdicts: `f32` lives here and never
//! crosses into a signed payload. Two backends are provided:
//!
//! - [`HashEmbedder`]: deterministic feature hashing. It proves the wiring
//!   (ingest -> index -> retrieval -> RRF) but carries no semantics, so it
//!   must never be used to declare K14.
//! - [`HttpEmbedder`]: OpenAI-compatible `POST {base}/embeddings` endpoint
//!   (TEI, Infinity, vLLM or a hosted bge-m3). This is the real semantic path.
//!
//! `fastembed`/`candle` are not declared in the workspace: the ONNX and pure
//! Rust bge-m3 backends of the document are replaced by the HTTP endpoint and
//! the substitution is recorded in `informe_discrepancias.md`.

use std::future::Future;
use std::pin::Pin;

/// Boxed sendable future, used to keep the traits object-safe without
/// `futures-util`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A text embedder.
pub trait Embedder: Send + Sync {
    /// Embedding dimension.
    fn dim(&self) -> usize;
    /// Model identifier stored next to every vector.
    fn model(&self) -> &str;
    /// Embeds a batch of texts.
    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, anyhow::Result<Vec<Vec<f32>>>>;
}

/// FNV-1a 64-bit.
fn fnv1a(input: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// `SplitMix64` finalizer.
fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Tokens of a text: normalized words of at least two characters.
fn tokens(text: &str) -> Vec<String> {
    corpus_extract::core_bridge::normalize_text(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| token.chars().count() >= 2)
        .map(str::to_string)
        .collect()
}

/// Adds a signed contribution of `weight` for `token` into the vector.
fn add(vector: &mut [f32], token: &str, weight: f32) {
    let hash = mix64(fnv1a(token));
    let length = u64::try_from(vector.len()).unwrap_or(1);
    let index = usize::try_from(hash % length).unwrap_or(0);
    let sign = if (hash >> 63) & 1 == 0 { 1.0 } else { -1.0 };
    if let Some(slot) = vector.get_mut(index) {
        *slot += sign * weight;
    }
}

/// Deterministic feature-hashing embedding, L2-normalized.
///
/// Not semantic: useful for wiring tests only.
#[must_use]
pub fn embed_hash(text: &str, dim: usize) -> Vec<f32> {
    let mut vector = vec![0_f32; dim.max(1)];
    let words = tokens(text);
    for word in &words {
        add(&mut vector, word, 1.0);
    }
    for pair in words.windows(2) {
        if let [first, second] = pair {
            add(&mut vector, &format!("{first} {second}"), 0.5);
        }
    }
    normalize(&mut vector);
    vector
}

/// L2-normalizes in place (no-op for the zero vector).
fn normalize(vector: &mut [f32]) {
    let norm: f32 = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in vector.iter_mut() {
            *value /= norm;
        }
    }
}

/// Feature-hashing embedder.
#[derive(Debug, Clone)]
pub struct HashEmbedder {
    /// Embedding dimension.
    pub dim: usize,
}

impl Embedder for HashEmbedder {
    fn dim(&self) -> usize {
        self.dim
    }

    fn model(&self) -> &'static str {
        "hash-ngram-v1"
    }

    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, anyhow::Result<Vec<Vec<f32>>>> {
        Box::pin(async move {
            Ok(texts
                .iter()
                .map(|text| embed_hash(text, self.dim))
                .collect())
        })
    }
}

/// OpenAI-compatible embeddings endpoint.
#[derive(Debug, Clone)]
pub struct HttpEmbedder {
    /// Base URL (the `/embeddings` path is appended).
    pub base_url: String,
    /// Model name sent in the request.
    pub model: String,
    /// Optional bearer token.
    pub api_key: Option<String>,
    /// Expected dimension (validated on every response).
    pub dim: usize,
    /// HTTP client.
    pub client: reqwest::Client,
    /// Batch size.
    pub batch: usize,
}

impl HttpEmbedder {
    /// Builds the embedder from `SAZN_EMBED_URL`, `SAZN_EMBED_MODEL`,
    /// `SAZN_EMBED_KEY`.
    ///
    /// # Errors
    ///
    /// Fails when `SAZN_EMBED_URL` is absent or the HTTP client cannot be built.
    pub fn from_env(dim: usize) -> anyhow::Result<Self> {
        let base_url =
            std::env::var("SAZN_EMBED_URL").map_err(|_| anyhow::anyhow!("falta SAZN_EMBED_URL"))?;
        let model = std::env::var("SAZN_EMBED_MODEL").unwrap_or_else(|_| "BAAI/bge-m3".to_string());
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()?;
        Ok(Self {
            base_url,
            model,
            api_key: std::env::var("SAZN_EMBED_KEY").ok(),
            dim,
            client,
            batch: 32,
        })
    }
}

/// Response item of the embeddings endpoint.
#[derive(Debug, serde::Deserialize)]
struct EmbeddingItem {
    embedding: Vec<f32>,
}

/// Response body of the embeddings endpoint.
#[derive(Debug, serde::Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingItem>,
}

impl Embedder for HttpEmbedder {
    fn dim(&self) -> usize {
        self.dim
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, anyhow::Result<Vec<Vec<f32>>>> {
        Box::pin(async move {
            let mut out: Vec<Vec<f32>> = Vec::with_capacity(texts.len());
            for chunk in texts.chunks(self.batch.max(1)) {
                let url = format!("{}/embeddings", self.base_url.trim_end_matches('/'));
                let mut request = self.client.post(&url).json(&serde_json::json!({
                    "model": self.model,
                    "input": chunk,
                    "normalize": true
                }));
                if let Some(key) = &self.api_key {
                    request = request.bearer_auth(key);
                }
                let response: EmbeddingResponse =
                    request.send().await?.error_for_status()?.json().await?;
                if response.data.len() != chunk.len() {
                    anyhow::bail!(
                        "embedding: {} vectores para {} entradas",
                        response.data.len(),
                        chunk.len()
                    );
                }
                for item in response.data {
                    if item.embedding.len() != self.dim {
                        anyhow::bail!(
                            "dimensión {} != {} configurada",
                            item.embedding.len(),
                            self.dim
                        );
                    }
                    out.push(item.embedding);
                }
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{embed_hash, Embedder, HashEmbedder};

    #[test]
    fn hash_embedder_is_deterministic_and_normalized() {
        let first = embed_hash("mole poblano", 64);
        let second = embed_hash("mole poblano", 64);
        assert_eq!(first, second);
        let norm: f32 = first.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4);
        assert_eq!(HashEmbedder { dim: 64 }.model(), "hash-ngram-v1");
    }

    #[test]
    fn similar_texts_have_higher_cosine() {
        let a = embed_hash("chile mulato chocolate almendra mole", 256);
        let b = embed_hash("mole con chile mulato chocolate almendra", 256);
        let c = embed_hash("mascarpone cafe huevo tiramisu", 256);
        let cosine = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>();
        assert!(cosine(&a, &b) > cosine(&a, &c));
    }
}
