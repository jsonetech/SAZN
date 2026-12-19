//! Contract test for `POST /v1/acp/receipt` (TRUST.md §4).
//!
//! Pins the wire shape both sides must agree on: the request body keys, the
//! success ack, and the structured 4xx error envelope. Runs against a fake
//! transport: no network, no sidecar.

use std::sync::{Arc, Mutex};

use sazn_nexus::{
    HttpRequest, HttpResponse, NexusClient, NexusError, Transport, TransportError, TransportFuture,
};
use sazn_receipt::attestation::{SafetyAttestation, SafetyTally};
use serde_json::Value;

/// Transport replaying one canned response and recording what it received.
#[derive(Clone)]
struct FakeTransport {
    status: u16,
    body: String,
    received: Arc<Mutex<Vec<HttpRequest>>>,
}

impl FakeTransport {
    fn new(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
            received: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn take_requests(&self) -> Vec<HttpRequest> {
        match self.received.lock() {
            Ok(mut guard) => std::mem::take(&mut guard),
            Err(poisoned) => std::mem::take(&mut poisoned.into_inner()),
        }
    }
}

impl Transport for FakeTransport {
    fn send(&self, request: HttpRequest) -> TransportFuture<'_> {
        if let Ok(mut guard) = self.received.lock() {
            guard.push(request);
        }
        let response = HttpResponse {
            status: self.status,
            body: self.body.clone().into_bytes(),
        };
        Box::pin(async move { Ok(response) })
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
        SafetyTally::new(1, 1, 0),
    )
    .unwrap_or_else(|error| unreachable!("fixture must be valid: {error}"))
}

fn field<'a>(value: &'a Value, path: &[&str]) -> &'a Value {
    let mut current = value;
    for key in path {
        match current.get(*key) {
            Some(next) => current = next,
            None => return &Value::Null,
        }
    }
    current
}

#[tokio::test]
async fn request_body_carries_kind_and_integer_payload() {
    let ack = "{\"receipt_id\":\"r-1\",\"leaf_index\":0,\"tree_size\":1,\
               \"signature\":\"aa\",\"prev_hash\":\"bb\"}";
    // The canned ack is invalid on purpose: only the request body matters.
    let transport = FakeTransport::new(200, ack);
    let client = NexusClient::new(transport.clone());
    let _ = client.submit_receipt(&attestation()).await;

    let requests = transport.take_requests();
    let Some(request) = requests.first() else {
        unreachable!("one request was sent");
    };
    assert_eq!(request.path, "/v1/acp/receipt");
    let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
        unreachable!("request body is JSON");
    };
    assert_eq!(field(&body, &["kind"]), "safety_evaluation");
    let payload = field(&body, &["payload"]);
    for key in [
        "result_hash",
        "recipe_checksum",
        "household_ref",
        "engine_version",
        "knowledge_version",
        "evaluated_at_epoch_s",
        "tally",
    ] {
        assert!(payload.get(key).is_some(), "payload is missing {key}");
    }
    assert!(field(&body, &["payload", "result_hash"]).is_array());
    assert!(field(&body, &["payload", "evaluated_at_epoch_s"]).is_i64());
    assert!(field(&body, &["payload", "tally", "members_safe"]).is_u64());
}

#[tokio::test]
async fn success_ack_matches_the_contract() {
    let ack = format!(
        "{{\"receipt_id\":\"r-1\",\"leaf_index\":2,\"tree_size\":3,\
          \"signature\":\"{}\",\"prev_hash\":\"{}\"}}",
        "aa".repeat(64),
        "bb".repeat(32)
    );
    let client = NexusClient::new(FakeTransport::new(200, &ack));
    let ack = client
        .submit_receipt(&attestation())
        .await
        .unwrap_or_else(|error| unreachable!("must succeed: {error}"));
    assert_eq!(ack.receipt_id, "r-1");
    assert_eq!(ack.leaf_index, 2);
    assert_eq!(ack.tree_size, 3);
}

#[tokio::test]
async fn rejection_matches_the_contract() {
    let body = "{\"error\":{\"code\":\"INVALID_RECEIPT\",\"message\":\"bad\",\"retryable\":false}}";
    let client = NexusClient::new(FakeTransport::new(400, body));
    match client.submit_receipt(&attestation()).await {
        Err(NexusError::Rejected {
            code,
            message,
            retryable,
        }) => {
            assert_eq!(code, "INVALID_RECEIPT");
            assert_eq!(message, "bad");
            assert!(!retryable);
        }
        other => unreachable!("expected a rejection, got {other:?}"),
    }
}

#[tokio::test]
async fn unreadable_sidecar_is_a_transport_error() {
    struct Down;
    impl Transport for Down {
        fn send(&self, _request: HttpRequest) -> TransportFuture<'_> {
            Box::pin(async { Err(TransportError::Unreachable("connection refused".to_owned())) })
        }
    }
    let client = NexusClient::new(Down);
    assert!(matches!(
        client.submit_receipt(&attestation()).await,
        Err(NexusError::Transport(_))
    ));
}
