//! Client of the `NexusZT` trust layer sidecar.
//!
//! Integration is HTTP only: this crate never links `nexus-gateway`, and
//! `nexus-acp` is used at compile time for the shared types and hex helpers.

use std::fmt;

use sazn_receipt::attestation::SafetyAttestation;
use sazn_receipt::kinds::ReceiptKind;
use sazn_receipt::receipt::SAFETY_EVALUATION_KIND;
use serde::{Deserialize, Serialize};

use crate::error::NexusError;
use crate::transport::{HttpRequest, Transport};

/// Path of the receipt endpoint on the sidecar.
pub const RECEIPT_PATH: &str = "/v1/acp/receipt";

/// Byte length of a SHA-256 hash.
const HASH_LEN: usize = 32;

/// Byte length of an Ed25519 signature.
const SIGNATURE_LEN: usize = 64;

/// Request body of `POST /v1/acp/receipt` (TRUST.md §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptRequest {
    /// Submission kind (`"safety_evaluation"`).
    pub kind: String,
    /// The attestation to chain.
    pub payload: SafetyAttestation,
}

/// Successful response of `POST /v1/acp/receipt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptAck {
    /// Identifier of the appended receipt.
    pub receipt_id: String,
    /// Leaf position in the receipt log.
    pub leaf_index: u64,
    /// Tree size at append time.
    pub tree_size: u64,
    /// Hex Ed25519 signature of the log over the appended record.
    pub signature: String,
    /// Hex hash of the previous receipt in the chain.
    pub prev_hash: String,
}

/// A receipt sealed by the sidecar for a typed payload.
///
/// The sidecar sends camelCase keys with hex strings; they are decoded into
/// this typed shape here, so callers handle bytes and never parse hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedReceipt {
    /// Identifier of the appended receipt.
    pub receipt_id: [u8; 32],
    /// Leaf position in the receipt log.
    pub leaf_index: u64,
    /// Tree size at append time.
    pub tree_size: u64,
    /// Ed25519 signature of the log over the appended record.
    pub signature: Vec<u8>,
    /// Hash of the previous receipt in the chain.
    pub prev_hash: [u8; 32],
}

impl SealedReceipt {
    /// Full lowercase hex of [`Self::receipt_id`]: the id as the sidecar and
    /// the API return it.
    #[must_use]
    pub fn receipt_id_hex(&self) -> String {
        nexus_acp::encode_hex(&self.receipt_id)
    }
}

/// Structured error envelope returned by the sidecar on 4xx.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ErrorEnvelope {
    /// The error itself.
    pub error: ErrorBody,
}

/// Body of a structured sidecar rejection.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ErrorBody {
    /// Stable machine code.
    pub code: String,
    /// Human-readable message; never rendered to end users.
    pub message: String,
    /// Whether retrying the same request can succeed.
    pub retryable: bool,
}

/// Client of the `NexusZT` trust layer sidecar.
///
/// Holds an optional bearer token, redacted from `Debug` output.
pub struct NexusClient<T> {
    transport: T,
    bearer: Option<String>,
}

impl<T> fmt::Debug for NexusClient<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NexusClient")
            .field("bearer", &self.bearer.as_ref().map(|_| "***"))
            .finish_non_exhaustive()
    }
}

impl<T: Transport> NexusClient<T> {
    /// Creates a client over `transport`, without a bearer token.
    #[must_use]
    pub const fn new(transport: T) -> Self {
        Self {
            transport,
            bearer: None,
        }
    }

    /// Adds the bearer token sent with every request.
    #[must_use]
    pub fn with_bearer(mut self, token: impl Into<String>) -> Self {
        self.bearer = Some(token.into());
        self
    }

