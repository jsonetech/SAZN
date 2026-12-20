//! `robots.txt` honoring for outbound recipe fetches (RFC 9309, simplified).
//!
//! The robots fetch goes through the same SSRF guard as any other outbound
//! request: same scheme/host/port policy, same redirect re-validation, same
//! body bound. A missing `robots.txt` (4xx) allows everything; an unavailable
//! one (5xx, 429, timeout, blocked redirect) denies, matching RFC 9309's
//! fail-closed rule for server errors.
//!
//! # Known limit
//!
//! The guarded fetcher follows redirects internally, so robots rules are
//! checked for the requested URL and, after the fetch, for the final URL when
//! it differs. Content from a disallowed final URL is never parsed or
//! returned, but the redirect chain itself is only bounded by the SSRF guard.

use url::Url;

use crate::ssrf::{HostResolver, HttpTransport, SafeFetcher, SsrfError};

use super::ImportError;

/// Product token used to match `robots.txt` groups.
pub const SAZN_PRODUCT_TOKEN: &str = "SAZN";

/// Maximum `robots.txt` bytes parsed (RFC 9309 §2.5: at least 500 KiB).
pub const MAX_ROBOTS_BYTES: usize = 500 * 1024;

/// One `Allow` or `Disallow` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    allow: bool,
    pattern: String,
}

/// One user-agent group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Group {
    agents: Vec<String>,
    rules: Vec<Rule>,
}

/// Parsed `robots.txt` rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RobotsRules {
    groups: Vec<Group>,
}

impl RobotsRules {
    /// Parses `robots.txt` text, ignoring lines past [`MAX_ROBOTS_BYTES`].
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut groups: Vec<Group> = Vec::new();
        let mut current: Option<Group> = None;
        let mut consumed = 0usize;
        let mut last_was_agent = false;
        for line in text.lines() {
            consumed = consumed.saturating_add(line.len() + 1);
            if consumed > MAX_ROBOTS_BYTES {
                break;
            }
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            match key.as_str() {
                "user-agent" => {
                    if !last_was_agent {
                        if let Some(group) = current.take() {
                            groups.push(group);
                        }
                        current = Some(Group::default());
                    }
                    if let Some(group) = current.as_mut() {
                        group.agents.push(value.to_ascii_lowercase());
                    }
                    last_was_agent = true;
                }
                "allow" | "disallow" => {
                    last_was_agent = false;
                    if let Some(group) = current.as_mut() {
                        // An empty rule value means "no restriction".
                        if !value.is_empty() {
                            group.rules.push(Rule {
                                allow: key == "allow",
                                pattern: value.to_owned(),
                            });
                        }
                    }
                }
                _ => last_was_agent = false,
            }
        }
        if let Some(group) = current.take() {
            groups.push(group);
        }
        Self { groups }
    }

    /// Whether `path` (path plus query) may be fetched by the SAZN token.
    ///
    /// Uses the RFC 9309 rule: the longest matching pattern wins, and `Allow`
    /// wins ties. With no matching rule the path is allowed.
    #[must_use]
    pub fn is_allowed(&self, path: &str) -> bool {
        let mut best: Option<&Rule> = None;
        for rule in self.matching_rules() {
            if !pattern_matches(&rule.pattern, path) {
                continue;
            }
            match best {
                None => best = Some(rule),
                Some(current) => {
                    let longer = rule.pattern.len() > current.pattern.len();
                    let tie_for_allow =
                        rule.pattern.len() == current.pattern.len() && rule.allow && !current.allow;
                    if longer || tie_for_allow {
                        best = Some(rule);
                    }
                }
            }
        }
        best.is_none_or(|rule| rule.allow)
    }

    /// Rules of the most specific matching group, or of `*` when none matches.
    fn matching_rules(&self) -> Vec<&Rule> {
        let token = SAZN_PRODUCT_TOKEN.to_ascii_lowercase();
        let specific: Vec<&Group> = self
            .groups
            .iter()
            .filter(|group| {
                group
                    .agents
                    .iter()
                    .any(|agent| agent != "*" && token.starts_with(agent.as_str()))
            })
            .collect();
        let chosen: Vec<&Group> = if specific.is_empty() {
            self.groups
                .iter()
                .filter(|group| group.agents.iter().any(|agent| agent == "*"))
                .collect()
        } else {
            specific
        };
        chosen
            .into_iter()
            .flat_map(|group| group.rules.iter())
            .collect()
    }
}

