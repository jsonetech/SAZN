//! The injectable HTTP transport under the sidecar client.
//!
//! The trait exists so the client is testable without a network: production
//! uses [`ReqwestTransport`], tests use a fake.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;

use crate::error::NexusError;

/// Boxed future returned by [`Transport::send`].
pub type TransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<HttpResponse, TransportError>> + Send + 'a>>;

/// One HTTP request to the sidecar.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// Path relative to the sidecar base URL, such as `/v1/acp/receipt`.
    pub path: String,
    /// Bearer token, when the sidecar requires one.
    pub bearer: Option<String>,
    /// JSON body.
    pub body: Vec<u8>,
}

// The bearer token is a secret: Debug must never print it.
impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
            .field("path", &self.path)
            .field("bearer", &self.bearer.as_ref().map(|_| "***"))
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// Raw sidecar response, before status mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response body.
    pub body: Vec<u8>,
}

/// Why a request never produced an HTTP response.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The sidecar did not answer within the timeout.
    #[error("the sidecar request timed out")]
    Timeout,
    /// The sidecar could not be reached or the connection failed.
    #[error("the sidecar is unreachable: {0}")]
    Unreachable(String),
}

/// Async HTTP transport, injectable so the client needs no network in tests.
pub trait Transport: Send + Sync {
    /// Sends one request and resolves to the raw response.
    fn send(&self, request: HttpRequest) -> TransportFuture<'_>;
}

/// The real transport: `reqwest` over the sidecar base URL.
pub struct ReqwestTransport {
    client: reqwest::Client,
    base_url: String,
}

impl ReqwestTransport {
    /// Builds a transport for `base_url` with a per-request timeout.
    ///
    /// # Errors
    ///
    /// Returns [`NexusError::Transport`] if the HTTP client cannot be built.
    pub fn new(base_url: impl Into<String>, timeout: Duration) -> Result<Self, NexusError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|error| NexusError::Transport(error.to_string()))?;
        Ok(Self {
            client,
            base_url: base_url.into(),
        })
    }
}

impl fmt::Debug for ReqwestTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReqwestTransport")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl Transport for ReqwestTransport {
    fn send(&self, request: HttpRequest) -> TransportFuture<'_> {
        Box::pin(async move {
            let base = self.base_url.trim_end_matches('/');
            let url = format!("{base}{}", request.path);
            let mut builder = self
                .client
                .post(url)
                .header(CONTENT_TYPE, "application/json")
                .body(request.body);
            if let Some(token) = request.bearer {
                builder = builder.bearer_auth(token);
            }
            let response = builder.send().await.map_err(|error| {
                if error.is_timeout() {
                    TransportError::Timeout
                } else {
                    TransportError::Unreachable(error.to_string())
                }
            })?;
            let status = response.status().as_u16();
            let body = response
                .bytes()
                .await
                .map_err(|error| TransportError::Unreachable(error.to_string()))?
                .to_vec();
            Ok(HttpResponse { status, body })
        })
    }
}
