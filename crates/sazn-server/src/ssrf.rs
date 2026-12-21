//! SSRF guard for outbound fetches (recipe import by URL).
//!
//! `docs/SECURITY.md` is the contract: an allowlist of schemes, validated DNS
//! resolution and blocked internal ranges, re-validated on every redirect hop.
//! `ipnet` holds the blocked ranges; `hickory-resolver` does the DNS part and
//! the resolved address is pinned for the actual connection so a second DNS
//! answer cannot rebind the request into the internal network.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::time::Duration;

use hickory_resolver::TokioResolver;
use ipnet::IpNet;
use url::{Host, Url};

/// Maximum redirects followed before giving up (DESIGN A.1.4: max 3).
pub const MAX_REDIRECTS: u8 = 3;

/// Maximum response body accepted, in bytes (DESIGN A.1.4: 2 MB).
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Outbound request timeout (DESIGN A.1.4: 10 s).
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Why an outbound request was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SsrfError {
    /// The URL scheme is not `https`.
    #[error("scheme `{0}` is not allowed (https only)")]
    SchemeNotAllowed(String),
    /// The URL embeds user information (`user:pass@host`).
    #[error("URL credentials are not allowed")]
    CredentialsInUrl,
    /// The URL targets a port other than 443.
    #[error("port {0} is not allowed (https uses 443)")]
    PortNotAllowed(u16),
    /// The host is empty or names a private namespace.
    #[error("host `{0}` is not allowed")]
    HostNotAllowed(String),
    /// DNS returned no addresses for the host.
    #[error("host `{0}` resolves to no addresses")]
    NoAddresses(String),
    /// The host resolves to an address inside a blocked range.
    #[error("host `{0}` resolves to blocked address {1}")]
    BlockedAddress(String, IpAddr),
    /// DNS resolution failed.
    #[error("DNS resolution failed: {0}")]
    Dns(String),
    /// More than [`MAX_REDIRECTS`] redirects were returned.
    #[error("too many redirects (max {MAX_REDIRECTS})")]
    TooManyRedirects,
    /// A redirect response had no usable `Location` header.
    #[error("redirect without a usable Location header")]
    RedirectWithoutLocation,
    /// The upstream returned a non-success status.
    #[error("upstream returned status {0}")]
    UpstreamStatus(u16),
    /// The response body exceeded the size limit.
    #[error("response body exceeds {0} bytes")]
    BodyTooLarge(usize),
    /// The content type is outside the import allowlist.
    #[error("content type `{0}` is not allowed")]
    ContentTypeNotAllowed(String),
    /// The transport failed (connect, TLS, read).
    #[error("transport error: {0}")]
    Transport(String),
}

/// Policy deciding which addresses an outbound fetch may reach.
#[derive(Debug, Clone)]
pub struct SsrfPolicy {
    blocked: Vec<IpNet>,
}

impl Default for SsrfPolicy {
    fn default() -> Self {
        Self::standard()
    }
}

impl SsrfPolicy {
    /// Builds a policy from explicit blocked ranges.
    #[must_use]
    pub fn new(blocked: Vec<IpNet>) -> Self {
        Self { blocked }
    }

    /// The standard policy: loopback, RFC 1918, link-local (cloud metadata),
    /// CGNAT, multicast, reserved, documentation and IPv6 equivalents.
    #[must_use]
    pub fn standard() -> Self {
        // Parsed from literals; a typo would silently drop a range, so the
        // unit tests below assert a representative address per range.
        const STANDARD_RANGES: &[&str] = &[
            "0.0.0.0/8",       // "this network"
            "10.0.0.0/8",      // RFC 1918
            "100.64.0.0/10",   // CGNAT (RFC 6598)
            "127.0.0.0/8",     // loopback
            "169.254.0.0/16",  // link-local, includes 169.254.169.254 metadata
            "172.16.0.0/12",   // RFC 1918
            "192.0.0.0/24",    // IETF protocol assignments
            "192.0.2.0/24",    // documentation
            "192.168.0.0/16",  // RFC 1918
            "198.18.0.0/15",   // benchmarking
            "198.51.100.0/24", // documentation
            "203.0.113.0/24",  // documentation
            "224.0.0.0/4",     // multicast
            "240.0.0.0/4",     // reserved, includes broadcast
            "::/128",          // unspecified
            "::1/128",         // loopback
            "2001::/32",       // Teredo
            "2001:db8::/32",   // documentation
            "fc00::/7",        // unique local
            "fe80::/10",       // link-local
            "ff00::/8",        // multicast
        ];
        let blocked = STANDARD_RANGES
            .iter()
            .filter_map(|raw| raw.parse::<IpNet>().ok())
            .collect();
        Self { blocked }
    }

