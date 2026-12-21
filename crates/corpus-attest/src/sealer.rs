//! NexusZT sealing client (`POST /v1/acp/receipt`) and receipt signature
//! verification.
//!
//! Error classification follows the contract: `400` means a rejected payload
//! or kind, `503`/`429` are fail-closed retries, `502`/`504` mean the sidecar
//! is unavailable, and a conflict is an anti-replay duplicate. A receipt is
//! never reported as sealed unless the gateway returned it.

use std::time::Duration;

use crate::store::AttestError;
use serde::{Deserialize, Serialize};

/// Sealer configuration.
#[derive(Debug, Clone)]
pub struct SealerConfig {
    /// Base URL of the gateway.
    pub nexus_base_url: String,
    /// Bearer token.
    pub nexus_token: String,
    /// Per-request timeout.
    pub timeout: Duration,
    /// Retries for `429`/`503`/`502`/`504`.
    pub max_retries: u32,
}

impl Default for SealerConfig {
    fn default() -> Self {
        Self {
            nexus_base_url: "http://127.0.0.1:8081".to_string(),
            nexus_token: String::new(),
            timeout: Duration::from_secs(10),
            max_retries: 3,
        }
    }
}

/// Successful seal response of the gateway.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SealResponse {
    /// Receipt id (`payload_sha256`).
    #[serde(alias = "receiptId", alias = "receipt_id")]
    pub receipt_id: String,
    /// Merkle leaf position.
    #[serde(default, alias = "leafIndex", alias = "leaf_index")]
    pub position: Option<u64>,
    /// Ed25519 signature (hex or base64, as the gateway emits it).
    #[serde(default)]
    pub signature: String,
    /// Previous receipt hash.
    #[serde(default, alias = "prevHash", alias = "prev_hash")]
    pub prev_hash: String,
    /// Tree size after insertion.
    #[serde(default, alias = "treeSize", alias = "tree_size")]
    pub tree_size: Option<u64>,
    /// Kind echoed by the gateway.
    #[serde(default, alias = "kindCode")]
    pub kind_code: Option<u32>,
}

/// Typed sealing errors.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    /// Payload rejected (400): non-canonical JSON or unknown kind.
    #[error("E_RECEIPT_NOT_SEALED (400): payload no canónico o kind desconocido: {0}")]
    InvalidPayload(String),
    /// Fail-closed: the Merkle log could not be written (503/429).
    #[error("E_RECEIPT_NOT_SEALED (503): log no escribible, fail-closed")]
    NotSealed,
    /// Sidecar unavailable (502/504).
    #[error("E_RECEIPT_NOT_SEALED ({0}): sidecar no disponible")]
    SidecarUnavailable(u16),
    /// Anti-replay: the receipt already exists (409 or duplicate detail).
    #[error("E_ALREADY_ATTESTED: el recibo ya existe en el servidor")]
    AlreadyAttested,
    /// Network failure.
    #[error("E_RECEIPT_NETWORK: {0}")]
    Network(String),
    /// Unexpected status.
    #[error("E_RECEIPT_UNEXPECTED ({0}): {1}")]
    Unexpected(u16, String),
}

impl SealError {
    /// Stable machine code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidPayload(_) | Self::NotSealed | Self::SidecarUnavailable(_) => {
                "E_RECEIPT_NOT_SEALED"
            }
            Self::AlreadyAttested => "E_ALREADY_ATTESTED",
            Self::Network(_) => "E_RECEIPT_NETWORK",
            Self::Unexpected(_, _) => "E_RECEIPT_UNEXPECTED",
        }
    }
}

/// Posts a canonical body and returns the gateway response.
///
/// Retries `429`/`503`/`502`/`504` up to `max_retries` with linear backoff,
/// honoring `Retry-After` when present.
///
/// # Errors
///
/// Returns the typed [`SealError`] of the final attempt.
pub async fn post_receipt(
    client: &reqwest::Client,
    base_url: &str,
    token: &str,
    body_json: &str,
) -> Result<SealResponse, SealError> {
    let url = format!("{}/v1/acp/receipt", base_url.trim_end_matches('/'));
    let body: serde_json::Value = serde_json::from_str(body_json)
        .map_err(|error| SealError::InvalidPayload(error.to_string()))?;
    let max_retries = 3_u32;
    let mut last_error = SealError::NotSealed;

    for attempt in 1..=max_retries {
        let response = client
            .post(&url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                last_error = SealError::Network(error.to_string());
                if attempt < max_retries {
                    tokio::time::sleep(Duration::from_secs(u64::from(attempt))).await;
                    continue;
                }
                return Err(last_error);
            }
        };
        let status = response.status().as_u16();
        match status {
            200..=299 => {
                return response
                    .json::<SealResponse>()
                    .await
                    .map_err(|error| SealError::Unexpected(status, error.to_string()));
            }
            400 => {
                let detail = response.text().await.unwrap_or_default();
                return Err(SealError::InvalidPayload(detail));
            }
            409 => return Err(SealError::AlreadyAttested),
            429 | 502 | 503 | 504 => {
                let retry_after = response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(u64::from(attempt));
                last_error = if status == 503 || status == 429 {
                    SealError::NotSealed
                } else {
                    SealError::SidecarUnavailable(status)
                };
                if attempt < max_retries {
                    tokio::time::sleep(Duration::from_secs(retry_after.min(30))).await;
                }
            }
            other => {
                let detail = response.text().await.unwrap_or_default();
                return Err(SealError::Unexpected(other, detail));
            }
        }
    }
    Err(last_error)
}

/// Verifies an Ed25519 receipt signature.
///
/// # Errors
///
/// Returns [`AttestError::InvalidPayload`] for malformed hex keys and
/// [`AttestError::BadSignature`] when verification fails.
pub fn verify_ed25519(
    pubkey_hex: &str,
    message: &[u8],
    signature_hex: &str,
) -> Result<(), AttestError> {
    let key_bytes = corpus_extract::hex::decode(pubkey_hex)?;
    let key: [u8; 32] = key_bytes
        .try_into()
        .map_err(|_| AttestError::InvalidPayload("pubkey debe ser de 32 bytes".into()))?;
    let signature_bytes = corpus_extract::hex::decode(signature_hex)?;
    let signature_arr: [u8; 64] = signature_bytes
        .try_into()
        .map_err(|_| AttestError::InvalidPayload("firma debe ser de 64 bytes".into()))?;
    let verifying_key =
        ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|_| AttestError::BadSignature)?;
    let signature = ed25519_dalek::Signature::from_bytes(&signature_arr);
    verifying_key
        .verify_strict(message, &signature)
        .map_err(|_| AttestError::BadSignature)
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey};

    use super::verify_ed25519;

    #[test]
    fn verifies_a_real_signature_and_rejects_a_bad_one() {
        let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
        let message = b"payload_sha256";
        let signature = signing_key.sign(message);
        let public = corpus_extract::hex::encode(signing_key.verifying_key().as_bytes());
        let signature_hex = corpus_extract::hex::encode(&signature.to_bytes());
        assert!(verify_ed25519(&public, message, &signature_hex).is_ok());
        assert!(verify_ed25519(&public, b"other", &signature_hex).is_err());
        assert!(verify_ed25519("zz", message, &signature_hex).is_err());
    }
}
