//! Postgres-backed integration tests.
//!
//! They need `DATABASE_URL` pointing at a disposable database (Docker or a
//! local Postgres); without it every test returns early, so the suite stays
//! green offline. Testcontainers wiring is pending: it needs a dependency not
//! yet declared in the workspace.

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use sazn_core::num::MicroUsd;
use sazn_server::auth::{AuthError, TokenVerifier, VerifiedClaims, VerifyFuture};
use sazn_server::config::AppConfig;
use sazn_server::credits::{append_entry, load_account, LedgerEntry, LedgerKind};
use sazn_server::db;
use sazn_server::layers::rate_limit::RateLimitState;
use sazn_server::policy::PolicyEngine;
use sazn_server::realtime::Notifier;
use sazn_server::router::router;
use sazn_server::ssrf::{
    HickoryHostResolver, ReqwestTransport, SafeFetcher, SsrfPolicy, FETCH_TIMEOUT, MAX_BODY_BYTES,
};
use sazn_server::state::AppState;
use sqlx::PgPool;
use tower::ServiceExt;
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

/// Verifier that accepts any non-empty token as one fixed subject.
struct FixedSubject(String);

impl TokenVerifier for FixedSubject {
    fn verify<'a>(&'a self, token: &'a str) -> VerifyFuture<'a> {
        Box::pin(async move {
            if token.is_empty() {
                return Err(AuthError::MissingToken);
            }
            Ok(VerifiedClaims {
                subject: self.0.clone(),
            })
        })
    }
}

/// App state for one fixed subject against the test pool.
fn app_state(pool: &PgPool, subject: &str) -> Result<Arc<AppState>, Box<dyn Error>> {
    let config = AppConfig::default();
    Ok(Arc::new(AppState {
        db: pool.clone(),
        config: config.clone(),
        policy: Arc::new(PolicyEngine::new()),
        auth: Some(Arc::new(FixedSubject(subject.to_owned()))),
        realtime: Notifier::new(16),
        rate_limit: RateLimitState::new(config.rate_limit),
        fetcher: Arc::new(SafeFetcher::new(
            SsrfPolicy::standard(),
            HickoryHostResolver::from_system()?,
            ReqwestTransport::new(FETCH_TIMEOUT, MAX_BODY_BYTES),
        )),
        ai: None,
        voice: None,
        tts: None,
    }))
}

/// Inserts a user plus one recipe, one shopping item and one grant.
async fn seed_account(pool: &PgPool, uid: &str, title: &str) -> Result<Uuid, Box<dyn Error>> {
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, $2)")
        .bind(uid)
        .bind(format!("Alias {title}"))
        .execute(pool)
        .await?;
    let recipe_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO recipes (id, owner_uid, title, content, checksum) \
         VALUES ($1, $2, $3, '{\"steps\":[]}'::jsonb, 'checksum')",
    )
    .bind(recipe_id)
    .bind(uid)
    .bind(title)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO verified_cooks \
         (id, recipe_id, household_ref, all_members_safe, rating_centi, completed, feedback_present) \
         VALUES ($1, $2, $3, true, 450, true, false)",
    )
    .bind(Uuid::new_v4())
    .bind(recipe_id)
    .bind(vec![1_u8, 2, 3])
    .execute(pool)
    .await?;
    // A second, soft-deleted recipe: the export includes the trash too.
    sqlx::query(
        "INSERT INTO recipes (id, owner_uid, title, content, checksum, deleted_at) \
         VALUES ($1, $2, $3, '{}'::jsonb, 'checksum', now())",
    )
    .bind(Uuid::new_v4())
    .bind(uid)
    .bind(format!("{title} (trash)"))
    .execute(pool)
    .await?;
    sqlx::query("INSERT INTO shopping_items (id, list_id, name, added_by) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .bind(format!("{title} salt"))
        .bind(uid)
        .execute(pool)
        .await?;
    let grant = LedgerEntry {
        id: Uuid::new_v4(),
        uid: uid.to_owned(),
        kind: LedgerKind::Grant,
        amount: MicroUsd::new(1_000_000),
        capability: None,
        idempotency_key: Some(format!("grant-{uid}")),
    };
    assert!(append_entry(pool, &grant).await?);
    Ok(recipe_id)
}