    /// Submits an attestation to the sidecar and returns where it was chained.
    ///
    /// # Errors
    ///
    /// Returns [`NexusError`] on timeout, transport failure, a 4xx rejection, a
    /// 5xx, or a response body that does not match the contract.
    pub async fn submit_receipt(
        &self,
        attestation: &SafetyAttestation,
    ) -> Result<ReceiptAck, NexusError> {
        let request = ReceiptRequest {
            kind: SAFETY_EVALUATION_KIND.to_owned(),
            payload: attestation.clone(),
        };
        let body = serde_json::to_vec(&request)
            .map_err(|error| NexusError::Serialization(error.to_string()))?;
        let response = self
            .transport
            .send(HttpRequest {
                path: RECEIPT_PATH.to_owned(),
                bearer: self.bearer.clone(),
                body,
            })
            .await?;
        parse_response(response.status, &response.body)
    }

    /// Submits a typed payload to the sidecar and returns the receipt that
    /// sealed it.
    ///
    /// `kind` is the closed registry entry: its numeric code travels, never a
    /// free-form string. `payload` is the attestation JSON (for a Verified
    /// Cook, `sazn_receipt::payloads::VerifiedCookAttestation`). The transport
    /// posts to [`RECEIPT_PATH`] with the configured bearer token and timeout.
    ///
    /// # Errors
    ///
    /// Returns [`NexusError`] on timeout, transport failure, a structured 4xx
    /// rejection, a 5xx, or a response body that does not match the contract.
    pub async fn post_receipt(
        &self,
        kind: ReceiptKind,
        payload: &serde_json::Value,
    ) -> Result<SealedReceipt, NexusError> {
        let request = KindedReceiptRequest {
            kind_code: kind.code(),
            payload,
        };
        let body = serde_json::to_vec(&request)
            .map_err(|error| NexusError::Serialization(error.to_string()))?;
        let response = self
            .transport
            .send(HttpRequest {
                path: RECEIPT_PATH.to_owned(),
                bearer: self.bearer.clone(),
                body,
            })
            .await?;
        parse_sealed_response(response.status, &response.body)
    }
}

/// Request body of a typed submission: the kind code plus the payload.
#[derive(Serialize)]
struct KindedReceiptRequest<'a> {
    /// Stable numeric code of the receipt kind.
    kind_code: u32,
    /// The attestation to chain.
    payload: &'a serde_json::Value,
}

/// Maps the sidecar's HTTP outcome to the client contract.
fn parse_response(status: u16, body: &[u8]) -> Result<ReceiptAck, NexusError> {
    match status {
        200..=299 => {
            let ack: ReceiptAck = serde_json::from_slice(body)
                .map_err(|error| NexusError::MalformedResponse(error.to_string()))?;
            validate_ack(&ack)?;
            Ok(ack)
        }
        400..=499 => {
            let envelope: ErrorEnvelope = serde_json::from_slice(body)
                .map_err(|error| NexusError::MalformedResponse(error.to_string()))?;
            Err(NexusError::Rejected {
                code: envelope.error.code,
                message: envelope.error.message,
                retryable: envelope.error.retryable,
            })
        }
        500..=599 => Err(NexusError::Upstream { status }),
        other => Err(NexusError::UnexpectedStatus { status: other }),
    }
}

/// Rejects an ack that could not describe a real append: an empty id, a
/// non-hex signature or previous hash, or a position outside the tree.
fn validate_ack(ack: &ReceiptAck) -> Result<(), NexusError> {
    if ack.receipt_id.is_empty() {
        return Err(NexusError::MalformedResponse(
            "receipt_id must not be empty".to_owned(),
        ));
    }
    let signature = nexus_acp::decode_hex(&ack.signature)
        .map_err(|error| NexusError::MalformedResponse(format!("signature: {error}")))?;
    if signature.len() != SIGNATURE_LEN {
        return Err(NexusError::MalformedResponse(
            "signature is not a 64-byte Ed25519 signature in hex".to_owned(),
        ));
    }
    let prev = nexus_acp::decode_hex(&ack.prev_hash)
        .map_err(|error| NexusError::MalformedResponse(format!("prev_hash: {error}")))?;
    if prev.len() != HASH_LEN {
        return Err(NexusError::MalformedResponse(
            "prev_hash is not a 32-byte hash in hex".to_owned(),
        ));
    }
    if ack.tree_size == 0 || ack.leaf_index >= ack.tree_size {
        return Err(NexusError::MalformedResponse(
            "leaf_index must be inside a non-empty tree".to_owned(),
        ));
    }
    Ok(())
}

