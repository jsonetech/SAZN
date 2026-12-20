//! Provider abstraction: one trait, a deterministic fake and an HTTP client.
//!
//! The capability code depends on [`AiProvider`], never on a concrete
//! transport. Tests use [`FakeProvider`] with scripted replies, so the whole
//! pipeline is deterministic and offline. The real [`HttpProvider`] talks to a
//! configured AI gateway; its API key comes from environment configuration,
//! is held as a [`Redacted`] value and is never logged.
//!
//! Requests carry no tool definitions: a capability can only return text, it
//! cannot act.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::ai::registry::CapabilityId;
use crate::config::Redacted;

/// Boxed completion future keeping [`AiProvider`] object-safe.
pub type CompletionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CompletionResponse, ProviderError>> + Send + 'a>>;

/// Sends one prompt to a model. Implementations must be shareable across tasks.
pub trait AiProvider: Send + Sync {
    /// Runs one completion. The caller owns timeout and retry policy.
    fn complete(&self, request: CompletionRequest) -> CompletionFuture<'_>;
}

/// One request to a model. All fields are trusted except the content of
/// [`Self::user`], which is a delimited untrusted document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRequest {
    /// Capability that produced this request, for attribution.
    pub capability: CapabilityId,
    /// Model id from the registry.
    pub model: String,
    /// Trusted system instructions.
    pub system: String,
    /// Delimited untrusted document.
    pub user: String,
    /// Token cap for the output.
    pub max_output_tokens: u32,
    /// Sampling temperature in basis points (`2000` = 0.20). Integer only.
    pub temperature_bp: u16,
}

/// Token usage reported by the provider, used for budget accounting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct TokenUsage {
    /// Prompt tokens billed.
    pub input_tokens: u32,
    /// Generated tokens billed.
    pub output_tokens: u32,
}

/// One completed generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionResponse {
    /// Raw model output. Untrusted until the schema validates it.
    pub text: String,
    /// Billed usage.
    pub usage: TokenUsage,
}

/// Transport-level failures. Never carries the API key or the prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// The provider did not answer in time.
    #[error("provider timed out")]
    Timeout,
    /// The provider asked the caller to slow down.
    #[error("provider is rate limited")]
    RateLimited,
    /// The provider is unreachable or errored.
    #[error("provider is unavailable")]
    Unavailable,
    /// The provider refused the request (bad key or bad payload).
    #[error("provider rejected the request")]
    Rejected,
    /// The provider answered with something unparseable.
    #[error("provider returned an invalid response")]
    InvalidResponse,
    /// No provider is configured for this deployment.
    #[error("provider is not configured")]
    NotConfigured,
}

impl ProviderError {
    /// Whether retrying the same request may succeed (one retry is allowed).
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Timeout | Self::RateLimited | Self::Unavailable)
    }
}

/// A scripted reply for [`FakeProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeReply {
    /// A successful completion.
    Text(CompletionResponse),
    /// A provider failure.
    Error(ProviderError),
}

impl FakeReply {
    /// Convenience: a text reply with zero usage.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(CompletionResponse {
            text: text.into(),
            usage: TokenUsage::default(),
        })
    }
}

/// Deterministic provider for tests: pops scripted replies in order and
/// records every request it received.
#[derive(Debug, Default)]
pub struct FakeProvider {
    replies: Mutex<VecDeque<FakeReply>>,
    requests: Mutex<Vec<CompletionRequest>>,
}

impl FakeProvider {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<FakeReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Every request received so far, in order.
    #[must_use]
    pub fn requested(&self) -> Vec<CompletionRequest> {
        let requests = self
            .requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        requests.clone()
    }

    /// How many scripted replies are left.
    #[must_use]
    pub fn remaining(&self) -> usize {
        let replies = self
            .replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        replies.len()
    }
}

impl AiProvider for FakeProvider {
    fn complete(&self, request: CompletionRequest) -> CompletionFuture<'_> {
        Box::pin(async move {
            {
                let mut requests = self
                    .requests
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                requests.push(request);
            }
            let reply = {
                let mut replies = self
                    .replies
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                replies.pop_front()
            };
            match reply {
                Some(FakeReply::Text(response)) => Ok(response),
                Some(FakeReply::Error(error)) => Err(error),
                // An empty script is a test bug, not a silent success.
                None => Err(ProviderError::NotConfigured),
            }
        })
    }
}

/// Wire request sent to the gateway. Its shape is SAZN's own contract.
#[derive(Debug, Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    system: &'a str,
    input: &'a str,
    max_output_tokens: u32,
    temperature_bp: u16,
}

