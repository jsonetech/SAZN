//! Server configuration loaded from the environment.
//!
//! Every variable has a documented default except `DATABASE_URL`, which the
//! server needs to boot but pure unit tests do not. No value here is ever
//! logged: [`Redacted`] hides connection strings in `Debug` output.

use std::fmt;
use std::net::SocketAddr;
use std::str::FromStr;

use crate::layers::rate_limit::RateLimitConfig;

/// Source of environment variables, injectable for tests.
pub trait Env {
    /// Returns the raw value of `key`, or `None` when it is not set.
    fn var(&self, key: &str) -> Option<String>;
}

/// Reads variables from the process environment.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessEnv;

impl Env for ProcessEnv {
    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }
}

/// A string that must never appear in `Debug` output or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted(String);

impl Redacted {
    /// Wraps a secret value.
    #[must_use]
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// Returns the secret. Callers must not log the result.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Redacted(<set>)")
    }
}

impl fmt::Display for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Redacted(<set>)")
    }
}

/// Why the configuration could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// A variable required by another variable's presence is absent.
    #[error("environment variable `{key}` is required")]
    MissingVariable {
        /// Variable name.
        key: String,
    },
    /// A variable is present but cannot be parsed.
    #[error("environment variable `{key}` is invalid: {reason}")]
    InvalidVariable {
        /// Variable name.
        key: String,
        /// Parser message. Never contains the raw value.
        reason: String,
    },
}

/// Timeouts for the two AI capability classes (DESIGN A.1.5: 20 s / 60 s).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiTimeouts {
    /// Timeout for fast capabilities.
    pub fast_ms: u64,
    /// Timeout for reasoning capabilities.
    pub reasoning_ms: u64,
}

impl Default for AiTimeouts {
    fn default() -> Self {
        Self {
            fast_ms: 20_000,
            reasoning_ms: 60_000,
        }
    }
}

/// AI provider settings. Present only when both the base URL and the API key
/// are configured; the key is redacted in `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct AiProviderSettings {
    /// Base URL of the AI gateway (`SAZN_AI_BASE_URL`).
    pub base_url: String,
    /// API key (`SAZN_AI_API_KEY`). Never logged.
    pub api_key: Redacted,
}

impl fmt::Debug for AiProviderSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiProviderSettings")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

/// Voice provider settings. Present only when both the base URL and the API
/// key are configured; the key is redacted in `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct VoiceProviderSettings {
    /// Base URL of the voice gateway (`SAZN_VOICE_BASE_URL`).
    pub base_url: String,
    /// API key (`SAZN_VOICE_API_KEY`). Never logged.
    pub api_key: Redacted,
}

impl fmt::Debug for VoiceProviderSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceProviderSettings")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

/// Text-to-speech provider settings. Present only when both the base URL and
/// the API key are configured; the key is redacted in `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct TtsProviderSettings {
    /// Base URL of the speech gateway (`SAZN_TTS_BASE_URL`).
    pub base_url: String,
    /// API key (`SAZN_TTS_API_KEY`). Never logged.
    pub api_key: Redacted,
}

impl fmt::Debug for TtsProviderSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TtsProviderSettings")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

/// OIDC settings. Present only when both issuer and audience are configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcSettings {
    /// Token issuer (`iss` claim).
    pub issuer: String,
    /// Expected audience (`aud` claim), i.e. this API's client id.
    pub audience: String,
    /// Provider JWKS endpoint for offline signature checks.
    pub jwks_uri: Option<String>,
}