/// Whether a `robots.txt` pattern matches `path`.
///
/// `*` matches any run of characters and a trailing `$` anchors the end;
/// without `$` the pattern matches a prefix, as the spec requires.
fn pattern_matches(pattern: &str, path: &str) -> bool {
    let anchored = pattern.ends_with('$');
    let body = pattern.strip_suffix('$').unwrap_or(pattern);
    if anchored {
        wildcard_match(body.as_bytes(), path.as_bytes())
    } else {
        let mut extended = body.to_owned();
        extended.push('*');
        wildcard_match(extended.as_bytes(), path.as_bytes())
    }
}

/// Byte-wise wildcard match where `*` matches any run of bytes.
fn wildcard_match(pattern: &[u8], text: &[u8]) -> bool {
    let mut p = 0usize;
    let mut t = 0usize;
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while t < text.len() {
        if pattern.get(p) == text.get(t) {
            p += 1;
            t += 1;
        } else if pattern.get(p) == Some(&b'*') {
            star = Some(p);
            p += 1;
            mark = t;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while pattern.get(p) == Some(&b'*') {
        p += 1;
    }
    p == pattern.len()
}

/// Builds the `robots.txt` URL for `target`'s origin.
fn robots_url(target: &Url) -> Url {
    let mut url = target.clone();
    url.set_path("/robots.txt");
    url.set_query(None);
    url.set_fragment(None);
    url
}

/// Path plus query, the string robots patterns are matched against.
fn request_path(target: &Url) -> String {
    let mut path = target.path().to_owned();
    if let Some(query) = target.query() {
        path.push('?');
        path.push_str(query);
    }
    path
}

/// Fetches `target`'s `robots.txt` and verifies `target` is allowed.
///
/// # Errors
///
/// Returns [`ImportError::RobotsDenied`] when `robots.txt` disallows the path
/// or cannot be read (server error, rate limit, timeout, blocked redirect).
/// A 4xx `robots.txt` means "no restrictions", per RFC 9309.
pub async fn ensure_robots_allowed<R: HostResolver, T: HttpTransport>(
    fetcher: &SafeFetcher<R, T>,
    target: &Url,
) -> Result<(), ImportError> {
    let url = robots_url(target);
    let rules = match fetcher.fetch(&url).await {
        Ok(document) => RobotsRules::parse(&String::from_utf8_lossy(&document.body)),
        Err(SsrfError::UpstreamStatus(429)) => {
            return Err(ImportError::RobotsDenied {
                reason: "robots.txt rate limited the request (429)".to_owned(),
            })
        }
        Err(SsrfError::UpstreamStatus(status)) if (400..500).contains(&status) => {
            // Unavailable robots.txt: no restrictions (RFC 9309 §2.3.1).
            RobotsRules::default()
        }
        Err(error) => {
            return Err(ImportError::RobotsDenied {
                reason: format!("robots.txt unavailable: {error}"),
            })
        }
    };
    let path = request_path(target);
    if rules.is_allowed(&path) {
        Ok(())
    } else {
        Err(ImportError::RobotsDenied {
            reason: format!("path `{path}` is disallowed"),
        })
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{ensure_robots_allowed, pattern_matches, RobotsRules};
    use crate::import::test_support::{fetcher, response, url};
    use crate::import::ImportError;
    use crate::ssrf::TransportResponse;

    fn rules(text: &str) -> RobotsRules {
        RobotsRules::parse(text)
    }

    #[test]
    fn disallow_blocks_only_matching_paths() {
        let rules = rules("User-agent: *\nDisallow: /private\n");
        assert!(!rules.is_allowed("/private/recipe"));
        assert!(rules.is_allowed("/public/recipe"));
        assert!(rules.is_allowed("/"));
    }

    #[test]
    fn empty_disallow_allows_everything() {
        let rules = rules("User-agent: *\nDisallow:\n");
        assert!(rules.is_allowed("/anything"));
    }

    #[test]
    fn allow_wins_on_the_longest_match() {
        let rules = rules("User-agent: *\nDisallow: /recipes\nAllow: /recipes/public\n");
        assert!(!rules.is_allowed("/recipes/secret"));
        assert!(rules.is_allowed("/recipes/public/tortilla"));
    }

    #[test]
    fn allow_wins_ties() {
        let rules = rules("User-agent: *\nDisallow: /x\nAllow: /x\n");
        assert!(rules.is_allowed("/x"));
    }

    #[test]
    fn wildcards_and_end_anchor_are_supported() {
        let rules = rules("User-agent: *\nDisallow: /*.pdf$\nDisallow: /*/print$\n");
        assert!(!rules.is_allowed("/docs/recipe.pdf"));
        assert!(rules.is_allowed("/docs/recipe.pdf?download"));
        assert!(!rules.is_allowed("/recipe/print"));
        assert!(rules.is_allowed("/recipe/printable"));
    }

    #[test]
    fn our_group_overrides_the_star_group() {
        let rules = rules("User-agent: *\nDisallow: /\n\nUser-agent: SAZN\nDisallow: /secret\n");
        assert!(rules.is_allowed("/recipe"));
        assert!(!rules.is_allowed("/secret/page"));
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let rules = rules("# comment\n\nUser-agent: * # all\nDisallow: /x # no\n");
        assert!(!rules.is_allowed("/x"));
    }

    #[test]
    fn consecutive_agent_lines_share_one_group() {
        let rules = rules("User-agent: a\nUser-agent: SAZN\nDisallow: /both\n");
        assert!(!rules.is_allowed("/both"));
    }

    #[test]
    fn pattern_matching_is_prefix_based_without_anchor() {
        assert!(pattern_matches("/a", "/abc"));
        assert!(pattern_matches("/a", "/a"));
        assert!(!pattern_matches("/a", "/b"));
        assert!(pattern_matches("/a$", "/a"));
        assert!(!pattern_matches("/a$", "/ab"));
        assert!(pattern_matches("/*/b", "/a/b"));
        assert!(pattern_matches("*", "/anything"));
    }

    fn target() -> Result<Url, url::ParseError> {
        url("https://example.com/recipes/tortilla")
    }

    #[tokio::test]
    async fn allows_when_robots_is_absent() -> Result<(), Box<dyn std::error::Error>> {
        let (fetcher, _) = fetcher(vec![response(404, "text/plain", b"not found")]);
        assert_eq!(ensure_robots_allowed(&fetcher, &target()?).await, Ok(()));
        Ok(())
    }

    #[tokio::test]
    async fn allows_when_path_is_allowed() -> Result<(), Box<dyn std::error::Error>> {
        let (fetcher, transport) = fetcher(vec![response(
            200,
            "text/plain",
            b"User-agent: *\nDisallow: /admin\n",
        )]);
        assert_eq!(ensure_robots_allowed(&fetcher, &target()?).await, Ok(()));
        assert_eq!(
            transport.requested(),
            ["https://example.com/robots.txt".to_owned()]
        );
        Ok(())
    }

    #[tokio::test]
    async fn denies_when_path_is_disallowed() -> Result<(), Box<dyn std::error::Error>> {
        let (fetcher, _) = fetcher(vec![response(
            200,
            "text/plain",
            b"User-agent: *\nDisallow: /recipes\n",
        )]);
        let result = ensure_robots_allowed(&fetcher, &target()?).await;
        assert!(matches!(result, Err(ImportError::RobotsDenied { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn denies_when_robots_is_unavailable() -> Result<(), Box<dyn std::error::Error>> {
        let (fetcher, _) = fetcher(vec![response(503, "text/plain", b"down")]);
        let result = ensure_robots_allowed(&fetcher, &target()?).await;
        assert!(matches!(result, Err(ImportError::RobotsDenied { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn denies_when_robots_is_rate_limited() -> Result<(), Box<dyn std::error::Error>> {
        let (fetcher, _) = fetcher(vec![response(429, "text/plain", b"slow down")]);
        let result = ensure_robots_allowed(&fetcher, &target()?).await;
        assert!(matches!(result, Err(ImportError::RobotsDenied { .. })));
        Ok(())
    }

    #[tokio::test]
    async fn denies_when_robots_redirects_into_a_blocked_range(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let redirect = TransportResponse {
            status: 302,
            location: Some(Url::parse("https://169.254.169.254/robots.txt")?),
            content_type: None,
            body: Vec::new(),
        };
        let (fetcher, _) = fetcher(vec![redirect]);
        let result = ensure_robots_allowed(&fetcher, &target()?).await;
        assert!(matches!(result, Err(ImportError::RobotsDenied { .. })));
        Ok(())
    }
}
