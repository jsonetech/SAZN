//! Client of the `NexusZT` trust layer sidecar.
//!
//! Integration is HTTP only: this crate never links `nexus-gateway`, and
//! `nexus-acp` is used at compile time for the shared types and hex helpers.

use std::fmt;

use sazn_receipt::attestation::SafetyAttestation;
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use sazn_receipt::attestation::{SafetyAttestation, SafetyTally};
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
}