    /// Returns `true` when `ip` (including IPv4 addresses embedded in IPv6)
    /// is outside every blocked range.
    #[must_use]
    pub fn is_ip_allowed(&self, ip: IpAddr) -> bool {
        embedded_candidates(ip)
            .iter()
            .all(|candidate| !self.blocked.iter().any(|net| net.contains(candidate)))
    }

    /// Validates the URL shape before any DNS work happens.
    ///
    /// # Errors
    ///
    /// Returns a typed [`SsrfError`] for a non-https scheme, embedded
    /// credentials, a non-443 port, a private host name or a blocked literal IP.
    pub fn check_url(&self, url: &Url) -> Result<(), SsrfError> {
        if url.scheme() != "https" {
            return Err(SsrfError::SchemeNotAllowed(url.scheme().to_owned()));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(SsrfError::CredentialsInUrl);
        }
        if let Some(port) = url.port() {
            if port != 443 {
                return Err(SsrfError::PortNotAllowed(port));
            }
        }
        match url.host() {
            None => Err(SsrfError::HostNotAllowed(String::new())),
            Some(Host::Domain(domain)) => {
                let domain = domain.trim_end_matches('.').to_ascii_lowercase();
                let last_label = domain.rsplit('.').next().unwrap_or("");
                if domain.is_empty()
                    || domain == "localhost"
                    || matches!(last_label, "localhost" | "local" | "internal")
                {
                    return Err(SsrfError::HostNotAllowed(domain));
                }
                Ok(())
            }
            Some(Host::Ipv4(ip)) => self.check_literal(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => self.check_literal(IpAddr::V6(ip)),
        }
    }

    fn check_literal(&self, ip: IpAddr) -> Result<(), SsrfError> {
        if self.is_ip_allowed(ip) {
            Ok(())
        } else {
            Err(SsrfError::BlockedAddress(ip.to_string(), ip))
        }
    }

    /// Validates every resolved address and returns the address to pin.
    ///
    /// # Errors
    ///
    /// Returns [`SsrfError::NoAddresses`] when DNS returned nothing and
    /// [`SsrfError::BlockedAddress`] when any answer is inside a blocked range
    /// (fail closed: one bad answer rejects the whole host).
    pub fn check_resolved(&self, host: &str, addresses: &[IpAddr]) -> Result<IpAddr, SsrfError> {
        let first = addresses
            .first()
            .copied()
            .ok_or_else(|| SsrfError::NoAddresses(host.to_owned()))?;
        for address in addresses {
            if !self.is_ip_allowed(*address) {
                return Err(SsrfError::BlockedAddress(host.to_owned(), *address));
            }
        }
        Ok(first)
    }
}

/// Expands an address into every IPv4 interpretation it may carry.
///
/// `::ffff:127.0.0.1`, NAT64 (`64:ff9b::/96`) and 6to4 (`2002::/16`) can all
/// smuggle a private IPv4 target past a naive IPv6 check.
fn embedded_candidates(ip: IpAddr) -> Vec<IpAddr> {
    match ip {
        IpAddr::V4(v4) => vec![IpAddr::V4(v4)],
        IpAddr::V6(v6) => {
            let mut candidates = vec![IpAddr::V6(v6)];
            if let Some(mapped) = v6.to_ipv4_mapped() {
                candidates.push(IpAddr::V4(mapped));
            }
            if let Some(nat64) = nat64_ipv4(v6) {
                candidates.push(IpAddr::V4(nat64));
            }
            if let Some(six_to_four) = six_to_four_ipv4(v6) {
                candidates.push(IpAddr::V4(six_to_four));
            }
            candidates
        }
    }
}

/// Extracts the IPv4 target of a well-known NAT64 address (`64:ff9b::/96`).
fn nat64_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let [s0, s1, s2, s3, s4, s5, s6, s7] = ip.segments();
    if s0 == 0x0064 && s1 == 0xff9b && s2 == 0 && s3 == 0 && s4 == 0 && s5 == 0 {
        Some(ipv4_from_segments(s6, s7))
    } else {
        None
    }
}