/// The sealed response exactly as `NexusZT` sends it: camelCase keys with hex
/// strings, plus fields this client does not need (`kid`, `kind`, `proves`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedReceiptWire {
    /// Hex of the appended receipt's hash.
    receipt_id: String,
    /// Leaf position in the receipt log.
    leaf_index: u64,
    /// Tree size at append time.
    tree_size: u64,
    /// Hex Ed25519 signature of the log.
    signature: String,
    /// Hex of the previous receipt's hash.
    prev_hash: String,
}

impl SealedReceiptWire {
    /// Decodes the hex fields into the typed receipt.
    fn into_sealed(self) -> Result<SealedReceipt, NexusError> {
        Ok(SealedReceipt {
            receipt_id: decode_hex_field::<HASH_LEN>(&self.receipt_id, "receipt_id")?,
            leaf_index: self.leaf_index,
            tree_size: self.tree_size,
            signature: nexus_acp::decode_hex(&self.signature)
                .map_err(|error| NexusError::MalformedResponse(format!("signature: {error}")))?,
            prev_hash: decode_hex_field::<HASH_LEN>(&self.prev_hash, "prev_hash")?,
        })
    }
}

/// Decodes one hex field into exactly `N` bytes.
fn decode_hex_field<const N: usize>(value: &str, field: &str) -> Result<[u8; N], NexusError> {
    let bytes = nexus_acp::decode_hex(value)
        .map_err(|error| NexusError::MalformedResponse(format!("{field}: {error}")))?;
    <[u8; N]>::try_from(bytes.as_slice())
        .map_err(|_| NexusError::MalformedResponse(format!("{field} is not {N} bytes of hex")))
}

/// Maps the sidecar's HTTP outcome of a typed submission to the client
/// contract.
fn parse_sealed_response(status: u16, body: &[u8]) -> Result<SealedReceipt, NexusError> {
    match status {
        200..=299 => {
            let wire: SealedReceiptWire = serde_json::from_slice(body)
                .map_err(|error| NexusError::MalformedResponse(error.to_string()))?;
            let sealed = wire.into_sealed()?;
            validate_sealed_receipt(&sealed)?;
            Ok(sealed)
        }
        400..=499 => {
            let envelope: ErrorEnvelope = serde_json::from_slice(body)
                .map_err(|error| NexusError::MalformedResponse(error.to_string()))?;
            Err(NexusError::Rejected {
                code: envelope.error.code,
                message: envelope.error.message,
                retryable: envelope.error.retryable,
            })
        }
        500..=599 => Err(NexusError::Upstream { status }),
        other => Err(NexusError::UnexpectedStatus { status: other }),
    }
}