/// Wire response expected from the gateway.
#[derive(Debug, Deserialize)]
struct WireResponse {
    output: String,
    #[serde(default)]
    usage: TokenUsage,
}

/// HTTP provider for the configured AI gateway.
///
/// The API key lives in a [`Redacted`] wrapper: `Debug` prints
/// `Redacted(<set>)`, and no error path includes it.
pub struct HttpProvider {
    client: reqwest::Client,
    endpoint: String,
    api_key: Redacted,
}

impl std::fmt::Debug for HttpProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpProvider")
            .field("endpoint", &self.endpoint)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

impl HttpProvider {
    /// Builds the provider against `base_url` (`POST {base}/v1/ai/complete`).
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError::Unavailable`] when the TLS client cannot be
    /// constructed.
    pub fn new(base_url: &str, api_key: Redacted) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|_| ProviderError::Unavailable)?;
        let endpoint = format!("{}/v1/ai/complete", base_url.trim_end_matches('/'));
        Ok(Self {
            client,
            endpoint,
            api_key,
        })
    }

    /// Endpoint this provider posts to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Sends one request. Errors are mapped to [`ProviderError`] without ever
    /// including the request headers (and therefore the key).
    async fn send(&self, request: CompletionRequest) -> Result<CompletionResponse, ProviderError> {
        let body = WireRequest {
            model: &request.model,
            system: &request.system,
            input: &request.user,
            max_output_tokens: request.max_output_tokens,
            temperature_bp: request.temperature_bp,
        };
        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(self.api_key.expose())
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    ProviderError::Timeout
                } else {
                    ProviderError::Unavailable
                }
            })?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(ProviderError::RateLimited);
        }
        if status.is_server_error() {
            return Err(ProviderError::Unavailable);
        }
        if !status.is_success() {
            return Err(ProviderError::Rejected);
        }
        let parsed: WireResponse = response
            .json()
            .await
            .map_err(|_| ProviderError::InvalidResponse)?;
        if parsed.output.is_empty() {
            return Err(ProviderError::InvalidResponse);
        }
        Ok(CompletionResponse {
            text: parsed.output,
            usage: parsed.usage,
        })
    }
}

impl AiProvider for HttpProvider {
    fn complete(&self, request: CompletionRequest) -> CompletionFuture<'_> {
        Box::pin(self.send(request))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AiProvider, CompletionRequest, CompletionResponse, FakeProvider, FakeReply, ProviderError,
        TokenUsage,
    };
    use crate::ai::registry::CapabilityId;
    use crate::config::Redacted;

    fn request() -> CompletionRequest {
        CompletionRequest {
            capability: CapabilityId::ParseRecipeFromHtml,
            model: "test-model".to_owned(),
            system: "system".to_owned(),
            user: "user".to_owned(),
            max_output_tokens: 16,
            temperature_bp: 2_000,
        }
    }

    #[tokio::test]
    async fn fake_pops_replies_in_order_and_records_requests() {
        let fake = FakeProvider::new(vec![
            FakeReply::text("first"),
            FakeReply::Error(ProviderError::Unavailable),
        ]);
        let first = fake.complete(request()).await;
        assert_eq!(
            first,
            Ok(CompletionResponse {
                text: "first".to_owned(),
                usage: TokenUsage::default()
            })
        );
        assert_eq!(
            fake.complete(request()).await,
            Err(ProviderError::Unavailable)
        );
        assert_eq!(fake.requested().len(), 2);
        assert_eq!(fake.remaining(), 0);
        // An exhausted script fails loudly instead of returning empty text.
        assert_eq!(
            fake.complete(request()).await,
            Err(ProviderError::NotConfigured)
        );
    }

    #[test]
    fn only_transient_errors_are_retryable() {
        assert!(ProviderError::Timeout.is_retryable());
        assert!(ProviderError::RateLimited.is_retryable());
        assert!(ProviderError::Unavailable.is_retryable());
        assert!(!ProviderError::Rejected.is_retryable());
        assert!(!ProviderError::InvalidResponse.is_retryable());
        assert!(!ProviderError::NotConfigured.is_retryable());
    }

    #[test]
    fn http_provider_debug_never_prints_the_key() {
        let provider = super::HttpProvider::new(
            "https://ai.example.com",
            Redacted::new("sk-super-secret".to_owned()),
        );
        let rendered = format!("{provider:?}");
        assert!(!rendered.contains("sk-super-secret"));
        assert!(rendered.contains("Redacted"));
    }
}