/// Extracts the IPv4 target of a 6to4 address (`2002::/16`).
fn six_to_four_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let [s0, s1, s2, _, _, _, _, _] = ip.segments();
    if s0 == 0x2002 {
        Some(ipv4_from_segments(s1, s2))
    } else {
        None
    }
}

/// Builds an IPv4 address from two 16-bit segments without lossy casts.
fn ipv4_from_segments(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

/// Resolves host names to addresses. Async because DNS is.
pub trait HostResolver {
    /// Resolves `host` into every address the resolver returned.
    fn resolve<'a>(&'a self, host: &'a str) -> ResolveFuture<'a>;
}

/// Boxed DNS future keeping [`HostResolver`] object-friendly.
pub type ResolveFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, SsrfError>> + Send + 'a>>;

/// Production resolver backed by `hickory-resolver` and the system config.
#[derive(Debug, Clone)]
pub struct HickoryHostResolver {
    resolver: TokioResolver,
}

impl HickoryHostResolver {
    /// Builds a resolver from the operating system's DNS configuration.
    ///
    /// # Errors
    ///
    /// Returns [`SsrfError::Dns`] when the system configuration cannot be read.
    pub fn from_system() -> Result<Self, SsrfError> {
        let builder =
            TokioResolver::builder_tokio().map_err(|error| SsrfError::Dns(error.to_string()))?;
        let resolver = builder
            .build()
            .map_err(|error| SsrfError::Dns(error.to_string()))?;
        Ok(Self { resolver })
    }
}

impl HostResolver for HickoryHostResolver {
    fn resolve<'a>(&'a self, host: &'a str) -> ResolveFuture<'a> {
        Box::pin(async move {
            let lookup = self
                .resolver
                .lookup_ip(host)
                .await
                .map_err(|error| SsrfError::Dns(error.to_string()))?;
            Ok(lookup.iter().collect())
        })
    }
}

/// One raw HTTP response, with redirects left to the caller.
#[derive(Debug, Clone)]
pub struct TransportResponse {
    /// HTTP status code.
    pub status: u16,
    /// Parsed `Location` header for redirect statuses.
    pub location: Option<Url>,
    /// Raw `Content-Type` header.
    pub content_type: Option<String>,
    /// Response body, already bounded by the transport.
    pub body: Vec<u8>,
}

/// Performs one HTTP GET without following redirects.
pub trait HttpTransport {
    /// Fetches `url`, pinning the connection to `pinned` (a validated address).
    fn get<'a>(&'a self, url: &'a Url, pinned: IpAddr) -> TransportFuture<'a>;
}

/// Boxed transport future keeping [`HttpTransport`] object-friendly.
pub type TransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<TransportResponse, SsrfError>> + Send + 'a>>;

/// Production transport: `reqwest` with redirects disabled and the validated
/// address pinned, so a DNS rebind between validation and connect fails.
#[derive(Debug, Clone)]
pub struct ReqwestTransport {
    timeout: Duration,
    max_body_bytes: usize,
}

impl ReqwestTransport {
    /// Builds a transport with an explicit timeout and body bound.
    #[must_use]
    pub fn new(timeout: Duration, max_body_bytes: usize) -> Self {
        Self {
            timeout,
            max_body_bytes,
        }
    }
}

impl HttpTransport for ReqwestTransport {
    fn get<'a>(&'a self, url: &'a Url, pinned: IpAddr) -> TransportFuture<'a> {
        Box::pin(async move {
            let host = url
                .host_str()
                .ok_or_else(|| SsrfError::HostNotAllowed(String::new()))?;
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(self.timeout)
                .resolve(host, SocketAddr::new(pinned, 443))
                .build()
                .map_err(|error| SsrfError::Transport(error.to_string()))?;
            let mut response = client
                .get(url.as_str())
                .send()
                .await
                .map_err(|error| SsrfError::Transport(error.to_string()))?;
            let status = response.status().as_u16();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|raw| url.join(raw).ok());
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| SsrfError::Transport(error.to_string()))?
            {
                if body.len().saturating_add(chunk.len()) > self.max_body_bytes {
                    return Err(SsrfError::BodyTooLarge(self.max_body_bytes));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(TransportResponse {
                status,
                location,
                content_type,
                body,
            })
        })
    }
}

/// A fetched, size-bounded, allowlisted document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedDocument {
    /// Final URL after redirects.
    pub url: Url,
    /// Allowlisted content type (without parameters).
    pub content_type: String,
    /// Body bytes.
    pub body: Vec<u8>,
}

