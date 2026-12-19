//! Test doubles shared by the import tests: a fetcher with no sockets.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use url::Url;

use crate::ssrf::{
    HostResolver, HttpTransport, ResolveFuture, SafeFetcher, SsrfPolicy, TransportFuture,
    TransportResponse,
};

/// Resolver answering every host with one public documentation address.
pub(crate) struct FakeResolver;

impl HostResolver for FakeResolver {
    fn resolve<'a>(&'a self, _host: &'a str) -> ResolveFuture<'a> {
        Box::pin(async { Ok(vec![IpAddr::from([93, 184, 216, 34])]) })
    }
}

/// Transport replaying scripted responses and recording requested URLs.
#[derive(Default, Clone)]
pub(crate) struct FakeTransport {
    responses: Arc<Mutex<VecDeque<TransportResponse>>>,
    requested: Arc<Mutex<Vec<String>>>,
}

impl FakeTransport {
    /// Builds a transport that answers with `responses` in order.
    pub(crate) fn with_responses(responses: Vec<TransportResponse>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses.into())),
            requested: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// URLs requested so far, in order.
    pub(crate) fn requested(&self) -> Vec<String> {
        self.requested
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl HttpTransport for FakeTransport {
    fn get<'a>(&'a self, url: &'a Url, _pinned: IpAddr) -> TransportFuture<'a> {
        self.requested
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(url.to_string());
        let response = self
            .responses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front();
        Box::pin(async move {
            response.ok_or_else(|| crate::ssrf::SsrfError::Transport("no response left".to_owned()))
        })
    }
}

/// One scripted HTTP response.
pub(crate) fn response(status: u16, content_type: &str, body: &[u8]) -> TransportResponse {
    TransportResponse {
        status,
        location: None,
        content_type: Some(content_type.to_owned()),
        body: body.to_vec(),
    }
}

/// Fetcher over the fakes, plus a handle to inspect what was requested.
pub(crate) fn fetcher(
    responses: Vec<TransportResponse>,
) -> (SafeFetcher<FakeResolver, FakeTransport>, FakeTransport) {
    let transport = FakeTransport::with_responses(responses);
    (
        SafeFetcher::new(SsrfPolicy::standard(), FakeResolver, transport.clone()),
        transport,
    )
}

/// Parses a fixture URL, failing the test on a typo.
pub(crate) fn url(raw: &str) -> Result<Url, url::ParseError> {
    Url::parse(raw)
}
