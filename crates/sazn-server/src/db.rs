//! Postgres pool construction, migrations and health ping.

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

/// Builds a pool that connects lazily.
///
/// Used by tests and by handlers that only need the pool type; no connection
/// is opened until a query runs.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when `database_url` cannot be parsed.
pub fn lazy_pool(database_url: &str, acquire_timeout: Duration) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(acquire_timeout)
        .connect_lazy(database_url)
}

/// Connects an eager pool for the running server.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when the URL is invalid or Postgres is unreachable.
pub async fn connect(
    database_url: &str,
    max_connections: u32,
    acquire_timeout: Duration,
) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(acquire_timeout)
        .connect(database_url)
        .await
}

/// Applies the embedded migrations.
///
/// # Errors
///
/// Returns [`sqlx::migrate::MigrateError`] when a migration fails or the
/// migration table cannot be created.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

/// Why the database health check failed.
#[derive(Debug, thiserror::Error)]
pub enum DbUnavailable {
    /// The check exceeded its timeout.
    #[error("database ping timed out")]
    Timeout,
    /// Postgres returned an error.
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
}

/// Runs `SELECT 1` bounded by `timeout`.
///
/// # Errors
///
/// Returns [`DbUnavailable`] when Postgres is unreachable, errors, or the
/// timeout elapses first.
pub async fn ping(pool: &PgPool, timeout: Duration) -> Result<(), DbUnavailable> {
    match tokio::time::timeout(timeout, sqlx::query("SELECT 1").execute(pool)).await {
        Ok(result) => result.map(|_| ()).map_err(DbUnavailable::from),
        Err(_) => Err(DbUnavailable::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::time::Duration;

    use super::{lazy_pool, ping};

    const UNREACHABLE: &str = "postgres://sazn:secret@127.0.0.1:1/sazn";

    #[tokio::test]
    async fn ping_fails_fast_on_an_unreachable_database() -> Result<(), Box<dyn Error>> {
        let pool = lazy_pool(UNREACHABLE, Duration::from_millis(100))?;
        let result = ping(&pool, Duration::from_millis(200)).await;
        assert!(result.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn migrations_are_embedded_at_compile_time() {
        // The macro reads ./migrations during compilation; no database needed.
        let migrator = sqlx::migrate!("./migrations");
        assert!(!migrator.migrations.is_empty());
    }
}