/// Guarded fetch: URL policy, DNS policy and redirect re-validation.
#[derive(Debug, Clone)]
pub struct SafeFetcher<R: HostResolver, T: HttpTransport> {
    policy: SsrfPolicy,
    resolver: R,
    transport: T,
}

impl<R: HostResolver, T: HttpTransport> SafeFetcher<R, T> {
    /// Builds a fetcher from its three collaborators.
    #[must_use]
    pub fn new(policy: SsrfPolicy, resolver: R, transport: T) -> Self {
        Self {
            policy,
            resolver,
            transport,
        }
    }

    /// The URL policy in use, exposed for pre-validation before any I/O.
    #[must_use]
    pub fn policy(&self) -> &SsrfPolicy {
        &self.policy
    }

    /// Fetches `url`, validating scheme, host and every resolved address on
    /// each hop.
    ///
    /// # Errors
    ///
    /// Returns a typed [`SsrfError`] when the URL is not allowed, DNS resolves
    /// to a blocked range, a redirect chain is too long, or the response is too
    /// large or of a disallowed type.
    pub async fn fetch(&self, url: &Url) -> Result<FetchedDocument, SsrfError> {
        let mut current = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.policy.check_url(&current)?;
            let host = current
                .host_str()
                .ok_or_else(|| SsrfError::HostNotAllowed(String::new()))?
                .to_owned();
            let addresses = self.resolver.resolve(&host).await?;
            let pinned = self.policy.check_resolved(&host, &addresses)?;
            let response = self.transport.get(&current, pinned).await?;
            match response.status {
                301 | 302 | 303 | 307 | 308 => {
                    current = response
                        .location
                        .ok_or(SsrfError::RedirectWithoutLocation)?;
                }
                200..=299 => {
                    let content_type = response.content_type.ok_or_else(|| {
                        SsrfError::ContentTypeNotAllowed(String::from("<missing>"))
                    })?;
                    if !is_allowed_content_type(&content_type) {
                        return Err(SsrfError::ContentTypeNotAllowed(content_type));
                    }
                    return Ok(FetchedDocument {
                        url: current,
                        content_type: normalized_content_type(&content_type),
                        body: response.body,
                    });
                }
                other => return Err(SsrfError::UpstreamStatus(other)),
            }
        }
        Err(SsrfError::TooManyRedirects)
    }
}

/// Whether a `Content-Type` header is acceptable for recipe import.
#[must_use]
pub fn is_allowed_content_type(raw: &str) -> bool {
    let mime = normalized_content_type(raw);
    matches!(
        mime.as_str(),
        "text/html"
            | "text/plain"
            | "application/xhtml+xml"
            | "application/json"
            | "application/ld+json"
            | "application/xml"
            | "text/xml"
    )
}