/// Full server configuration. The documented fields mirror BLUEPRINT §0.2.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Address the HTTP listener binds to (`SAZN_BIND_ADDR`, `127.0.0.1:3000`).
    pub bind_addr: SocketAddr,
    /// Postgres connection string (`DATABASE_URL`). Redacted in `Debug`.
    pub database_url: Option<Redacted>,
    /// Version string of the shared core.
    pub core_version: &'static str,
    /// Version string of the safety engine.
    pub safety_version: &'static str,
    /// Version string of the knowledge graph.
    pub knowledge_version: &'static str,
    /// Version string of the prompt registry.
    pub prompt_registry_version: &'static str,
    /// AI call timeouts.
    pub ai_timeout_ms: AiTimeouts,
    /// Retries per AI call (1 retry per SECURITY.md).
    pub ai_retries: u8,
    /// AI provider settings. `None` disables every AI capability.
    pub ai_provider: Option<AiProviderSettings>,
    /// Voice provider settings. `None` disables the Live API token endpoint
    /// (local Cook Mode commands keep working).
    pub voice_provider: Option<VoiceProviderSettings>,
    /// Voice provider call timeout (`SAZN_VOICE_TIMEOUT_MS`, 10000).
    pub voice_timeout_ms: u64,
    /// TTS provider settings. `None` disables server speech synthesis
    /// (browser synthesis in Cook Mode keeps working).
    pub tts_provider: Option<TtsProviderSettings>,
    /// TTS provider call timeout (`SAZN_TTS_TIMEOUT_MS`, 10000).
    pub tts_timeout_ms: u64,
    /// The `NexusZT` sidecar base URL.
    pub nexus_base_url: String,
    /// The `NexusZT` sidecar timeout.
    pub nexus_timeout_ms: u64,
    /// Maximum request body (`SAZN_REQUEST_BODY_LIMIT_BYTES`, 10 MiB).
    pub request_body_limit_bytes: usize,
    /// Request timeout (`SAZN_REQUEST_TIMEOUT_SECS`, 60).
    pub request_timeout_secs: u64,
    /// Token-bucket rate limit.
    pub rate_limit: RateLimitConfig,
    /// OIDC verification settings.
    pub oidc: Option<OidcSettings>,
    /// Window an SSE request stays open per batch (`SAZN_SSE_BATCH_WINDOW_MS`, 1000).
    pub sse_batch_window_ms: u64,
    /// Postgres pool size (`SAZN_DB_MAX_CONNECTIONS`, 10).
    pub db_max_connections: u32,
    /// Postgres acquire timeout (`SAZN_DB_ACQUIRE_TIMEOUT_MS`, 5000).
    pub db_acquire_timeout_ms: u64,
    /// JWKS cache TTL (`SAZN_JWKS_CACHE_TTL_SECS`, 300).
    pub jwks_cache_ttl_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 3000)),
            database_url: None,
            core_version: "sazn-core-0.1.0",
            safety_version: "safety-1.0.0",
            knowledge_version: "kkg-1.0.0",
            prompt_registry_version: "registry-1.0.0",
            ai_timeout_ms: AiTimeouts {
                fast_ms: 20_000,
                reasoning_ms: 60_000,
            },
            ai_retries: 1,
            ai_provider: None,
            voice_provider: None,
            voice_timeout_ms: 10_000,
            tts_provider: None,
            tts_timeout_ms: 10_000,
            nexus_base_url: "http://127.0.0.1:3002".to_owned(),
            nexus_timeout_ms: 5_000,
            request_body_limit_bytes: 10 * 1024 * 1024,
            request_timeout_secs: 60,
            rate_limit: RateLimitConfig::default(),
            oidc: None,
            sse_batch_window_ms: 1_000,
            db_max_connections: 10,
            db_acquire_timeout_ms: 5_000,
            jwks_cache_ttl_secs: 300,
        }
    }
}

