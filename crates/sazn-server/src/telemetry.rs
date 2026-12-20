//! Tracing subscriber setup.
//!
//! `RUST_LOG` selects the filter (default `info`); `SAZN_LOG_FORMAT=json`
//! is handled by the caller passing `json = true`.

use tracing_subscriber::EnvFilter;

/// Error returned when the subscriber cannot be installed.
pub type TelemetryError = Box<dyn std::error::Error + Send + Sync>;

/// Installs the global tracing subscriber.
///
/// # Errors
///
/// Returns an error when `RUST_LOG` is an invalid filter or a subscriber is
/// already installed for this process.
pub fn init(json: bool) -> Result<(), TelemetryError> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    let result = if json {
        builder.json().try_init()
    } else {
        builder.try_init()
    };
    result?;
    Ok(())
}