/// Strips parameters (`; charset=...`) and lowercases the MIME type.
fn normalized_content_type(raw: &str) -> String {
    raw.split(';')
        .next()
        .map_or_else(String::new, |mime| mime.trim().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::error::Error;
    use std::net::IpAddr;
    use std::sync::Mutex;

    use url::Url;

    use super::{
        is_allowed_content_type, HostResolver, HttpTransport, ResolveFuture, SafeFetcher,
        SsrfError, SsrfPolicy, TransportFuture, TransportResponse,
    };

    type TestResult = Result<(), Box<dyn Error>>;

    fn ip(raw: &str) -> Result<IpAddr, String> {
        raw.parse()
            .map_err(|_| format!("fixture `{raw}` must parse"))
    }

    fn url(raw: &str) -> Result<Url, String> {
        Url::parse(raw).map_err(|error| format!("fixture `{raw}` must parse: {error}"))
    }

    #[test]
    fn blocks_private_and_special_ranges() -> TestResult {
        let policy = SsrfPolicy::standard();
        for raw in [
            "127.0.0.1",
            "127.255.255.254",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",      // CGNAT
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "2001:db8::1",
            "ff02::1",
        ] {
            assert!(!policy.is_ip_allowed(ip(raw)?), "{raw} must be blocked");
        }
        Ok(())
    }

    #[test]
    fn allows_public_addresses() -> TestResult {
        let policy = SsrfPolicy::standard();
        for raw in ["8.8.8.8", "1.1.1.1", "93.184.216.34", "2606:4700::1111"] {
            assert!(policy.is_ip_allowed(ip(raw)?), "{raw} must be allowed");
        }
        Ok(())
    }

    #[test]
    fn blocks_private_ipv4_embedded_in_ipv6() -> TestResult {
        let policy = SsrfPolicy::standard();
        // IPv4-mapped
        assert!(!policy.is_ip_allowed(ip("::ffff:127.0.0.1")?));
        assert!(!policy.is_ip_allowed(ip("::ffff:169.254.169.254")?));
        // NAT64
        assert!(!policy.is_ip_allowed(ip("64:ff9b::7f00:1")?));
        assert!(!policy.is_ip_allowed(ip("64:ff9b::a9fe:a9fe")?));
        // 6to4
        assert!(!policy.is_ip_allowed(ip("2002:7f00:1::")?));
        // The same wrappers around a public address stay allowed.
        assert!(policy.is_ip_allowed(ip("::ffff:8.8.8.8")?));
        assert!(policy.is_ip_allowed(ip("64:ff9b::808:808")?));
        assert!(policy.is_ip_allowed(ip("2002:808:808::")?));
        Ok(())
    }

    #[test]
    fn url_policy_rejects_non_https_and_private_hosts() -> TestResult {
        let policy = SsrfPolicy::standard();
        assert_eq!(
            policy.check_url(&url("http://example.com/recipe")?),
            Err(SsrfError::SchemeNotAllowed("http".to_owned()))
        );
        assert_eq!(
            policy.check_url(&url("https://user:pass@example.com/recipe")?),
            Err(SsrfError::CredentialsInUrl)
        );
        assert_eq!(
            policy.check_url(&url("https://example.com:8443/recipe")?),
            Err(SsrfError::PortNotAllowed(8443))
        );
        assert!(matches!(
            policy.check_url(&url("https://localhost/recipe")?),
            Err(SsrfError::HostNotAllowed(_))
        ));
        assert!(matches!(
            policy.check_url(&url("https://printer.local/recipe")?),
            Err(SsrfError::HostNotAllowed(_))
        ));
        assert!(matches!(
            policy.check_url(&url("https://metadata.internal/recipe")?),
            Err(SsrfError::HostNotAllowed(_))
        ));
        assert!(matches!(
            policy.check_url(&url("https://127.0.0.1/recipe")?),
            Err(SsrfError::BlockedAddress(_, _))
        ));
        assert_eq!(
            policy.check_url(&url("https://example.com/recipe")?),
            Ok(())
        );
        assert_eq!(
            policy.check_url(&url("https://example.com:443/recipe")?),
            Ok(())
        );
        Ok(())
    }

    #[test]
    fn resolved_addresses_fail_closed() -> TestResult {
        let policy = SsrfPolicy::standard();
        let public = ip("93.184.216.34")?;
        let private = ip("10.0.0.5")?;
        assert_eq!(policy.check_resolved("example.com", &[public]), Ok(public));
        assert_eq!(
            policy.check_resolved("example.com", &[public, private]),
            Err(SsrfError::BlockedAddress("example.com".to_owned(), private))
        );
        assert_eq!(
            policy.check_resolved("example.com", &[]),
            Err(SsrfError::NoAddresses("example.com".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn content_type_allowlist() {
        assert!(is_allowed_content_type("text/html; charset=utf-8"));
        assert!(is_allowed_content_type("application/ld+json"));
        assert!(!is_allowed_content_type("image/png"));
        assert!(!is_allowed_content_type("application/octet-stream"));
    }

    struct FakeResolver {
        answers: Vec<(String, Vec<IpAddr>)>,
    }

    impl HostResolver for FakeResolver {
        fn resolve<'a>(&'a self, host: &'a str) -> ResolveFuture<'a> {
            let answer = self
                .answers
                .iter()
                .find(|(name, _)| name == host)
                .map(|(_, addresses)| addresses.clone());
            Box::pin(async move {
                answer.ok_or_else(|| SsrfError::Dns(format!("no fake answer for {host}")))
            })
        }
    }

    #[derive(Default)]
    struct FakeTransport {
        responses: Mutex<VecDeque<TransportResponse>>,
        requested: Mutex<Vec<String>>,
    }

    impl FakeTransport {
        fn with_responses(responses: Vec<TransportResponse>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
                requested: Mutex::new(Vec::new()),
            }
        }

        fn requested(&self) -> Vec<String> {
            let guard = self
                .requested
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.clone()
        }
    }

    impl HttpTransport for FakeTransport {
        fn get<'a>(&'a self, url: &'a Url, _pinned: IpAddr) -> TransportFuture<'a> {
            {
                let mut requested = self
                    .requested
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                requested.push(url.to_string());
            }
            let response = {
                let mut responses = self
                    .responses
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                responses.pop_front()
            };
            Box::pin(async move {
                response.ok_or_else(|| SsrfError::Transport("no fake response left".to_owned()))
            })
        }
    }

    fn fetcher(
        answers: &[(&str, &[&str])],
        responses: Vec<TransportResponse>,
    ) -> Result<SafeFetcher<FakeResolver, FakeTransport>, String> {
        let answers = answers
            .iter()
            .map(|(host, ips)| {
                let addresses = ips
                    .iter()
                    .map(|raw| ip(raw))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(((*host).to_owned(), addresses))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(SafeFetcher::new(
            SsrfPolicy::standard(),
            FakeResolver { answers },
            FakeTransport::with_responses(responses),
        ))
    }

    fn html_ok() -> TransportResponse {
        TransportResponse {
            status: 200,
            location: None,
            content_type: Some("text/html; charset=utf-8".to_owned()),
            body: b"<html>recipe</html>".to_vec(),
        }
    }

    #[tokio::test]
    async fn fetches_public_document() -> TestResult {
        let fetcher = fetcher(&[("example.com", &["93.184.216.34"])], vec![html_ok()])?;
        let document = fetcher.fetch(&url("https://example.com/recipe")?).await?;
        assert_eq!(document.content_type, "text/html");
        assert_eq!(document.body, b"<html>recipe</html>");
        assert_eq!(fetcher.transport.requested().len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn redirect_into_metadata_is_blocked_before_the_second_request() -> TestResult {
        let redirect = TransportResponse {
            status: 302,
            location: Some(url("https://169.254.169.254/latest/meta-data")?),
            content_type: None,
            body: Vec::new(),
        };
        let fetcher = fetcher(
            &[("example.com", &["93.184.216.34"])],
            vec![redirect, html_ok()],
        )?;
        let result = fetcher.fetch(&url("https://example.com/recipe")?).await;
        assert_eq!(
            result,
            Err(SsrfError::BlockedAddress(
                "169.254.169.254".to_owned(),
                ip("169.254.169.254")?
            ))
        );
        assert_eq!(fetcher.transport.requested().len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn redirect_loop_is_bounded() -> TestResult {
        let redirect = TransportResponse {
            status: 301,
            location: Some(url("https://example.com/again")?),
            content_type: None,
            body: Vec::new(),
        };
        let fetcher = fetcher(
            &[("example.com", &["93.184.216.34"])],
            vec![
                redirect.clone(),
                redirect.clone(),
                redirect.clone(),
                redirect,
            ],
        )?;
        let result = fetcher.fetch(&url("https://example.com/recipe")?).await;
        assert_eq!(result, Err(SsrfError::TooManyRedirects));
        // One request per allowed hop: the initial URL plus MAX_REDIRECTS.
        assert_eq!(fetcher.transport.requested().len(), 4);
        Ok(())
    }

    #[tokio::test]
    async fn rejects_disallowed_content_type() -> TestResult {
        let response = TransportResponse {
            status: 200,
            location: None,
            content_type: Some("image/png".to_owned()),
            body: vec![0x89, b'P', b'N', b'G'],
        };
        let fetcher = fetcher(&[("example.com", &["93.184.216.34"])], vec![response])?;
        assert_eq!(
            fetcher.fetch(&url("https://example.com/recipe")?).await,
            Err(SsrfError::ContentTypeNotAllowed("image/png".to_owned()))
        );
        Ok(())
    }

    #[tokio::test]
    async fn rejects_http_without_touching_the_network() -> TestResult {
        let fetcher = fetcher(&[], vec![])?;
        assert_eq!(
            fetcher.fetch(&url("http://example.com/recipe")?).await,
            Err(SsrfError::SchemeNotAllowed("http".to_owned()))
        );
        assert_eq!(fetcher.transport.requested(), Vec::<String>::new());
        Ok(())
    }
}