impl AppConfig {
    /// Loads the configuration from `env`, applying documented defaults.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a variable is malformed or when only part
    /// of the OIDC triple is set.
    pub fn from_env(env: &dyn Env) -> Result<Self, ConfigError> {
        let defaults = Self::default();
        let bind_addr = parse_var(env, "SAZN_BIND_ADDR", defaults.bind_addr)?;
        let database_url = env.var("DATABASE_URL").map(Redacted::new);
        let nexus_base_url = env
            .var("SAZN_NEXUS_BASE_URL")
            .unwrap_or(defaults.nexus_base_url);
        let oidc = match (env.var("SAZN_OIDC_ISSUER"), env.var("SAZN_OIDC_AUDIENCE")) {
            (Some(issuer), Some(audience)) => Some(OidcSettings {
                issuer,
                audience,
                jwks_uri: env.var("SAZN_OIDC_JWKS_URI"),
            }),
            (None, None) => None,
            (issuer, _) => {
                return Err(ConfigError::MissingVariable {
                    key: if issuer.is_none() {
                        "SAZN_OIDC_ISSUER"
                    } else {
                        "SAZN_OIDC_AUDIENCE"
                    }
                    .to_owned(),
                })
            }
        };
        let ai_provider = optional_credential(env, "SAZN_AI_BASE_URL", "SAZN_AI_API_KEY")?
            .map(|(base_url, api_key)| AiProviderSettings { base_url, api_key });
        let voice_provider = optional_credential(env, "SAZN_VOICE_BASE_URL", "SAZN_VOICE_API_KEY")?
            .map(|(base_url, api_key)| VoiceProviderSettings { base_url, api_key });
        let tts_provider = optional_credential(env, "SAZN_TTS_BASE_URL", "SAZN_TTS_API_KEY")?
            .map(|(base_url, api_key)| TtsProviderSettings { base_url, api_key });
        Ok(Self {
            bind_addr,
            database_url,
            nexus_base_url,
            oidc,
            ai_provider,
            voice_provider,
            voice_timeout_ms: parse_var(env, "SAZN_VOICE_TIMEOUT_MS", defaults.voice_timeout_ms)?,
            tts_provider,
            tts_timeout_ms: parse_var(env, "SAZN_TTS_TIMEOUT_MS", defaults.tts_timeout_ms)?,
            ai_timeout_ms: AiTimeouts {
                fast_ms: parse_var(
                    env,
                    "SAZN_AI_TIMEOUT_FAST_MS",
                    defaults.ai_timeout_ms.fast_ms,
                )?,
                reasoning_ms: parse_var(
                    env,
                    "SAZN_AI_TIMEOUT_REASONING_MS",
                    defaults.ai_timeout_ms.reasoning_ms,
                )?,
            },
            ai_retries: parse_var(env, "SAZN_AI_RETRIES", defaults.ai_retries)?,
            nexus_timeout_ms: parse_var(env, "SAZN_NEXUS_TIMEOUT_MS", defaults.nexus_timeout_ms)?,
            request_body_limit_bytes: parse_var(
                env,
                "SAZN_REQUEST_BODY_LIMIT_BYTES",
                defaults.request_body_limit_bytes,
            )?,
            request_timeout_secs: parse_var(
                env,
                "SAZN_REQUEST_TIMEOUT_SECS",
                defaults.request_timeout_secs,
            )?,
            rate_limit: RateLimitConfig::from_env(env)?,
            sse_batch_window_ms: parse_var(
                env,
                "SAZN_SSE_BATCH_WINDOW_MS",
                defaults.sse_batch_window_ms,
            )?,
            db_max_connections: parse_var(
                env,
                "SAZN_DB_MAX_CONNECTIONS",
                defaults.db_max_connections,
            )?,
            db_acquire_timeout_ms: parse_var(
                env,
                "SAZN_DB_ACQUIRE_TIMEOUT_MS",
                defaults.db_acquire_timeout_ms,
            )?,
            jwks_cache_ttl_secs: parse_var(
                env,
                "SAZN_JWKS_CACHE_TTL_SECS",
                defaults.jwks_cache_ttl_secs,
            )?,
            // Static version identifiers are not configurable at runtime.
            core_version: defaults.core_version,
            safety_version: defaults.safety_version,
            knowledge_version: defaults.knowledge_version,
            prompt_registry_version: defaults.prompt_registry_version,
        })
    }
}

/// Reads a base URL plus an API key from `env`: both set is a provider, both
/// absent disables it, and half of one is a configuration error naming the
/// missing variable.
fn optional_credential(
    env: &dyn Env,
    base_key: &str,
    api_key: &str,
) -> Result<Option<(String, Redacted)>, ConfigError> {
    match (env.var(base_key), env.var(api_key)) {
        (Some(base_url), Some(key)) => Ok(Some((base_url, Redacted::new(key)))),
        (None, None) => Ok(None),
        (base_url, _) => Err(ConfigError::MissingVariable {
            key: if base_url.is_none() {
                base_key
            } else {
                api_key
            }
            .to_owned(),
        }),
    }
}