/// Rejects a sealed receipt that could not describe a real append: an all-zero
/// id (the fixed-size analogue of an empty one), a signature that is not a
/// 64-byte Ed25519 one, or a position outside the tree.
fn validate_sealed_receipt(sealed: &SealedReceipt) -> Result<(), NexusError> {
    if sealed.receipt_id.iter().all(|byte| *byte == 0) {
        return Err(NexusError::MalformedResponse(
            "receipt_id must not be all zeros".to_owned(),
        ));
    }
    if sealed.signature.len() != SIGNATURE_LEN {
        return Err(NexusError::MalformedResponse(
            "signature is not a 64-byte Ed25519 signature".to_owned(),
        ));
    }
    if sealed.tree_size == 0 || sealed.leaf_index >= sealed.tree_size {
        return Err(NexusError::MalformedResponse(
            "leaf_index must be inside a non-empty tree".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use sazn_receipt::attestation::{SafetyAttestation, SafetyTally};
    use sazn_receipt::kinds::ReceiptKind;
    use serde_json::{json, Value};

    use super::{NexusClient, ReceiptAck};
    use crate::error::NexusError;
    use crate::transport::{HttpRequest, HttpResponse, Transport, TransportError, TransportFuture};

    /// Transport that records requests and replays one canned outcome.
    struct FakeTransport {
        outcome: Outcome,
        requests: Mutex<Vec<HttpRequest>>,
    }

    enum Outcome {
        Response(HttpResponse),
        Error(TransportError),
    }

    impl FakeTransport {
        fn responding(status: u16, body: &str) -> Self {
            Self {
                outcome: Outcome::Response(HttpResponse {
                    status,
                    body: body.as_bytes().to_vec(),
                }),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn failing(error: TransportError) -> Self {
            Self {
                outcome: Outcome::Error(error),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn take_requests(&self) -> Vec<HttpRequest> {
            match self.requests.lock() {
                Ok(mut guard) => std::mem::take(&mut guard),
                Err(poisoned) => std::mem::take(&mut poisoned.into_inner()),
            }
        }
    }

    impl Transport for FakeTransport {
        fn send(&self, request: HttpRequest) -> TransportFuture<'_> {
            if let Ok(mut guard) = self.requests.lock() {
                guard.push(request);
            }
            let outcome = match &self.outcome {
                Outcome::Response(response) => Ok(response.clone()),
                Outcome::Error(error) => Err(error.clone()),
            };
            Box::pin(async move { outcome })
        }
    }

    fn attestation() -> SafetyAttestation {
        SafetyAttestation::new(
            [1; 32],
            [2; 32],
            [3; 32],
            "0.1.0",
            "0.4.0",
            1_700_000_000,
            SafetyTally::new(1, 0, 0),
        )
        .unwrap_or_else(|error| unreachable!("fixture must be valid: {error}"))
    }

    fn ack_json() -> String {
        let ack = ReceiptAck {
            receipt_id: "receipt-1".to_owned(),
            leaf_index: 3,
            tree_size: 4,
            signature: "aa".repeat(64),
            prev_hash: "bb".repeat(32),
        };
        serde_json::to_string(&ack)
            .unwrap_or_else(|error| unreachable!("ack must serialize: {error}"))
    }

    #[tokio::test]
    async fn success_returns_the_ack_and_sends_the_contract_body() {
        let transport = FakeTransport::responding(200, &ack_json());
        let client = NexusClient::new(transport).with_bearer("token-1");
        let ack = client
            .submit_receipt(&attestation())
            .await
            .unwrap_or_else(|error| unreachable!("must succeed: {error}"));
        assert_eq!(ack.receipt_id, "receipt-1");
        assert_eq!(ack.leaf_index, 3);
        assert_eq!(ack.tree_size, 4);

        let requests = client.transport.take_requests();
        assert_eq!(requests.len(), 1);
        let Some(request) = requests.first() else {
            unreachable!("one request was sent");
        };
        assert_eq!(request.path, "/v1/acp/receipt");
        assert_eq!(request.bearer.as_deref(), Some("token-1"));
        let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
            unreachable!("body is JSON");
        };
        let field = |path: &[&str]| -> Value {
            let mut current = &body;
            for key in path {
                match current.get(*key) {
                    Some(next) => current = next,
                    None => return Value::Null,
                }
            }
            current.clone()
        };
        assert_eq!(field(&["kind"]), Value::from("safety_evaluation"));
        assert_eq!(field(&["payload", "engine_version"]), Value::from("0.1.0"));
        assert_eq!(field(&["payload", "tally", "members_safe"]), json!(1));
    }

    #[tokio::test]
    async fn timeout_is_mapped() {
        let transport = FakeTransport::failing(TransportError::Timeout);
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::Timeout)
        ));
    }

    #[tokio::test]
    async fn unreachable_is_mapped() {
        let transport = FakeTransport::failing(TransportError::Unreachable("refused".to_owned()));
        let client = NexusClient::new(transport);
        match client.submit_receipt(&attestation()).await {
            Err(NexusError::Transport(detail)) => assert_eq!(detail, "refused"),
            other => unreachable!("expected a transport error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn server_error_is_mapped() {
        let transport = FakeTransport::responding(503, "");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::Upstream { status: 503 })
        ));
    }

    #[tokio::test]
    async fn rejection_is_mapped_with_its_retryability() {
        let body = json!({
            "error": {"code": "RECEIPT_CHAIN_FORK", "message": "seq out of order", "retryable": true}
        })
        .to_string();
        let transport = FakeTransport::responding(409, &body);
        let client = NexusClient::new(transport);
        match client.submit_receipt(&attestation()).await {
            Err(NexusError::Rejected {
                code,
                message,
                retryable,
            }) => {
                assert_eq!(code, "RECEIPT_CHAIN_FORK");
                assert_eq!(message, "seq out of order");
                assert!(retryable);
            }
            other => unreachable!("expected a rejection, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn malformed_success_body_is_mapped() {
        let transport = FakeTransport::responding(200, "not json");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::MalformedResponse(_))
        ));
    }

    #[tokio::test]
    async fn malformed_rejection_body_is_mapped() {
        let transport = FakeTransport::responding(422, "{\"nope\":true}");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::MalformedResponse(_))
        ));
    }

    #[tokio::test]
    async fn an_ack_with_a_bad_signature_is_malformed() {
        let ack = json!({
            "receipt_id": "receipt-1",
            "leaf_index": 0,
            "tree_size": 1,
            "signature": "zz",
            "prev_hash": "bb".repeat(32),
        })
        .to_string();
        let transport = FakeTransport::responding(200, &ack);
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::MalformedResponse(_))
        ));
    }

    #[tokio::test]
    async fn an_ack_with_a_leaf_outside_the_tree_is_malformed() {
        let ack = json!({
            "receipt_id": "receipt-1",
            "leaf_index": 4,
            "tree_size": 4,
            "signature": "aa".repeat(64),
            "prev_hash": "bb".repeat(32),
        })
        .to_string();
        let transport = FakeTransport::responding(200, &ack);
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::MalformedResponse(_))
        ));
    }

    #[tokio::test]
    async fn an_unexpected_status_is_mapped() {
        let transport = FakeTransport::responding(302, "");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client.submit_receipt(&attestation()).await,
            Err(NexusError::UnexpectedStatus { status: 302 })
        ));
    }

    /// A sealed response in the exact shape `NexusZT` sends: camelCase keys,
    /// hex strings and extra fields the client ignores.
    fn sealed_json() -> String {
        json!({
            "receiptId": "07".repeat(32),
            "leafIndex": 3,
            "treeSize": 4,
            "signature": "09".repeat(64),
            "prevHash": "08".repeat(32),
            "kid": "test-kid",
            "kind": 1,
            "proves": "authorship, date and position in the log, not the truth of the attested fact",
        })
        .to_string()
    }

    #[tokio::test]
    async fn post_receipt_sends_the_kind_code_and_payload_with_auth() {
        let transport = FakeTransport::responding(200, &sealed_json());
        let client = NexusClient::new(transport).with_bearer("token-1");
        let payload = json!({"recipe_checksum": [1, 2, 3], "rating_centi": 420});
        let sealed = client
            .post_receipt(ReceiptKind::VerifiedCook, &payload)
            .await
            .unwrap_or_else(|error| unreachable!("must succeed: {error}"));
        assert_eq!(sealed.receipt_id, [7; 32]);
        assert_eq!(sealed.leaf_index, 3);
        assert_eq!(sealed.tree_size, 4);
        assert_eq!(sealed.signature.len(), 64);

        let requests = client.transport.take_requests();
        assert_eq!(requests.len(), 1);
        let Some(request) = requests.first() else {
            unreachable!("one request was sent");
        };
        assert_eq!(request.path, "/v1/acp/receipt");
        assert_eq!(request.bearer.as_deref(), Some("token-1"));
        // The bearer token is a secret: it never appears in a log line.
        let debug = format!("{request:?}");
        assert!(!debug.contains("token-1"), "{debug}");
        assert!(debug.contains("***"));
        let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
            unreachable!("body is JSON");
        };
        assert_eq!(body.get("kind_code"), Some(&json!(2)));
        assert_eq!(body.get("payload"), Some(&payload));
    }

    #[tokio::test]
    async fn post_receipt_timeout_is_mapped() {
        let transport = FakeTransport::failing(TransportError::Timeout);
        let client = NexusClient::new(transport);
        assert!(matches!(
            client
                .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
                .await,
            Err(NexusError::Timeout)
        ));
    }

    #[tokio::test]
    async fn post_receipt_server_error_is_mapped() {
        let transport = FakeTransport::responding(503, "");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client
                .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
                .await,
            Err(NexusError::Upstream { status: 503 })
        ));
    }

    #[tokio::test]
    async fn post_receipt_rejection_is_mapped() {
        let body = json!({
            "error": {"code": "KIND_NOT_ALLOWED", "message": "unknown kind", "retryable": false}
        })
        .to_string();
        let transport = FakeTransport::responding(422, &body);
        let client = NexusClient::new(transport);
        match client
            .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
            .await
        {
            Err(NexusError::Rejected {
                code, retryable, ..
            }) => {
                assert_eq!(code, "KIND_NOT_ALLOWED");
                assert!(!retryable);
            }
            other => unreachable!("expected a rejection, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn post_receipt_malformed_body_is_mapped() {
        let transport = FakeTransport::responding(200, "not json");
        let client = NexusClient::new(transport);
        assert!(matches!(
            client
                .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
                .await,
            Err(NexusError::MalformedResponse(_))
        ));
    }

    #[tokio::test]
    async fn post_receipt_checks_the_sealed_shape() {
        // One field mutated at a time; every other field stays valid.
        let cases = [
            // A signature that is not hex cannot be a real append.
            json!({"signature": "zz"}),
            // A signature that is not 64 bytes cannot be either.
            json!({"signature": "aa"}),
            // A leaf outside the tree cannot describe a position.
            json!({"leafIndex": 4, "treeSize": 4}),
            // An all-zero id is the fixed-size analogue of an empty one.
            json!({"receiptId": "00".repeat(32)}),
            // An id that is not 32 bytes is not a receipt hash.
            json!({"receiptId": "aa"}),
            // Neither is a previous hash of the wrong length.
            json!({"prevHash": "bb"}),
        ];
        for case in cases {
            let mut body: Value = serde_json::from_str(&sealed_json())
                .unwrap_or_else(|error| unreachable!("fixture is JSON: {error}"));
            let Some(fields) = body.as_object_mut() else {
                unreachable!("fixture is an object");
            };
            for (key, value) in match case.as_object() {
                Some(entries) => entries.clone(),
                None => unreachable!("case is an object"),
            } {
                fields.insert(key, value);
            }
            let client = NexusClient::new(FakeTransport::responding(200, &body.to_string()));
            assert!(
                matches!(
                    client
                        .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
                        .await,
                    Err(NexusError::MalformedResponse(_))
                ),
                "{case}"
            );
        }
    }

    #[tokio::test]
    async fn post_receipt_decodes_the_sidecar_hex_response() {
        let client = NexusClient::new(FakeTransport::responding(200, &sealed_json()));
        let sealed = client
            .post_receipt(ReceiptKind::VerifiedCook, &json!({}))
            .await
            .unwrap_or_else(|error| unreachable!("must succeed: {error}"));
        assert_eq!(sealed.receipt_id, [7; 32]);
        assert_eq!(sealed.prev_hash, [8; 32]);
        assert_eq!(sealed.signature, vec![9; 64]);
        assert_eq!(sealed.receipt_id_hex(), "07".repeat(32));
    }
}
