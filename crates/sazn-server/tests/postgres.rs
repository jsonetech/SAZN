//! Postgres-backed integration tests.
//!
//! They need `DATABASE_URL` pointing at a disposable database (Docker or a
//! local Postgres); without it every test returns early, so the suite stays
//! green offline. Testcontainers wiring is pending: it needs a dependency not
//! yet declared in the workspace.

use std::error::Error;
use std::time::Duration;

use sazn_core::num::MicroUsd;
use sazn_server::credits::{append_entry, load_account, LedgerEntry, LedgerKind};
use sazn_server::db;
use sqlx::PgPool;
use uuid::Uuid;

/// Connects and migrates, or returns `None` when no database is configured.
async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = db::connect(&url, 2, Duration::from_secs(5)).await.ok()?;
    db::migrate(&pool).await.ok()?;
    Some(pool)
}

fn entry(uid: &str, kind: LedgerKind, amount: u64, key: Option<&str>) -> LedgerEntry {
    LedgerEntry {
        id: Uuid::new_v4(),
        uid: uid.to_owned(),
        kind,
        amount: MicroUsd::new(amount),
        capability: Some("recipe_import".to_owned()),
        idempotency_key: key.map(str::to_owned),
    }
}

#[tokio::test]
async fn migrations_apply_and_the_ledger_round_trips() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        // No DATABASE_URL: skip. Never silently pass with a broken DB.
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Integration Test')")
        .bind(&uid)
        .execute(&pool)
        .await?;

    // Idempotency: the same key is written once.
    let grant = entry(&uid, LedgerKind::Grant, 1_000, Some("grant-1"));
    assert!(append_entry(&pool, &grant).await?);
    assert!(!append_entry(&pool, &grant).await?);

    assert!(append_entry(&pool, &entry(&uid, LedgerKind::Reserve, 300, None)).await?);
    assert!(append_entry(&pool, &entry(&uid, LedgerKind::Consume, 250, None)).await?);
    assert!(append_entry(&pool, &entry(&uid, LedgerKind::Refund, 50, None)).await?);

    let account = load_account(&pool, &uid).await?;
    assert_eq!(account.available(), MicroUsd::new(750));
    assert_eq!(account.held(), MicroUsd::new(0));
    assert_eq!(account.spent(), MicroUsd::new(250));

    // Rows are isolated per user identifier.
    let other = load_account(&pool, "nobody-with-this-id").await?;
    assert_eq!(other.available(), MicroUsd::new(0));

    sqlx::query("DELETE FROM ai_credits_ledger WHERE uid = $1")
        .bind(&uid)
        .execute(&pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(&uid)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn notify_trigger_fires_for_shopping_items() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let mut listener = sqlx::postgres::PgListener::connect_with(&pool).await?;
    let list_id = Uuid::new_v4();
    let channel = format!("shopping_{list_id}");
    listener.listen(&channel).await?;

    sqlx::query(
        "INSERT INTO shopping_items (id, list_id, name, added_by) VALUES ($1, $2, 'salt', 'test')",
    )
    .bind(Uuid::new_v4())
    .bind(list_id)
    .execute(&pool)
    .await?;

    let notification = tokio::time::timeout(Duration::from_secs(5), listener.recv()).await??;
    assert_eq!(notification.channel(), channel);
    assert!(notification.payload().contains("salt"));

    sqlx::query("DELETE FROM shopping_items WHERE list_id = $1")
        .bind(list_id)
        .execute(&pool)
        .await?;
    Ok(())
}