/// Parses `key` when present, falling back to `default`.
fn parse_var<T>(env: &dyn Env, key: &str, default: T) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    match env.var(key) {
        None => Ok(default),
        Some(raw) => raw
            .parse()
            .map_err(|error: T::Err| ConfigError::InvalidVariable {
                key: key.to_owned(),
                reason: error.to_string(),
            }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::SocketAddr;

    use super::{AppConfig, ConfigError, Env, Redacted};

    #[derive(Default)]
    struct FakeEnv(HashMap<String, String>);

    impl FakeEnv {
        fn new(pairs: &[(&str, &str)]) -> Self {
            Self(
                pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect(),
            )
        }
    }

    impl Env for FakeEnv {
        fn var(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
    }

    #[test]
    fn defaults_match_the_documented_contract() -> Result<(), ConfigError> {
        let config = AppConfig::from_env(&FakeEnv::default())?;
        assert_eq!(config.nexus_base_url, "http://127.0.0.1:3002");
        assert_eq!(config.nexus_timeout_ms, 5_000);
        assert_eq!(config.ai_timeout_ms.fast_ms, 20_000);
        assert_eq!(config.ai_timeout_ms.reasoning_ms, 60_000);
        assert_eq!(config.ai_retries, 1);
        assert!(config.ai_provider.is_none());
        assert_eq!(config.ai_timeout_ms, super::AiTimeouts::default());
        assert_eq!(config.core_version, "sazn-core-0.1.0");
        assert_eq!(config.safety_version, "safety-1.0.0");
        assert_eq!(config.knowledge_version, "kkg-1.0.0");
        assert_eq!(config.prompt_registry_version, "registry-1.0.0");
        assert!(config.database_url.is_none());
        assert!(config.oidc.is_none());
        Ok(())
    }

    #[test]
    fn environment_overrides_are_parsed() -> Result<(), ConfigError> {
        let env = FakeEnv::new(&[
            ("SAZN_BIND_ADDR", "0.0.0.0:8080"),
            ("SAZN_NEXUS_BASE_URL", "http://nexus:9000"),
            ("SAZN_NEXUS_TIMEOUT_MS", "900"),
            ("SAZN_AI_TIMEOUT_FAST_MS", "1500"),
            ("SAZN_AI_TIMEOUT_REASONING_MS", "4500"),
            ("SAZN_AI_RETRIES", "0"),
            ("SAZN_RATE_LIMIT_RPS", "5"),
            ("SAZN_RATE_LIMIT_BURST", "7"),
            ("SAZN_OIDC_ISSUER", "https://issuer.example"),
            ("SAZN_OIDC_AUDIENCE", "sazn-api"),
        ]);
        let config = AppConfig::from_env(&env)?;
        assert_eq!(
            config.bind_addr,
            "0.0.0.0:8080"
                .parse::<SocketAddr>()
                .unwrap_or(config.bind_addr)
        );
        assert_eq!(config.nexus_base_url, "http://nexus:9000");
        assert_eq!(config.nexus_timeout_ms, 900);
        assert_eq!(config.ai_timeout_ms.fast_ms, 1500);
        assert_eq!(config.ai_timeout_ms.reasoning_ms, 4500);
        assert_eq!(config.ai_retries, 0);
        assert_eq!(config.rate_limit.requests_per_second.get(), 5);
        assert_eq!(config.rate_limit.burst.get(), 7);
        let oidc = config.oidc;
        assert!(matches!(oidc, Some(settings) if settings.issuer == "https://issuer.example"));
        Ok(())
    }

    #[test]
    fn invalid_numbers_name_the_variable() {
        let env = FakeEnv::new(&[("SAZN_NEXUS_TIMEOUT_MS", "soon")]);
        let result = AppConfig::from_env(&env);
        assert!(
            matches!(result, Err(ConfigError::InvalidVariable { key, .. }) if key == "SAZN_NEXUS_TIMEOUT_MS")
        );
    }

    #[test]
    fn zero_rate_limit_is_rejected() {
        let env = FakeEnv::new(&[("SAZN_RATE_LIMIT_RPS", "0")]);
        let result = AppConfig::from_env(&env);
        assert!(
            matches!(result, Err(ConfigError::InvalidVariable { key, .. }) if key == "SAZN_RATE_LIMIT_RPS")
        );
    }

    #[test]
    fn partial_oidc_configuration_is_rejected() {
        let env = FakeEnv::new(&[("SAZN_OIDC_ISSUER", "https://issuer.example")]);
        let result = AppConfig::from_env(&env);
        assert!(
            matches!(result, Err(ConfigError::MissingVariable { key }) if key == "SAZN_OIDC_AUDIENCE")
        );
    }

    #[test]
    fn ai_provider_is_optional_and_redacted() -> Result<(), ConfigError> {
        let config = AppConfig::from_env(&FakeEnv::default())?;
        assert!(config.ai_provider.is_none());
        let env = FakeEnv::new(&[
            ("SAZN_AI_BASE_URL", "https://ai.example.com"),
            ("SAZN_AI_API_KEY", "sk-super-secret"),
        ]);
        let config = AppConfig::from_env(&env)?;
        assert!(
            matches!(&config.ai_provider, Some(settings) if settings.base_url == "https://ai.example.com")
        );
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("sk-super-secret"));
        assert!(rendered.contains("Redacted"));
        Ok(())
    }

    #[test]
    fn partial_ai_provider_configuration_is_rejected() {
        for (key, expected) in [
            ("SAZN_AI_API_KEY", "SAZN_AI_BASE_URL"),
            ("SAZN_AI_BASE_URL", "SAZN_AI_API_KEY"),
        ] {
            let env = FakeEnv::new(&[(key, "value")]);
            assert!(
                matches!(AppConfig::from_env(&env), Err(ConfigError::MissingVariable { key }) if key == expected),
                "{key}"
            );
        }
    }

    #[test]
    fn voice_provider_is_optional_redacted_and_all_or_nothing() -> Result<(), ConfigError> {
        let config = AppConfig::from_env(&FakeEnv::default())?;
        assert!(config.voice_provider.is_none());
        assert_eq!(config.voice_timeout_ms, 10_000);
        let env = FakeEnv::new(&[
            ("SAZN_VOICE_BASE_URL", "https://voice.example.com"),
            ("SAZN_VOICE_API_KEY", "vk-super-secret"),
            ("SAZN_VOICE_TIMEOUT_MS", "1500"),
        ]);
        let config = AppConfig::from_env(&env)?;
        assert!(
            matches!(&config.voice_provider, Some(settings) if settings.base_url == "https://voice.example.com")
        );
        assert_eq!(config.voice_timeout_ms, 1_500);
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("vk-super-secret"));
        assert!(rendered.contains("Redacted"));
        // Half a provider is a configuration error that names the missing key.
        for (key, expected) in [
            ("SAZN_VOICE_API_KEY", "SAZN_VOICE_BASE_URL"),
            ("SAZN_VOICE_BASE_URL", "SAZN_VOICE_API_KEY"),
        ] {
            let env = FakeEnv::new(&[(key, "value")]);
            assert!(
                matches!(AppConfig::from_env(&env), Err(ConfigError::MissingVariable { key }) if key == expected),
                "{key}"
            );
        }
        Ok(())
    }

    #[test]
    fn tts_provider_is_optional_redacted_and_all_or_nothing() -> Result<(), ConfigError> {
        let config = AppConfig::from_env(&FakeEnv::default())?;
        assert!(config.tts_provider.is_none());
        assert_eq!(config.tts_timeout_ms, 10_000);
        let env = FakeEnv::new(&[
            ("SAZN_TTS_BASE_URL", "https://speech.example.com"),
            ("SAZN_TTS_API_KEY", "tk-super-secret"),
            ("SAZN_TTS_TIMEOUT_MS", "2500"),
        ]);
        let config = AppConfig::from_env(&env)?;
        assert!(
            matches!(&config.tts_provider, Some(settings) if settings.base_url == "https://speech.example.com")
        );
        assert_eq!(config.tts_timeout_ms, 2_500);
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("tk-super-secret"));
        assert!(rendered.contains("Redacted"));
        // Half a provider is a configuration error that names the missing key.
        for (key, expected) in [
            ("SAZN_TTS_API_KEY", "SAZN_TTS_BASE_URL"),
            ("SAZN_TTS_BASE_URL", "SAZN_TTS_API_KEY"),
        ] {
            let env = FakeEnv::new(&[(key, "value")]);
            assert!(
                matches!(AppConfig::from_env(&env), Err(ConfigError::MissingVariable { key }) if key == expected),
                "{key}"
            );
        }
        Ok(())
    }

    #[test]
    fn debug_never_prints_the_database_url() {
        let config = AppConfig {
            database_url: Some(Redacted::new(
                "postgres://sazn:hunter2@db.internal/sazn".to_owned(),
            )),
            ..AppConfig::default()
        };
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("hunter2"));
        assert!(!rendered.contains("db.internal"));
        assert!(rendered.contains("Redacted"));
    }
}