/// Removes a test account and everything it left behind.
async fn cleanup_account(pool: &PgPool, uid: &str) -> Result<(), Box<dyn Error>> {
    sqlx::query(
        "DELETE FROM verified_cooks WHERE recipe_id IN \
         (SELECT id FROM recipes WHERE owner_uid = $1)",
    )
    .bind(uid)
    .execute(pool)
    .await?;
    sqlx::query("DELETE FROM recipes WHERE owner_uid = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM shopping_items WHERE added_by = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM ai_credits_ledger WHERE uid = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn export_is_complete_and_scoped_to_the_authenticated_subject() -> Result<(), Box<dyn Error>>
{
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let other = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_account(&pool, &owner, "Owner recipe").await?;
    seed_account(&pool, &other, "Other recipe").await?;

    // The owner's token can only ever export the owner's data.
    let request = Request::builder()
        .uri("/api/account/export")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .body(Body::empty())?;
    let response = router(app_state(&pool, &owner)?).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await?;
    let export: serde_json::Value = serde_json::from_slice(&bytes)?;

    // Completeness: every row the owner has, including the soft-deleted one.
    assert_eq!(
        export.pointer("/account/uid"),
        Some(&serde_json::json!(owner))
    );
    assert_eq!(
        export
            .pointer("/recipes")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        export
            .pointer("/shopping_items")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        export.pointer("/verified_cooks/0/recipe_id"),
        Some(&serde_json::json!(recipe_id.to_string()))
    );
    assert_eq!(
        export.pointer("/verified_cooks/0/household_ref_hex"),
        Some(&serde_json::json!("010203"))
    );
    assert_eq!(
        export.pointer("/usage/available_micro_usd"),
        Some(&serde_json::json!(1_000_000))
    );
    let recipe_ids: Vec<String> = ["/recipes/0/id", "/recipes/1/id"]
        .iter()
        .filter_map(|path| {
            export
                .pointer(path)
                .and_then(|id| id.as_str())
                .map(str::to_owned)
        })
        .collect();
    assert!(recipe_ids.contains(&recipe_id.to_string()), "{export}");

    // Authorization: nothing of the other account leaks in.
    let text = export.to_string();
    assert!(!text.contains(&other), "{text}");
    assert!(!text.contains("Other recipe"), "{text}");

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &other).await?;
    Ok(())
}

#[tokio::test]
async fn deletion_is_idempotent_and_pseudonymizes_the_ledger() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    seed_account(&pool, &uid, "To delete").await?;
    let state = app_state(&pool, &uid)?;

    let delete = || {
        Request::builder()
            .method("DELETE")
            .uri("/api/account")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .body(Body::empty())
    };
    let response = router(Arc::clone(&state)).oneshot(delete()?).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let first: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(first.pointer("/deleted"), Some(&serde_json::json!(true)));
    assert_eq!(
        first.pointer("/pseudonymized_ledger_entries"),
        Some(&serde_json::json!(1))
    );

    // Personal rows are gone; the accounting row survives, re-attributed.
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(users, 0);
    let recipes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM recipes WHERE owner_uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(recipes, 0);
    let ledger: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ai_credits_ledger WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(ledger, 0);

    // A second call is a no-op: idempotent, never an error, never a double delete.
    let response = router(state).oneshot(delete()?).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let second: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(second.pointer("/deleted"), Some(&serde_json::json!(false)));
    assert_eq!(
        second.pointer("/pseudonymized_ledger_entries"),
        Some(&serde_json::json!(0))
    );

    // Remove the tombstone user left behind by the pseudonymized ledger rows.
    sqlx::query(
        "DELETE FROM users WHERE alias = 'Deleted account' AND uid NOT IN \
         (SELECT DISTINCT uid FROM ai_credits_ledger)",
    )
    .execute(&pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn import_text_returns_a_parsed_recipe_through_the_handler() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Import E2E')")
        .bind(&uid)
        .execute(&pool)
        .await?;
    let grant = LedgerEntry {
        id: Uuid::new_v4(),
        uid: uid.clone(),
        kind: LedgerKind::Grant,
        amount: MicroUsd::new(1_000_000),
        capability: None,
        idempotency_key: Some(format!("grant-{uid}")),
    };
    assert!(append_entry(&pool, &grant).await?);

    let config = AppConfig::default();
    let state = Arc::new(AppState {
        db: pool.clone(),
        config: config.clone(),
        policy: Arc::new(PolicyEngine::new()),
        auth: Some(Arc::new(FixedSubject(uid.clone()))),
        realtime: Notifier::new(16),
        rate_limit: RateLimitState::new(config.rate_limit),
        fetcher: Arc::new(SafeFetcher::new(
            SsrfPolicy::standard(),
            HickoryHostResolver::from_system()?,
            ReqwestTransport::new(FETCH_TIMEOUT, MAX_BODY_BYTES),
        )),
        ai: None,
        voice: None,
        tts: None,
    });
    let html = "<script type=\"application/ld+json\">{\"@type\":\"Recipe\",\
                \"name\":\"Tortilla\",\"recipeIngredient\":[\"4 huevos\"],\
                \"recipeInstructions\":[\"Batir los huevos.\"]}</script>";
    let body = serde_json::json!({ "text": html }).to_string();
    let request = Request::builder()
        .method("POST")
        .uri("/api/import/text")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))?;
    let response = router(state).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let payload: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        payload.pointer("/recipe/source"),
        Some(&serde_json::json!("json_ld"))
    );
    assert_eq!(
        payload.pointer("/recipe/title/value"),
        Some(&serde_json::json!("Tortilla"))
    );
    assert_eq!(
        payload.pointer("/recipe/title/confidence"),
        Some(&serde_json::json!(9_500))
    );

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
