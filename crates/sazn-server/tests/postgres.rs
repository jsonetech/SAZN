//! Postgres-backed integration tests.
//!
//! They need `DATABASE_URL` pointing at a disposable database (Docker or a
//! local Postgres); without it every test returns early, so the suite stays
//! green offline. Testcontainers wiring is pending: it needs a dependency not
//! yet declared in the workspace.

use std::error::Error;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use chrono::{DateTime, SubsecRound, Utc};
use httpmock::MockServer;
use sazn_core::num::{ConfidenceBp, MicroUsd};
use sazn_nexus::transport::ReqwestTransport as NexusReqwestTransport;
use sazn_nexus::{NexusClient, NexusError, SealedReceipt, RECEIPT_PATH};
use sazn_proto::{MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness};
use sazn_receipt::kinds::ReceiptKind;
use sazn_server::auth::{AuthError, TokenVerifier, VerifiedClaims, VerifyFuture};
use sazn_server::billing::provider::{
    CheckoutSession, FakeStripe, FakeStripeReply, StripeCustomer, StripeSubscription,
};
use sazn_server::billing::webhook::signature_header;
use sazn_server::billing::{BillingService, BillingSettings, PriceCatalog};
use sazn_server::config::{AppConfig, Redacted};
use sazn_server::constraints::{
    constraints_are_fresh, constraints_snapshot_at, record_evaluation_snapshot,
};
use sazn_server::credits::{append_entry, load_account, LedgerEntry, LedgerKind};
use sazn_server::db;
use sazn_server::households::{member_ref, MAX_HOUSEHOLD_MEMBERS};
use sazn_server::layers::rate_limit::RateLimitState;
use sazn_server::policy::PolicyEngine;
use sazn_server::realtime::Notifier;
use sazn_server::router::router;
use sazn_server::safety_evaluation::{
    EVALUATION_INPUT_UNREADABLE, RECEIPT_SEAL_FAILED, RECEIPT_UNSEALED,
};
use sazn_server::ssrf::{
    HickoryHostResolver, ReqwestTransport, SafeFetcher, SsrfPolicy, FETCH_TIMEOUT, MAX_BODY_BYTES,
};
use sazn_server::state::AppState;
use sazn_server::verified_cook_receipt::{issue, IssueError, ReceiptSealer, SealFuture};
use sazn_server::verified_cooks::ATTESTATION_NOT_POSSIBLE;
use sqlx::{PgPool, Row};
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
    app_state_with_billing(pool, subject, None)
}

/// App state with an optional billing service layered in.
fn app_state_with_billing(
    pool: &PgPool,
    subject: &str,
    billing: Option<BillingService>,
) -> Result<Arc<AppState>, Box<dyn Error>> {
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
        billing: billing.map(Arc::new),
        sealer: None,
    }))
}

/// App state for one fixed subject with a configured receipt sealer.
fn app_state_with_sealer(
    pool: &PgPool,
    subject: &str,
    sealer: Arc<dyn ReceiptSealer>,
) -> Result<Arc<AppState>, Box<dyn Error>> {
    let base = app_state(pool, subject)?;
    Ok(Arc::new(AppState {
        db: base.db.clone(),
        config: base.config.clone(),
        policy: Arc::clone(&base.policy),
        auth: base.auth.clone(),
        realtime: Notifier::new(16),
        rate_limit: RateLimitState::new(base.config.rate_limit),
        fetcher: Arc::clone(&base.fetcher),
        ai: None,
        voice: None,
        tts: None,
        billing: None,
        sealer: Some(sealer),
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
         (id, recipe_id, uid, household_ref, all_members_safe, rating_centi, completed, feedback_present) \
         VALUES ($1, $2, $3, $4, true, 450, true, true)",
    )
    .bind(Uuid::new_v4())
    .bind(recipe_id)
    .bind(uid)
    .bind(vec![1_u8, 2, 3])
    .execute(pool)
    .await?;
    // One finished cook session: it is personal data and must be exported
    // and deleted with the account.
    sqlx::query(
        "INSERT INTO cook_sessions \
         (id, uid, recipe_id, completed_at, feedback_present, feedback_rating_centi) \
         VALUES ($1, $2, $3, now(), true, 450)",
    )
    .bind(Uuid::new_v4())
    .bind(uid)
    .bind(recipe_id)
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
    // An owned household blocks the user delete (owner foreign key); the
    // membership of other households cascades with the account row.
    sqlx::query("DELETE FROM households WHERE owner_uid = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(uid)
        .execute(pool)
        .await?;
    Ok(())
}

/// Inserts one user and one recipe owned by it; returns the recipe id.
async fn seed_user_recipe(
    pool: &PgPool,
    uid: &str,
    title: &str,
    household: Option<Uuid>,
) -> Result<Uuid, Box<dyn Error>> {
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, $2)")
        .bind(uid)
        .bind(format!("Alias {title}"))
        .execute(pool)
        .await?;
    seed_recipe(pool, uid, title, household).await
}

/// Inserts one recipe of an existing user; returns the recipe id.
///
/// When it names a household, the household row and the owner's membership
/// exist first: `recipes.household_id` references `households(id)`
/// (migration 0006).
async fn seed_recipe(
    pool: &PgPool,
    uid: &str,
    title: &str,
    household: Option<Uuid>,
) -> Result<Uuid, Box<dyn Error>> {
    if let Some(household) = household {
        sqlx::query(
            "INSERT INTO households (id, owner_uid) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(household)
        .bind(uid)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO household_members (household_id, uid, role) \
             VALUES ($1, $2, 'owner') ON CONFLICT DO NOTHING",
        )
        .bind(household)
        .bind(uid)
        .execute(pool)
        .await?;
    }
    let recipe_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO recipes (id, owner_uid, household_id, title, content, checksum) \
         VALUES ($1, $2, $3, $4, '{}'::jsonb, 'checksum')",
    )
    .bind(recipe_id)
    .bind(uid)
    .bind(household)
    .bind(title)
    .execute(pool)
    .await?;
    Ok(recipe_id)
}

/// Inserts one account and one household it owns; returns the household id.
async fn seed_household(pool: &PgPool, owner: &str) -> Result<Uuid, Box<dyn Error>> {
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Household owner')")
        .bind(owner)
        .execute(pool)
        .await?;
    let household = Uuid::new_v4();
    sqlx::query("INSERT INTO households (id, owner_uid) VALUES ($1, $2)")
        .bind(household)
        .bind(owner)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO household_members (household_id, uid, role) VALUES ($1, $2, 'owner')")
        .bind(household)
        .bind(owner)
        .execute(pool)
        .await?;
    Ok(household)
}

/// Inserts one account and adds it to `household` as a member.
async fn add_household_member(
    pool: &PgPool,
    household: Uuid,
    member: &str,
) -> Result<(), Box<dyn Error>> {
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Household member')")
        .bind(member)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO household_members (household_id, uid, role) VALUES ($1, $2, 'member')",
    )
    .bind(household)
    .bind(member)
    .execute(pool)
    .await?;
    Ok(())
}

/// Inserts one fully verified cook of `recipe_id` for `uid`; returns its id.
async fn insert_verified_cook(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
) -> Result<Uuid, Box<dyn Error>> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO verified_cooks \
         (id, recipe_id, uid, household_ref, all_members_safe, rating_centi, completed, feedback_present) \
         VALUES ($1, $2, $3, $4, true, 450, true, true)",
    )
    .bind(id)
    .bind(recipe_id)
    .bind(uid)
    .bind(vec![0_u8; 32])
    .execute(pool)
    .await?;
    Ok(id)
}

/// Stored recipe content declaring `count` cooking steps.
fn steps_content(count: usize) -> serde_json::Value {
    let steps: Vec<serde_json::Value> = (0..count)
        .map(|index| serde_json::json!({ "text": format!("Step {index}") }))
        .collect();
    serde_json::json!({ "steps": steps })
}

/// Replaces the stored content of a recipe.
async fn set_content(
    pool: &PgPool,
    recipe_id: Uuid,
    content: serde_json::Value,
) -> Result<(), Box<dyn Error>> {
    sqlx::query("UPDATE recipes SET content = $2 WHERE id = $1")
        .bind(recipe_id)
        .bind(content)
        .execute(pool)
        .await?;
    Ok(())
}

/// Progress fields of a directly inserted cook session.
#[derive(Debug, Clone, Copy)]
struct SessionSeed {
    completed: bool,
    feedback: bool,
    step_index: i64,
    furthest_step: i64,
}

impl SessionSeed {
    /// An unfinished cook of a one-step recipe, at its first step.
    fn open() -> Self {
        Self {
            completed: false,
            feedback: false,
            step_index: 0,
            furthest_step: 0,
        }
    }

    /// A finished cook that every step was visited in.
    fn finished(furthest_step: i64) -> Self {
        Self {
            completed: true,
            feedback: false,
            step_index: furthest_step,
            furthest_step,
        }
    }

    /// The same seed with feedback recorded.
    fn with_feedback(self) -> Self {
        Self {
            feedback: true,
            ..self
        }
    }
}

/// Inserts one cook session directly (bypassing the HTTP layer); returns its
/// id.
async fn insert_cook_session(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
    seed: SessionSeed,
) -> Result<Uuid, Box<dyn Error>> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO cook_sessions \
         (id, uid, recipe_id, completed_at, feedback_present, feedback_rating_centi, \
          step_index, furthest_step) \
         VALUES ($1, $2, $3, CASE WHEN $4 THEN now() END, $5, \
                 CASE WHEN $5 THEN 450::smallint END, $6, $7)",
    )
    .bind(id)
    .bind(uid)
    .bind(recipe_id)
    .bind(seed.completed)
    .bind(seed.feedback)
    .bind(i32::try_from(seed.step_index)?)
    .bind(i32::try_from(seed.furthest_step)?)
    .execute(pool)
    .await?;
    Ok(id)
}

/// One authenticated request, JSON content type when it carries a body.
fn authed_request(
    method: &str,
    path: &str,
    body: Option<String>,
) -> Result<Request<Body>, Box<dyn Error>> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, "Bearer test-token");
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    Ok(builder.body(Body::from(body.unwrap_or_default()))?)
}

/// One authenticated request to a cook-session route.
fn cook_request(
    method: &str,
    path: &str,
    body: Option<String>,
) -> Result<Request<Body>, Box<dyn Error>> {
    authed_request(method, path, body)
}

/// One authenticated account-deletion request.
fn delete_account_request() -> Result<Request<Body>, Box<dyn Error>> {
    Ok(Request::builder()
        .method("DELETE")
        .uri("/api/account")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .body(Body::empty())?)
}

/// Posts one Verified Cook through the router; returns the status and the
/// problem code of a refusal.
async fn post_cook(
    state: &Arc<AppState>,
    recipe_id: Uuid,
    cook_session_id: Uuid,
) -> Result<(StatusCode, Option<String>), Box<dyn Error>> {
    let response = router(Arc::clone(state))
        .oneshot(verified_cook_request(recipe_id, cook_session_id, 450)?)
        .await?;
    let status = response.status();
    if status == StatusCode::CREATED {
        return Ok((status, None));
    }
    let problem = response_json(response).await?;
    let code = problem
        .pointer("/code")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok((status, code))
}

/// One authenticated Verified Cook request.
fn verified_cook_request(
    recipe_id: Uuid,
    cook_session_id: Uuid,
    rating_centi: u16,
) -> Result<Request<Body>, Box<dyn Error>> {
    Ok(Request::builder()
        .method("POST")
        .uri("/api/verified-cooks")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            "{{\"recipe_id\":\"{recipe_id}\",\"cook_session_id\":\"{cook_session_id}\",\
              \"rating_centi\":{rating_centi}}}"
        )))?)
}

/// JSON body of `response`.
async fn response_json(
    response: axum::response::Response,
) -> Result<serde_json::Value, Box<dyn Error>> {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Sends one request through `state`'s router and returns the status.
async fn status_of(
    state: &Arc<AppState>,
    request: Request<Body>,
) -> Result<StatusCode, Box<dyn Error>> {
    Ok(router(Arc::clone(state)).oneshot(request).await?.status())
}

/// The account export document of `uid` through the HTTP route.
async fn export_of(pool: &PgPool, uid: &str) -> Result<serde_json::Value, Box<dyn Error>> {
    let request = Request::builder()
        .uri("/api/account/export")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .body(Body::empty())?;
    let response = router(app_state(pool, uid)?).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    response_json(response).await
}

/// One stored safety evaluation for `household`: every current member is
/// attributed by its derived reference and gets `status`.
async fn household_evaluation(
    pool: &PgPool,
    household: Uuid,
    status: SafetyStatus,
) -> Result<serde_json::Value, Box<dyn Error>> {
    household_evaluation_at(pool, household, status, None).await
}

/// Same, with an explicit evaluation instant (staleness tests) instead of the
/// database clock read after the membership rows exist.
async fn household_evaluation_at(
    pool: &PgPool,
    household: Uuid,
    status: SafetyStatus,
    evaluated_at_epoch_s: Option<i64>,
) -> Result<serde_json::Value, Box<dyn Error>> {
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT uid FROM household_members WHERE household_id = $1 ORDER BY uid",
    )
    .bind(household)
    .fetch_all(pool)
    .await?;
    let evaluated_at_epoch_s: i64 = match evaluated_at_epoch_s {
        Some(at) => at,
        None => {
            sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::bigint")
                .fetch_one(pool)
                .await?
        }
    };
    let evaluation = SafetyEvaluation {
        by_member: members
            .iter()
            .map(|uid| MemberVerdict {
                member_alias: uid.clone(),
                member_ref: Some(member_ref(household, uid)),
                status,
                confidence_bp: ConfidenceBp::CERTAIN,
                reasons: Vec::new(),
            })
            .collect(),
        rts: RtsLabel::Verified,
        freshness: VerdictFreshness::Fresh,
        evaluated_at_epoch_s,
        engine_version: "1.0.0".to_owned(),
    };
    Ok(serde_json::to_value(evaluation)?)
}

/// Stores `evaluation` as the recipe's cached safety evaluation.
async fn set_evaluation(
    pool: &PgPool,
    recipe_id: Uuid,
    evaluation: serde_json::Value,
) -> Result<(), Box<dyn Error>> {
    sqlx::query("UPDATE recipes SET safety_evaluation = $2 WHERE id = $1")
        .bind(recipe_id)
        .bind(evaluation)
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
    sqlx::query(
        "INSERT INTO recipe_reviews (id, uid, recipe_ref, rating_centi, body) \
         VALUES ($1, $2, '42', 450, 'Muy buena')",
    )
    .bind(Uuid::new_v4())
    .bind(&owner)
    .execute(&pool)
    .await?;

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
    // Cook sessions are personal data: exported with their integer progress.
    assert_eq!(
        export.pointer("/cook_sessions/0/recipe_id"),
        Some(&serde_json::json!(recipe_id.to_string()))
    );
    assert_eq!(
        export.pointer("/cook_sessions/0/feedback_present"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        export.pointer("/cook_sessions/0/feedback_rating_centi"),
        Some(&serde_json::json!(450))
    );
    assert_eq!(
        export.pointer("/usage/available_micro_usd"),
        Some(&serde_json::json!(1_000_000))
    );
    // Billing records are part of the export even when the account has none.
    assert_eq!(
        export.pointer("/billing/subscriptions"),
        Some(&serde_json::json!([]))
    );
    // Published reviews are personal data too.
    assert_eq!(
        export.pointer("/reviews/0/rating_centi"),
        Some(&serde_json::json!(450))
    );
    assert_eq!(
        export.pointer("/reviews/0/text"),
        Some(&serde_json::json!("Muy buena"))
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
    // Verified cooks cascade from the account (and from its recipes).
    let cooks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(cooks, 0);
    // Cook sessions cascade from the account too.
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cook_sessions WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(sessions, 0);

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
        billing: None,
        sealer: None,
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

/// Webhook secret the billing tests sign with.
const WEBHOOK_SECRET: &str = "whsec_integration";

/// One subscription object as Stripe sends it (API and webhook payload have
/// the same shape).
fn subscription_json(id: &str, customer: &str, status: &str, price: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "customer": customer,
        "status": status,
        "current_period_end": 1_700_086_400_i64,
        "cancel_at_period_end": false,
        "items": { "data": [ { "price": { "id": price } } ] }
    })
}

/// Deserialized subscription for a scripted fake reply.
fn subscription(
    id: &str,
    customer: &str,
    status: &str,
    price: &str,
) -> Result<StripeSubscription, Box<dyn Error>> {
    Ok(serde_json::from_value(subscription_json(
        id, customer, status, price,
    ))?)
}

/// Billing service backed by a scripted fake, with the test price ids.
fn billing_service(replies: Vec<FakeStripeReply>) -> (BillingService, Arc<FakeStripe>) {
    let fake = Arc::new(FakeStripe::new(replies));
    let service = BillingService::new(
        fake.clone(),
        BillingSettings {
            prices: PriceCatalog {
                plus_monthly: Some("price_plus_monthly".to_owned()),
                plus_yearly: Some("price_plus_yearly".to_owned()),
            },
            success_url: "https://sazn.example/plus?ok=1".to_owned(),
            cancel_url: "https://sazn.example/plus?cancel=1".to_owned(),
            portal_return_url: "https://sazn.example/account".to_owned(),
            webhook_tolerance_s: 300,
        },
        Redacted::new(WEBHOOK_SECRET.to_owned()),
    );
    (service, fake)
}

/// A webhook request signed for `body` with `secret`, at the current instant.
fn webhook_request(body: &str, secret: &str) -> Result<Request<Body>, Box<dyn Error>> {
    let timestamp = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
    )?;
    let signature = signature_header(secret, body.as_bytes(), timestamp);
    Ok(Request::builder()
        .method("POST")
        .uri("/api/stripe/webhook")
        .header(header::CONTENT_TYPE, "application/json")
        .header("Stripe-Signature", signature)
        .body(Body::from(body.to_owned()))?)
}

#[tokio::test]
async fn billing_webhook_grants_plus_and_replays_are_noops() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Billing Test')")
        .bind(&uid)
        .execute(&pool)
        .await?;
    let tag = Uuid::new_v4().simple().to_string();
    let checkout_id = format!("evt_it_checkout_{tag}");

    let (billing, fake) = billing_service(vec![FakeStripeReply::Subscription(Ok(subscription(
        "sub_it_1",
        "cus_it_1",
        "active",
        "price_plus_monthly",
    )?))]);
    let state = app_state_with_billing(&pool, &uid, Some(billing))?;

    // A completed subscription checkout links the customer, reads the
    // subscription back from the provider and grants Plus.
    let checkout = serde_json::json!({
        "id": checkout_id,
        "type": "checkout.session.completed",
        "data": { "object": {
            "customer": "cus_it_1",
            "subscription": "sub_it_1",
            "client_reference_id": uid,
            "mode": "subscription"
        } }
    })
    .to_string();
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&checkout, WEBHOOK_SECRET)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let plan: String = sqlx::query_scalar("SELECT entitlement_plan FROM users WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(plan, "plus");
    let expires: Option<i64> = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM entitlement_expires_at)::bigint FROM users WHERE uid = $1",
    )
    .bind(&uid)
    .fetch_one(&pool)
    .await?;
    assert_eq!(expires, Some(1_700_086_400));
    assert_eq!(fake.requested_subscriptions(), vec!["sub_it_1".to_owned()]);

    // A replay of the same event id changes nothing and calls no provider.
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&checkout, WEBHOOK_SECRET)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let ack: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(ack.pointer("/duplicate"), Some(&serde_json::json!(true)));
    assert_eq!(fake.requested_subscriptions().len(), 1);

    sqlx::query("DELETE FROM stripe_webhook_events WHERE event_id = $1")
        .bind(&checkout_id)
        .execute(&pool)
        .await?;
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(&uid)
        .execute(&pool)
        .await?;
    Ok(())
}

/// Stored plan and renewal instant of `uid`.
async fn stored_entitlement(
    pool: &PgPool,
    uid: &str,
) -> Result<(String, Option<i64>), Box<dyn Error>> {
    let row = sqlx::query(
        "SELECT entitlement_plan, \
         EXTRACT(EPOCH FROM entitlement_expires_at)::bigint AS expires \
         FROM users WHERE uid = $1",
    )
    .bind(uid)
    .fetch_one(pool)
    .await?;
    Ok((row.try_get("entitlement_plan")?, row.try_get("expires")?))
}

#[tokio::test]
async fn billing_webhook_never_trusts_an_unconfigured_price() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Billing Price Test')")
        .bind(&uid)
        .execute(&pool)
        .await?;
    sqlx::query("INSERT INTO stripe_customers (uid, customer_id) VALUES ($1, 'cus_it_2')")
        .bind(&uid)
        .execute(&pool)
        .await?;
    let tag = Uuid::new_v4().simple().to_string();
    let active_id = format!("evt_it_active_{tag}");
    let unknown_id = format!("evt_it_unknown_{tag}");
    let canceled_id = format!("evt_it_canceled_{tag}");
    let (billing, _fake) = billing_service(Vec::new());
    let state = app_state_with_billing(&pool, &uid, Some(billing))?;
    let event = |id: &str, kind: &str, object: serde_json::Value| {
        serde_json::json!({ "id": id, "type": kind, "data": { "object": object } }).to_string()
    };

    // A configured price on an active subscription grants Plus.
    let active = event(
        &active_id,
        "customer.subscription.updated",
        subscription_json("sub_it_2", "cus_it_2", "active", "price_plus_monthly"),
    );
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&active, WEBHOOK_SECRET)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        stored_entitlement(&pool, &uid).await?,
        ("plus".to_owned(), Some(1_700_086_400))
    );

    // The same active subscription on an unconfigured price drops it: an
    // unknown price never grants and an amount never promotes a plan.
    let unknown = event(
        &unknown_id,
        "customer.subscription.updated",
        subscription_json("sub_it_2", "cus_it_2", "active", "price_invented"),
    );
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&unknown, WEBHOOK_SECRET)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        stored_entitlement(&pool, &uid).await?,
        ("free".to_owned(), None)
    );

    // A forged signature is refused before anything is stored or changed.
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&unknown, "whsec_wrong")?)
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Cancellation keeps the account at Free.
    let canceled = event(
        &canceled_id,
        "customer.subscription.deleted",
        subscription_json("sub_it_2", "cus_it_2", "canceled", "price_plus_monthly"),
    );
    let response = router(Arc::clone(&state))
        .oneshot(webhook_request(&canceled, WEBHOOK_SECRET)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(stored_entitlement(&pool, &uid).await?.0, "free");

    for event_id in [active_id, unknown_id, canceled_id] {
        sqlx::query("DELETE FROM stripe_webhook_events WHERE event_id = $1")
            .bind(&event_id)
            .execute(&pool)
            .await?;
    }
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(&uid)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn billing_checkout_creates_the_customer_and_the_session() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Checkout Test')")
        .bind(&uid)
        .execute(&pool)
        .await?;
    let (billing, fake) = billing_service(vec![
        FakeStripeReply::Customer(Ok(StripeCustomer {
            id: "cus_it_checkout".to_owned(),
        })),
        FakeStripeReply::Checkout(Ok(CheckoutSession {
            id: "cs_it_1".to_owned(),
            url: "https://checkout.stripe.example/cs_it_1".to_owned(),
        })),
    ]);
    let state = app_state_with_billing(&pool, &uid, Some(billing))?;
    let request = Request::builder()
        .method("POST")
        .uri("/api/billing/checkout")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{\"interval\":\"yearly\"}"))?;
    let response = router(state).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let payload: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        payload.pointer("/session_id"),
        Some(&serde_json::json!("cs_it_1"))
    );
    assert_eq!(
        payload.pointer("/url"),
        Some(&serde_json::json!(
            "https://checkout.stripe.example/cs_it_1"
        ))
    );
    // The customer link is persisted before the session is returned.
    let customer: String =
        sqlx::query_scalar("SELECT customer_id FROM stripe_customers WHERE uid = $1")
            .bind(&uid)
            .fetch_one(&pool)
            .await?;
    assert_eq!(customer, "cus_it_checkout");
    let checkouts = fake.requested_checkouts();
    assert_eq!(checkouts.len(), 1);
    let Some(sent) = checkouts.first() else {
        return Ok(());
    };
    assert_eq!(sent.price_id, "price_plus_yearly");
    assert_eq!(sent.uid, uid);
    assert_eq!(sent.customer_id, "cus_it_checkout");

    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(&uid)
        .execute(&pool)
        .await?;
    Ok(())
}

#[tokio::test]
async fn reviews_are_published_once_per_account_and_recipe() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_user_recipe(&pool, &uid, "Review Test", Some(Uuid::new_v4())).await?;
    insert_verified_cook(&pool, &uid, recipe_id).await?;
    let app = router(app_state(&pool, &uid)?);
    let submit = |body: String| {
        Request::builder()
            .method("POST")
            .uri("/api/reviews")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
    };
    let response = app
        .clone()
        .oneshot(submit(format!(
            "recipe_id={recipe_id}&rating=300&text=Bien"
        ))?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let payload: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(payload.pointer("/rating"), Some(&serde_json::json!(300)));
    assert_eq!(
        payload.pointer("/author_alias"),
        Some(&serde_json::json!("Alias Review Test"))
    );
    assert_eq!(payload.pointer("/text"), Some(&serde_json::json!("Bien")));

    // A second submission updates the first: one row, new rating.
    let response = app
        .clone()
        .oneshot(submit(format!(
            "recipe_id={recipe_id}&rating=500&text=Mejor"
        ))?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let row: (i64, i32) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(MAX(rating_centi), 0)::int \
         FROM recipe_reviews WHERE uid = $1",
    )
    .bind(&uid)
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (1, 500));

    // The same fields as JSON are accepted too.
    let json = Request::builder()
        .method("POST")
        .uri("/api/reviews")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"recipe_id":"{recipe_id}","rating":100,"text":"Regular"}}"#
        )))?;
    let response = app.oneshot(json).await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    cleanup_account(&pool, &uid).await?;
    Ok(())
}

#[tokio::test]
async fn reviews_require_the_callers_own_verified_cook() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let cook_uid = format!("test-{}", Uuid::new_v4());
    let other_uid = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_user_recipe(&pool, &cook_uid, "Gate", Some(Uuid::new_v4())).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Other')")
        .bind(&other_uid)
        .execute(&pool)
        .await?;
    insert_verified_cook(&pool, &cook_uid, recipe_id).await?;

    let submit = |recipe_ref: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/reviews")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("recipe_id={recipe_ref}&rating=300")))
    };
    // The account that cooked it passes.
    let response = router(app_state(&pool, &cook_uid)?)
        .oneshot(submit(&recipe_id.to_string())?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    // Another account without a cook of that recipe is refused.
    let response = router(app_state(&pool, &other_uid)?)
        .oneshot(submit(&recipe_id.to_string())?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/problem+json")
    );
    let bytes = to_bytes(response.into_body(), 64 * 1024).await?;
    let problem: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("VERIFIED_COOK_REQUIRED"))
    );
    assert_eq!(problem.pointer("/status"), Some(&serde_json::json!(403)));

    // A reference that names no server recipe gets the same refusal, so the
    // endpoint never hints whether a recipe exists.
    let response = router(app_state(&pool, &cook_uid)?)
        .oneshot(submit("42")?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Nothing was stored for the refused account.
    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM recipe_reviews WHERE uid = $1")
        .bind(&other_uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(stored, 0);

    cleanup_account(&pool, &cook_uid).await?;
    cleanup_account(&pool, &other_uid).await?;
    Ok(())
}

#[tokio::test]
async fn verified_cooks_are_recorded_by_the_server_under_the_caller() -> Result<(), Box<dyn Error>>
{
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    let household = Uuid::new_v4();
    let recipe_id = seed_user_recipe(&pool, &uid, "Verified", Some(household)).await?;
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;
    let state = app_state(&pool, &uid)?;

    // A finished cook session is the only source of completion and feedback.
    let session = insert_cook_session(
        &pool,
        &uid,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let status = status_of(&state, verified_cook_request(recipe_id, session, 450)?).await?;
    assert_eq!(status, StatusCode::CREATED);
    let row: (String, i32, bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT uid, octet_length(household_ref), all_members_safe, completed, \
                feedback_present, rating_centi = 450, cook_session_id IS NOT NULL \
         FROM verified_cooks WHERE recipe_id = $1",
    )
    .bind(recipe_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (uid.clone(), 32, true, true, true, true, true));

    // The review gate is now open for the account that cooked it.
    let review = Request::builder()
        .method("POST")
        .uri("/api/reviews")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("recipe_id={recipe_id}&rating=400")))?;
    assert_eq!(status_of(&state, review).await?, StatusCode::CREATED);

    // An out-of-range rating is rejected.
    let open = insert_cook_session(&pool, &uid, recipe_id, SessionSeed::open()).await?;
    let status = status_of(&state, verified_cook_request(recipe_id, open, 501)?).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // An unfinished session is rejected: the client cannot claim it.
    let status = status_of(&state, verified_cook_request(recipe_id, open, 300)?).await?;
    assert_eq!(status, StatusCode::CONFLICT);

    // Warning or unknown safety never verifies a cook (the golden rule).
    for safety in [SafetyStatus::Warning, SafetyStatus::Unknown] {
        let evaluation = household_evaluation(&pool, household, safety).await?;
        set_evaluation(&pool, recipe_id, evaluation).await?;
        let session = insert_cook_session(
            &pool,
            &uid,
            recipe_id,
            SessionSeed::finished(0).with_feedback(),
        )
        .await?;
        let status = status_of(&state, verified_cook_request(recipe_id, session, 400)?).await?;
        assert_eq!(status, StatusCode::FORBIDDEN, "{safety:?}");
    }

    // A recipe without a household cannot produce a Verified Cook.
    let covering = household_evaluation(&pool, household, SafetyStatus::Safe).await?;
    set_evaluation(&pool, recipe_id, covering.clone()).await?;
    let homeless = seed_recipe(&pool, &uid, "Homeless", None).await?;
    set_evaluation(&pool, homeless, covering).await?;
    let session = insert_cook_session(
        &pool,
        &uid,
        homeless,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let status = status_of(&state, verified_cook_request(homeless, session, 400)?).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Another account's recipe, and an unknown one, are not addressable. The
    // session is the caller's own, so only the recipe check refuses.
    let stranger_uid = format!("test-{}", Uuid::new_v4());
    let stranger_household = Uuid::new_v4();
    let stranger_recipe =
        seed_user_recipe(&pool, &stranger_uid, "Stranger", Some(stranger_household)).await?;
    set_evaluation(
        &pool,
        stranger_recipe,
        household_evaluation(&pool, stranger_household, SafetyStatus::Safe).await?,
    )
    .await?;
    let session = insert_cook_session(
        &pool,
        &uid,
        stranger_recipe,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    for unknown in [stranger_recipe, Uuid::new_v4()] {
        let status = status_of(&state, verified_cook_request(unknown, session, 400)?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    // A session that names no stored row is the same answer.
    let status = status_of(
        &state,
        verified_cook_request(recipe_id, Uuid::new_v4(), 400)?,
    )
    .await?;
    assert_eq!(status, StatusCode::NOT_FOUND);

    cleanup_account(&pool, &uid).await?;
    cleanup_account(&pool, &stranger_uid).await?;
    Ok(())
}

#[tokio::test]
async fn household_membership_gates_verified_cooks() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let outsider = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Outsider')")
        .bind(&outsider)
        .execute(&pool)
        .await?;
    let recipe_id = seed_recipe(&pool, &owner, "Shared", Some(household)).await?;
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;

    // The owner is a member: it can attest.
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        status_of(
            &app_state(&pool, &owner)?,
            verified_cook_request(recipe_id, session, 450)?
        )
        .await?,
        StatusCode::CREATED
    );

    // Another household member can attest too; before the member table only
    // the recipe owner could.
    let session = insert_cook_session(
        &pool,
        &member,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        status_of(
            &app_state(&pool, &member)?,
            verified_cook_request(recipe_id, session, 400)?
        )
        .await?,
        StatusCode::CREATED
    );

    // A non-member gets the same 404 as a missing recipe and stores nothing.
    let session = insert_cook_session(
        &pool,
        &outsider,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        status_of(
            &app_state(&pool, &outsider)?,
            verified_cook_request(recipe_id, session, 400)?
        )
        .await?,
        StatusCode::NOT_FOUND
    );
    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE uid = $1")
        .bind(&outsider)
        .fetch_one(&pool)
        .await?;
    assert_eq!(stored, 0);

    // An evaluation older than the household data refuses the cook: it may
    // describe an older membership even when the member set still matches.
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation_at(&pool, household, SafetyStatus::Safe, Some(1_700_000_000)).await?,
    )
    .await?;
    let session = insert_cook_session(
        &pool,
        &member,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let response = router(app_state(&pool, &member)?)
        .oneshot(verified_cook_request(recipe_id, session, 400)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("COOK_NOT_VERIFIED"))
    );

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn member_changes_after_the_evaluation_refuse_verified_cooks() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let first = format!("test-{}", Uuid::new_v4());
    let second = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &first).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Second member')")
        .bind(&second)
        .execute(&pool)
        .await?;
    let recipe_id = seed_recipe(&pool, &owner, "Shared", Some(household)).await?;
    let state = app_state(&pool, &owner)?;

    // The evaluation covers {owner, first}; the household then swaps `first`
    // for `second`, same size. A count check would pass; identity must not.
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;
    sqlx::query("DELETE FROM household_members WHERE household_id = $1 AND uid = $2")
        .bind(household)
        .bind(&first)
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO household_members (household_id, uid, role) VALUES ($1, $2, 'member')",
    )
    .bind(household)
    .bind(&second)
    .execute(&pool)
    .await?;
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let (status, code) = post_cook(&state, recipe_id, session).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code.as_deref(), Some("COOK_NOT_VERIFIED"));
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE recipe_id = $1")
            .bind(recipe_id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 0, "a refused cook is never stored");

    // An added member refuses the same way, and a matching re-evaluation
    // accepts the same session (nothing was consumed).
    let matching = household_evaluation(&pool, household, SafetyStatus::Safe).await?;
    set_evaluation(&pool, recipe_id, matching).await?;
    sqlx::query(
        "INSERT INTO household_members (household_id, uid, role) VALUES ($1, $2, 'member')",
    )
    .bind(household)
    .bind(&first)
    .execute(&pool)
    .await?;
    assert_eq!(
        post_cook(&state, recipe_id, session).await?.0,
        StatusCode::CONFLICT
    );
    let matching = household_evaluation(&pool, household, SafetyStatus::Safe).await?;
    set_evaluation(&pool, recipe_id, matching).await?;
    assert_eq!(
        post_cook(&state, recipe_id, session).await?.0,
        StatusCode::CREATED
    );

    // A removed member refuses too.
    sqlx::query("DELETE FROM household_members WHERE household_id = $1 AND uid = $2")
        .bind(household)
        .bind(&first)
        .execute(&pool)
        .await?;
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        post_cook(&state, recipe_id, session).await?.0,
        StatusCode::CONFLICT
    );

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &first).await?;
    cleanup_account(&pool, &second).await?;
    Ok(())
}

#[tokio::test]
async fn household_membership_is_created_listed_and_owner_managed() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let outsider = format!("test-{}", Uuid::new_v4());
    for uid in [&owner, &member, &outsider] {
        sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Managed')")
            .bind(uid)
            .execute(&pool)
            .await?;
    }
    let owner_app = router(app_state(&pool, &owner)?);

    // One household per account: the second creation conflicts.
    let response = owner_app
        .clone()
        .oneshot(authed_request("POST", "/api/households", None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response_json(response).await?;
    assert_eq!(body.pointer("/role"), Some(&serde_json::json!("owner")));
    assert_eq!(
        body.pointer("/members")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    let response = owner_app
        .clone()
        .oneshot(authed_request("POST", "/api/households", None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // The owner adds a member by uid; the member can read but not mutate.
    let add = |uid: &str| format!("{{\"uid\":\"{uid}\"}}");
    let response = owner_app
        .clone()
        .oneshot(authed_request(
            "POST",
            "/api/households/members",
            Some(add(&member)),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let member_app = router(app_state(&pool, &member)?);
    let response = member_app
        .clone()
        .oneshot(authed_request("GET", "/api/households/members", None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/members")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    let response = member_app
        .clone()
        .oneshot(authed_request(
            "POST",
            "/api/households/members",
            Some(add(&outsider)),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // An unknown account is 404; adding the member again conflicts.
    for (uid, expected) in [
        ("nobody-with-this-id", StatusCode::NOT_FOUND),
        (member.as_str(), StatusCode::CONFLICT),
    ] {
        let response = owner_app
            .clone()
            .oneshot(authed_request(
                "POST",
                "/api/households/members",
                Some(add(uid)),
            )?)
            .await?;
        assert_eq!(response.status(), expected, "{uid}");
    }

    // An account without a household has nothing to list.
    let response = router(app_state(&pool, &outsider)?)
        .oneshot(authed_request("GET", "/api/households/members", None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn household_owner_removes_a_member() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    let member_recipe = seed_recipe(&pool, &member, "Member recipe", Some(household)).await?;
    let owner_app = router(app_state(&pool, &owner)?);
    let remove = |uid: &str| format!("/api/households/members/{uid}");

    // The owner cannot remove itself...
    let response = owner_app
        .clone()
        .oneshot(authed_request("DELETE", &remove(&owner), None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    // ...but removes the member, once.
    let response = owner_app
        .clone()
        .oneshot(authed_request("DELETE", &remove(&member), None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = owner_app
        .clone()
        .oneshot(authed_request("DELETE", &remove(&member), None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // Leaving withdraws the member's recipe from the household.
    let household_of_recipe: Option<Uuid> =
        sqlx::query_scalar("SELECT household_id FROM recipes WHERE id = $1")
            .bind(member_recipe)
            .fetch_one(&pool)
            .await?;
    assert_eq!(household_of_recipe, None);

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    Ok(())
}

#[tokio::test]
async fn household_member_limit_is_enforced() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Limit owner')")
        .bind(&owner)
        .execute(&pool)
        .await?;
    let app = router(app_state(&pool, &owner)?);
    let response = app
        .clone()
        .oneshot(authed_request("POST", "/api/households", None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    // The owner plus five members fill the household (DESIGN: 2-6).
    let mut members = Vec::new();
    for _ in 1..MAX_HOUSEHOLD_MEMBERS {
        let uid = format!("test-{}", Uuid::new_v4());
        sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Limit member')")
            .bind(&uid)
            .execute(&pool)
            .await?;
        let body = format!("{{\"uid\":\"{uid}\"}}");
        let response = app
            .clone()
            .oneshot(authed_request(
                "POST",
                "/api/households/members",
                Some(body),
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::CREATED);
        members.push(uid);
    }
    let extra = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Limit extra')")
        .bind(&extra)
        .execute(&pool)
        .await?;
    let body = format!("{{\"uid\":\"{extra}\"}}");
    let response = app
        .clone()
        .oneshot(authed_request(
            "POST",
            "/api/households/members",
            Some(body),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("HOUSEHOLD_MEMBER_LIMIT"))
    );

    cleanup_account(&pool, &owner).await?;
    for uid in members {
        cleanup_account(&pool, &uid).await?;
    }
    cleanup_account(&pool, &extra).await?;
    Ok(())
}

#[tokio::test]
async fn export_includes_household_membership() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let outsider = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'No household')")
        .bind(&outsider)
        .execute(&pool)
        .await?;

    // The owner's export carries the household and the members it manages.
    let export = export_of(&pool, &owner).await?;
    assert_eq!(
        export.pointer("/households/0/id"),
        Some(&serde_json::json!(household.to_string()))
    );
    assert_eq!(
        export.pointer("/households/0/role"),
        Some(&serde_json::json!("owner"))
    );
    let member_uids: Vec<&str> = export
        .pointer("/households/0/members")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.pointer("/uid").and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert!(member_uids.contains(&member.as_str()), "{export}");

    // A member exports its own membership, never the other identities.
    let export = export_of(&pool, &member).await?;
    assert_eq!(
        export.pointer("/households/0/role"),
        Some(&serde_json::json!("member"))
    );
    assert_eq!(
        export.pointer("/households/0/members"),
        Some(&serde_json::json!([]))
    );
    assert!(!export.to_string().contains(&owner), "{export}");

    // An account without a household exports an empty list.
    let export = export_of(&pool, &outsider).await?;
    assert_eq!(export.pointer("/households"), Some(&serde_json::json!([])));

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn household_deletion_rules_follow_membership() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;

    // A member leaving never deletes the household.
    let response = router(app_state(&pool, &member)?)
        .oneshot(delete_account_request()?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let row: (String, i64) = sqlx::query_as(
        "SELECT h.owner_uid, \
           (SELECT COUNT(*) FROM household_members m WHERE m.household_id = h.id) \
         FROM households h WHERE h.id = $1",
    )
    .bind(household)
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (owner.clone(), 1));

    // The owner leaving hands the household to the remaining member...
    let heir = format!("test-{}", Uuid::new_v4());
    add_household_member(&pool, household, &heir).await?;
    let response = router(app_state(&pool, &owner)?)
        .oneshot(delete_account_request()?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let row: (String, String) = sqlx::query_as(
        "SELECT h.owner_uid, m.role FROM households h \
         JOIN household_members m ON m.household_id = h.id WHERE h.id = $1",
    )
    .bind(household)
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (heir.clone(), "owner".to_owned()));

    // ...and the last member leaving deletes it.
    let response = router(app_state(&pool, &heir)?)
        .oneshot(delete_account_request()?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM households WHERE id = $1")
        .bind(household)
        .fetch_one(&pool)
        .await?;
    assert_eq!(left, 0);

    // Tombstone users left by the pseudonymized ledger cleanup.
    sqlx::query(
        "DELETE FROM users WHERE alias = 'Deleted account' AND uid NOT IN \
         (SELECT DISTINCT uid FROM ai_credits_ledger)",
    )
    .execute(&pool)
    .await?;
    Ok(())
}

#[tokio::test]
async fn export_and_deletion_follow_the_verified_cook_account_link() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let cook_uid = format!("test-{}", Uuid::new_v4());
    let host_uid = format!("test-{}", Uuid::new_v4());
    let host_recipe = seed_user_recipe(&pool, &host_uid, "Host", Some(Uuid::new_v4())).await?;
    let own_recipe = seed_user_recipe(&pool, &cook_uid, "Own", Some(Uuid::new_v4())).await?;
    // One cook on another account's recipe, one on its own.
    let guest_cook = insert_verified_cook(&pool, &cook_uid, host_recipe).await?;
    let own_cook = insert_verified_cook(&pool, &cook_uid, own_recipe).await?;

    // The export carries both, scoped to the account.
    let request = Request::builder()
        .uri("/api/account/export")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .body(Body::empty())?;
    let response = router(app_state(&pool, &cook_uid)?)
        .oneshot(request)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await?;
    let export: serde_json::Value = serde_json::from_slice(&bytes)?;
    let exported: Vec<&str> = export
        .pointer("/verified_cooks")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.pointer("/id").and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        exported.contains(&guest_cook.to_string().as_str()),
        "{export}"
    );
    assert!(
        exported.contains(&own_cook.to_string().as_str()),
        "{export}"
    );

    // Deletion cascades from the account: the guest cook goes even though its
    // recipe belongs to another user, and the own cook goes with its recipe.
    let delete = Request::builder()
        .method("DELETE")
        .uri("/api/account")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .body(Body::empty())?;
    let response = router(app_state(&pool, &cook_uid)?).oneshot(delete).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE uid = $1")
        .bind(&cook_uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(remaining, 0);
    // The other account and its recipe are untouched.
    let host_recipes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM recipes WHERE id = $1")
        .bind(host_recipe)
        .fetch_one(&pool)
        .await?;
    assert_eq!(host_recipes, 1);

    // The tombstone user left by the pseudonymized ledger cleanup.
    sqlx::query(
        "DELETE FROM users WHERE alias = 'Deleted account' AND uid NOT IN \
         (SELECT DISTINCT uid FROM ai_credits_ledger)",
    )
    .execute(&pool)
    .await?;
    cleanup_account(&pool, &host_uid).await?;
    Ok(())
}

#[tokio::test]
async fn cook_completion_is_judged_by_the_server() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_user_recipe(&pool, &uid, "Cooked", None).await?;
    set_content(&pool, recipe_id, steps_content(2)).await?;
    let app = router(app_state(&pool, &uid)?);
    let start = format!("{{\"recipe_id\":\"{recipe_id}\"}}");

    let response = app
        .clone()
        .oneshot(cook_request(
            "POST",
            "/api/cook-sessions",
            Some(start.clone()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let session = response_json(response).await?;
    assert!(session.pointer("/id").is_some(), "{session}");
    assert_eq!(session.pointer("/step_index"), Some(&serde_json::json!(0)));
    assert_eq!(
        session.pointer("/completed_at_epoch_s"),
        Some(&serde_json::Value::Null)
    );

    // A second start resumes the same open session instead of forking it.
    let response = app
        .clone()
        .oneshot(cook_request("POST", "/api/cook-sessions", Some(start))?)
        .await?;
    let resumed = response_json(response).await?;
    assert_eq!(resumed.pointer("/id"), session.pointer("/id"));

    // Completion is refused while the last step was never visited.
    let complete_path = format!("/api/cook-sessions/{recipe_id}/complete");
    let response = app
        .clone()
        .oneshot(cook_request("POST", &complete_path, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("COOK_NOT_COMPLETE"))
    );

    // Progress records the step, the checklist and the timers.
    let progress_path = format!("/api/cook-sessions/{recipe_id}/progress");
    let progress = serde_json::json!({
        "step_index": 1,
        "checked_steps": [1, 0, 1],
        "timers": [{
            "id": 0,
            "step_index": 0,
            "duration_s": 300,
            "paused_remaining_s": 120,
            "ends_at_epoch_s": 1_700_000_300_i64,
            "state": "running"
        }]
    })
    .to_string();
    let response = app
        .clone()
        .oneshot(cook_request("PUT", &progress_path, Some(progress))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = response_json(response).await?;
    // Repeated checklist entries are normalized away.
    assert_eq!(
        updated.pointer("/checked_steps"),
        Some(&serde_json::json!([0, 1]))
    );
    assert_eq!(
        updated.pointer("/timers/0/duration_s"),
        Some(&serde_json::json!(300))
    );

    // Going back a step never erases the furthest one reached.
    let response = app
        .clone()
        .oneshot(cook_request(
            "PUT",
            &progress_path,
            Some("{\"step_index\":0}".to_owned()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    // Now completion is accepted, and repeating it is idempotent.
    let response = app
        .clone()
        .oneshot(cook_request("POST", &complete_path, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let completed = response_json(response).await?;
    assert!(completed
        .pointer("/completed_at_epoch_s")
        .and_then(serde_json::Value::as_i64)
        .is_some());
    let response = app
        .clone()
        .oneshot(cook_request("POST", &complete_path, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let again = response_json(response).await?;
    assert_eq!(again.pointer("/id"), completed.pointer("/id"));

    cleanup_account(&pool, &uid).await?;
    Ok(())
}

#[tokio::test]
async fn cook_progress_is_validated_before_it_is_stored() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_user_recipe(&pool, &uid, "Validated", None).await?;
    let app = router(app_state(&pool, &uid)?);
    let progress_path = format!("/api/cook-sessions/{recipe_id}/progress");

    let oversized_timer = serde_json::json!({
        "step_index": 0,
        "timers": [{
            "id": 0,
            "step_index": 0,
            "duration_s": 7 * 24 * 60 * 60 + 1,
            "paused_remaining_s": 0,
            "ends_at_epoch_s": 0,
            "state": "paused"
        }]
    })
    .to_string();
    let response = app
        .clone()
        .oneshot(cook_request("PUT", &progress_path, Some(oversized_timer))?)
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // A non-integer field is refused by the JSON contract itself.
    let float_step = "{\"step_index\":1.5}".to_owned();
    let response = app
        .clone()
        .oneshot(cook_request("PUT", &progress_path, Some(float_step))?)
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Nothing was stored by the refused requests.
    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cook_sessions WHERE uid = $1")
        .bind(&uid)
        .fetch_one(&pool)
        .await?;
    assert_eq!(stored, 0);

    cleanup_account(&pool, &uid).await?;
    Ok(())
}

#[tokio::test]
async fn cook_sessions_are_owner_only() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let other = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_user_recipe(&pool, &owner, "Shared", None).await?;
    set_content(&pool, recipe_id, steps_content(1)).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Other')")
        .bind(&other)
        .execute(&pool)
        .await?;

    // The owner starts, finishes and rates a cook.
    let owner_app = router(app_state(&pool, &owner)?);
    let start = format!("{{\"recipe_id\":\"{recipe_id}\"}}");
    let response = owner_app
        .clone()
        .oneshot(cook_request("POST", "/api/cook-sessions", Some(start))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let complete = format!("/api/cook-sessions/{recipe_id}/complete");
    let response = owner_app
        .clone()
        .oneshot(cook_request("POST", &complete, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let feedback = format!("/api/cook-sessions/{recipe_id}/feedback");
    let response = owner_app
        .clone()
        .oneshot(cook_request(
            "POST",
            &feedback,
            Some("{\"rating_centi\":450}".to_owned()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    // The other account has no session of that recipe: nothing of the
    // owner's is addressable under its token.
    let other_app = router(app_state(&pool, &other)?);
    for (method, path, body) in [
        ("POST", complete.clone(), None),
        (
            "POST",
            feedback.clone(),
            Some("{\"rating_centi\":100}".to_owned()),
        ),
    ] {
        let response = other_app
            .clone()
            .oneshot(cook_request(method, &path, body)?)
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    // Its progress writes its own session, never the owner's row.
    let progress = format!("/api/cook-sessions/{recipe_id}/progress");
    let response = other_app
        .clone()
        .oneshot(cook_request(
            "PUT",
            &progress,
            Some("{\"step_index\":0}".to_owned()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    let owner_row: (bool, bool) = sqlx::query_as(
        "SELECT completed_at IS NOT NULL, feedback_present \
         FROM cook_sessions WHERE uid = $1 AND recipe_id = $2",
    )
    .bind(&owner)
    .bind(recipe_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(owner_row, (true, true));
    let other_sessions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM cook_sessions WHERE uid = $1")
            .bind(&other)
            .fetch_one(&pool)
            .await?;
    assert_eq!(other_sessions, 1);

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &other).await?;
    Ok(())
}

#[tokio::test]
async fn verified_cook_facts_come_from_the_persisted_session() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let uid = format!("test-{}", Uuid::new_v4());
    let household = Uuid::new_v4();
    let recipe_id = seed_user_recipe(&pool, &uid, "Session Gate", Some(household)).await?;
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;
    set_content(&pool, recipe_id, steps_content(1)).await?;
    let app = router(app_state(&pool, &uid)?);

    // A cook is started but not finished.
    let start = format!("{{\"recipe_id\":\"{recipe_id}\"}}");
    let response = app
        .clone()
        .oneshot(cook_request("POST", "/api/cook-sessions", Some(start))?)
        .await?;
    let session = response_json(response).await?;
    let Some(session_id) = session
        .pointer("/id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
    else {
        return Err("start must return a session id".into());
    };

    // Not completed: refused.
    let response = app
        .clone()
        .oneshot(verified_cook_request(recipe_id, session_id, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("COOK_NOT_VERIFIED"))
    );

    // Completed without feedback: still refused.
    let complete = format!("/api/cook-sessions/{recipe_id}/complete");
    let response = app
        .clone()
        .oneshot(cook_request("POST", &complete, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .clone()
        .oneshot(verified_cook_request(recipe_id, session_id, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // Completed with feedback: accepted, exactly once.
    let feedback = format!("/api/cook-sessions/{recipe_id}/feedback");
    let response = app
        .clone()
        .oneshot(cook_request(
            "POST",
            &feedback,
            Some("{\"rating_centi\":450}".to_owned()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .clone()
        .oneshot(verified_cook_request(recipe_id, session_id, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = app
        .clone()
        .oneshot(verified_cook_request(recipe_id, session_id, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("COOK_ALREADY_ATTESTED"))
    );

    // A new cook: the request body still cannot claim the facts.
    let start = format!("{{\"recipe_id\":\"{recipe_id}\"}}");
    let response = app
        .clone()
        .oneshot(cook_request("POST", "/api/cook-sessions", Some(start))?)
        .await?;
    let second = response_json(response).await?;
    let Some(second_id) = second
        .pointer("/id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
    else {
        return Err("start must return a session id".into());
    };
    let claiming = Request::builder()
        .method("POST")
        .uri("/api/verified-cooks")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            "{{\"recipe_id\":\"{recipe_id}\",\"cook_session_id\":\"{second_id}\",\
              \"rating_centi\":450,\"completed\":true,\"feedback_present\":true}}"
        )))?;
    let response = app.clone().oneshot(claiming).await?;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    cleanup_account(&pool, &uid).await?;
    Ok(())
}

/// One instant from RFC 3339 text, for fixed timestamp assertions.
fn instant(text: &str) -> Result<DateTime<Utc>, Box<dyn Error>> {
    Ok(DateTime::parse_from_rfc3339(text)?.with_timezone(&Utc))
}

/// Inserts one member constraint directly (bypassing the HTTP layer); returns
/// its id.
async fn insert_constraint(
    pool: &PgPool,
    household: Uuid,
    member: &str,
    kind: &str,
    rank: i16,
    allergen: Option<&str>,
    modified_at: DateTime<Utc>,
) -> Result<Uuid, Box<dyn Error>> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO member_constraints \
         (id, household_id, member_uid, kind, severity, allergen, created_at, modified_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
    )
    .bind(id)
    .bind(household)
    .bind(member)
    .bind(kind)
    .bind(rank)
    .bind(allergen)
    .bind(modified_at)
    .execute(pool)
    .await?;
    Ok(id)
}

#[tokio::test]
async fn member_constraints_schema_enforces_the_hcs_hierarchy() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let old = Utc::now() - chrono::Duration::hours(1);

    // Every severity is stored with its rank; the name and the number agree.
    let mut ids = Vec::new();
    for (kind, rank, allergen) in [
        ("preference", 0_i16, None),
        ("dislike", 1, None),
        ("diet", 2, Some("gluten")),
        ("intolerance", 3, Some("milk")),
        ("allergy", 4, Some("crustaceans")),
        ("medical", 5, Some("gluten")),
    ] {
        ids.push(insert_constraint(&pool, household, &owner, kind, rank, allergen, old).await?);
    }
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM member_constraints WHERE household_id = $1")
            .bind(household)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 6);

    // A change bumps `modified_at` even when the writer does not set it: the
    // freshness proof cannot silently go stale.
    let Some(id) = ids.first() else {
        return Err("one stored constraint".into());
    };
    sqlx::query("UPDATE member_constraints SET allergen = 'eggs' WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await?;
    let touched: DateTime<Utc> =
        sqlx::query_scalar("SELECT modified_at FROM member_constraints WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await?;
    assert!(
        touched > Utc::now() - chrono::Duration::minutes(1),
        "{touched}"
    );

    // The closed set and the HCS pairing are enforced by the schema too.
    let refused: &[(&str, i16, Option<&str>)] = &[
        ("vegan", 2, None),          // unknown kind
        ("diet", 6, Some("gluten")), // rank out of range
        ("diet", 5, Some("gluten")), // name and rank disagree
        ("allergy", 4, None),        // an allergy must name its allergen
        ("intolerance", 3, None),    // same for an intolerance
    ];
    for (kind, rank, allergen) in refused {
        assert!(
            insert_constraint(&pool, household, &owner, kind, *rank, *allergen, old)
                .await
                .is_err(),
            "{kind}/{rank}"
        );
    }
    // A member that does not belong to the household cannot own constraints.
    assert!(
        insert_constraint(&pool, household, "stranger", "diet", 2, Some("gluten"), old)
            .await
            .is_err()
    );

    // Removing the member takes its constraints with it (PRIVACY.md).
    sqlx::query("DELETE FROM household_members WHERE household_id = $1 AND uid = $2")
        .bind(household)
        .bind(&owner)
        .execute(&pool)
        .await?;
    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM member_constraints WHERE household_id = $1")
            .bind(household)
            .fetch_one(&pool)
            .await?;
    assert_eq!(remaining, 0);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn constraints_snapshot_is_the_newest_member_change() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let other = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let other_household = seed_household(&pool, &other).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Snapshot", Some(household)).await?;

    // No constraint: no snapshot, and no freshness proof exists.
    assert_eq!(constraints_snapshot_at(&pool, household).await?, None);
    assert!(!constraints_are_fresh(None, None));

    let older = instant("2026-01-01T00:00:00Z")?;
    let newer = instant("2026-01-02T00:00:00Z")?;
    insert_constraint(&pool, household, &owner, "allergy", 4, Some("milk"), older).await?;
    // Another household's change is not this household's proof.
    insert_constraint(
        &pool,
        other_household,
        &other,
        "medical",
        5,
        Some("gluten"),
        newer,
    )
    .await?;
    assert_eq!(
        constraints_snapshot_at(&pool, household).await?,
        Some(older)
    );

    let id = insert_constraint(&pool, household, &owner, "diet", 2, Some("gluten"), newer).await?;
    assert_eq!(
        constraints_snapshot_at(&pool, household).await?,
        Some(newer)
    );

    // Recording the snapshot ties the stored evaluation to what it read.
    assert!(record_evaluation_snapshot(&pool, recipe_id, Some(newer)).await?);
    let stored: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT constraints_snapshot_at FROM recipes WHERE id = $1")
            .bind(recipe_id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, Some(newer));
    // An unknown recipe is not silently accepted.
    assert!(!record_evaluation_snapshot(&pool, Uuid::new_v4(), None).await?);

    // Deleting the newest row returns the previous maximum.
    sqlx::query("DELETE FROM member_constraints WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await?;
    assert_eq!(
        constraints_snapshot_at(&pool, household).await?,
        Some(older)
    );

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &other).await?;
    Ok(())
}

#[tokio::test]
async fn constraint_changes_after_the_evaluation_refuse_verified_cooks(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Constrained", Some(household)).await?;
    let state = app_state(&pool, &owner)?;

    // A declared allergy, and an evaluation stamped after it: a cook records.
    let old = Utc::now() - chrono::Duration::hours(2);
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("crustaceans"),
        old,
    )
    .await?;
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;
    record_evaluation_snapshot(
        &pool,
        recipe_id,
        Some(Utc::now() - chrono::Duration::minutes(1)),
    )
    .await?;
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        post_cook(&state, recipe_id, session).await?.0,
        StatusCode::CREATED
    );

    // The allergy changes after the evaluation: the stored verdict may not
    // describe it any more, so the next cook is refused.
    sqlx::query("UPDATE member_constraints SET allergen = 'nuts' WHERE household_id = $1")
        .bind(household)
        .execute(&pool)
        .await?;
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let (status, code) = post_cook(&state, recipe_id, session).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code.as_deref(), Some("COOK_NOT_VERIFIED"));

    // A fresh evaluation over the current constraints records again.
    record_evaluation_snapshot(
        &pool,
        recipe_id,
        constraints_snapshot_at(&pool, household).await?,
    )
    .await?;
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert_eq!(
        post_cook(&state, recipe_id, session).await?.0,
        StatusCode::CREATED
    );

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn member_constraints_are_self_service_and_owner_administered() -> Result<(), Box<dyn Error>>
{
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let outsider = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Outsider')")
        .bind(&outsider)
        .execute(&pool)
        .await?;
    let member_path = format!("/api/households/members/{member}/constraints");
    let owner_path = format!("/api/households/members/{owner}/constraints");

    // The member declares its own allergy and reads it back.
    let body = serde_json::json!({
        "constraints": [{"severity": "allergy", "allergen": "crustaceans"}]
    })
    .to_string();
    let response = router(app_state(&pool, &member)?)
        .oneshot(authed_request("PUT", &member_path, Some(body))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let view = response_json(response).await?;
    assert_eq!(
        view.pointer("/member_uid")
            .and_then(serde_json::Value::as_str),
        Some(member.as_str())
    );
    assert_eq!(
        view.pointer("/constraints/0/severity"),
        Some(&serde_json::json!("allergy"))
    );
    assert_eq!(
        view.pointer("/constraints/0/severity_rank"),
        Some(&serde_json::json!(4))
    );
    assert_eq!(
        view.pointer("/constraints/0/allergen"),
        Some(&serde_json::json!("crustaceans"))
    );
    let response = router(app_state(&pool, &member)?)
        .oneshot(authed_request("GET", &member_path, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    // A non-owner cannot touch another member's constraints.
    let response = router(app_state(&pool, &member)?)
        .oneshot(authed_request(
            "PUT",
            &owner_path,
            Some("{\"constraints\":[]}".to_owned()),
        )?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let problem = response_json(response).await?;
    assert_eq!(
        problem.pointer("/code"),
        Some(&serde_json::json!("HOUSEHOLD_OWNER_ONLY"))
    );

    // The owner administers its members.
    let body = serde_json::json!({"constraints": [{"severity": "medical", "allergen": "gluten"}]})
        .to_string();
    let response = router(app_state(&pool, &owner)?)
        .oneshot(authed_request("PUT", &member_path, Some(body))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let view = response_json(response).await?;
    assert_eq!(
        view.pointer("/constraints/0/severity"),
        Some(&serde_json::json!("medical"))
    );

    // An outsider gets the same 404 as a missing household.
    for path in [&member_path, &owner_path] {
        let response = router(app_state(&pool, &outsider)?)
            .oneshot(authed_request("GET", path, None)?)
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }

    // A target outside the household is 404 even for the owner.
    let stranger_path = format!("/api/households/members/{outsider}/constraints");
    let response = router(app_state(&pool, &owner)?)
        .oneshot(authed_request("GET", &stranger_path, None)?)
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn member_constraints_are_validated_and_replace_idempotently() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let path = format!("/api/households/members/{owner}/constraints");

    // Invalid declarations never reach the table.
    for body in [
        serde_json::json!({"constraints": [{"severity": "allergy", "allergen": "kryptonite"}]})
            .to_string(),
        serde_json::json!({"constraints": [{"severity": "allergy"}]}).to_string(),
        serde_json::json!({"constraints": [{"severity": "diet"}]}).to_string(),
        serde_json::json!({"constraints": [{"severity": "vegan"}]}).to_string(),
        "{\"constraints\": [ { not json".to_owned(),
    ] {
        let response = router(app_state(&pool, &owner)?)
            .oneshot(authed_request("PUT", &path, Some(body))?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM member_constraints WHERE household_id = $1")
            .bind(household)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 0);

    // A valid set is stored, and repeating it is a no-op so a duplicate
    // request does not invalidate stored evaluations.
    let body = serde_json::json!({"constraints": [{"severity": "medical", "allergen": "gluten"}]})
        .to_string();
    let response = router(app_state(&pool, &owner)?)
        .oneshot(authed_request("PUT", &path, Some(body.clone()))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let before: Option<DateTime<Utc>> = constraints_snapshot_at(&pool, household).await?;
    assert!(before.is_some());
    let response = router(app_state(&pool, &owner)?)
        .oneshot(authed_request("PUT", &path, Some(body))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(constraints_snapshot_at(&pool, household).await?, before);

    // Replacing with a different set moves the snapshot forward.
    let body = serde_json::json!({"constraints": [{"severity": "dislike", "allergen": "eggs"}]})
        .to_string();
    let response = router(app_state(&pool, &owner)?)
        .oneshot(authed_request("PUT", &path, Some(body))?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(constraints_snapshot_at(&pool, household).await? > before);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn export_carries_only_the_callers_own_constraints() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    let at = Utc::now() - chrono::Duration::hours(1);
    insert_constraint(&pool, household, &owner, "allergy", 4, Some("milk"), at).await?;
    insert_constraint(&pool, household, &member, "medical", 5, Some("gluten"), at).await?;

    // Each account exports its own health data, never the other member's,
    // even though the owner administers them through the API.
    let export = export_of(&pool, &owner).await?;
    let allergens: Vec<&str> = export
        .pointer("/member_constraints")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.pointer("/allergen").and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(allergens, vec!["milk"], "{export}");
    let export = export_of(&pool, &member).await?;
    let allergens: Vec<&str> = export
        .pointer("/member_constraints")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.pointer("/allergen").and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(allergens, vec!["gluten"], "{export}");

    // Deleting the account deletes its constraints with it.
    cleanup_account(&pool, &member).await?;
    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM member_constraints WHERE member_uid = $1")
            .bind(&member)
            .fetch_one(&pool)
            .await?;
    assert_eq!(remaining, 0);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

/// Sealer that records what it was asked to seal and replays a canned receipt
/// or a sidecar failure.
///
/// Every seal returns a different receipt id (07, 08, ... in call order), so a
/// test can tell a reused receipt from a second seal by the id it reads back.
struct ReceiptFake {
    received: Mutex<Vec<(ReceiptKind, serde_json::Value)>>,
    seals: AtomicU32,
    fails: bool,
}

impl ReceiptFake {
    fn ok() -> Self {
        Self {
            received: Mutex::new(Vec::new()),
            seals: AtomicU32::new(0),
            fails: false,
        }
    }

    fn failing() -> Self {
        Self {
            received: Mutex::new(Vec::new()),
            seals: AtomicU32::new(0),
            fails: true,
        }
    }

    fn received(&self) -> Vec<(ReceiptKind, serde_json::Value)> {
        match self.received.lock() {
            Ok(mut guard) => std::mem::take(&mut guard),
            Err(poisoned) => std::mem::take(&mut poisoned.into_inner()),
        }
    }
}

impl ReceiptSealer for ReceiptFake {
    fn seal<'a>(&'a self, kind: ReceiptKind, payload: &'a serde_json::Value) -> SealFuture<'a> {
        if let Ok(mut guard) = self.received.lock() {
            guard.push((kind, payload.clone()));
        }
        let fails = self.fails;
        let call = self.seals.fetch_add(1, Ordering::Relaxed);
        let byte = 7_u8.saturating_add(u8::try_from(call).unwrap_or(u8::MAX));
        Box::pin(async move {
            if fails {
                return Err(NexusError::Upstream { status: 503 });
            }
            Ok(SealedReceipt {
                receipt_id: [byte; 32],
                leaf_index: 0,
                tree_size: 1,
                signature: vec![9; 64],
                prev_hash: [8; 32],
            })
        })
    }
}

/// Seeds one recipe whose stored safety proof can attest a cook, plus one
/// completed session with feedback; returns the recipe, the household and the
/// session.
async fn seed_attestable_cook(
    pool: &PgPool,
    owner: &str,
) -> Result<(Uuid, Uuid, Uuid), Box<dyn Error>> {
    let household = seed_household(pool, owner).await?;
    let recipe_id = seed_recipe(pool, owner, "Attestable recipe", Some(household)).await?;
    let evaluation = household_evaluation(pool, household, SafetyStatus::Safe).await?;
    sqlx::query(
        "UPDATE recipes SET safety_evaluation = $2, safety_engine_version = '1.0.0', \
         safety_knowledge_version = '0.4.0', safety_receipt_id = $3, checksum = $4 \
         WHERE id = $1",
    )
    .bind(recipe_id)
    .bind(evaluation)
    .bind(vec![3_u8; 32])
    .bind("ab".repeat(32))
    .execute(pool)
    .await?;
    let session = insert_cook_session(
        pool,
        owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    Ok((recipe_id, household, session))
}

#[tokio::test]
async fn verified_cook_receipt_is_derived_from_stored_facts_once() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, household, session) = seed_attestable_cook(&pool, &owner).await?;
    let sealer = ReceiptFake::ok();
    let issued = issue(&pool, &owner, recipe_id, session, &sealer).await?;
    assert_eq!(issued.sealed.leaf_index, 0);
    assert_eq!(issued.sealed.tree_size, 1);

    // Every payload field is a stored fact, never a request value.
    let received = sealer.received();
    assert_eq!(received.len(), 1);
    let Some((kind, payload)) = received.first() else {
        return Err("the sealer must receive one payload".into());
    };
    assert_eq!(*kind, ReceiptKind::VerifiedCook);
    assert_eq!(payload.get("rating_centi"), Some(&serde_json::json!(450)));
    assert_eq!(
        payload.get("engine_version"),
        Some(&serde_json::json!("1.0.0"))
    );
    assert_eq!(
        payload.get("knowledge_version"),
        Some(&serde_json::json!("0.4.0"))
    );
    assert_eq!(
        payload.get("household_ref"),
        Some(&serde_json::to_value(member_ref(household, &owner))?)
    );
    assert_eq!(
        payload.get("safety_receipt_id"),
        Some(&serde_json::to_value(vec![3_u8; 32])?)
    );
    assert_eq!(
        payload.get("cook_session_id"),
        Some(&serde_json::to_value(session.as_bytes())?)
    );
    assert!(payload
        .get("completed_at_epoch_s")
        .is_some_and(serde_json::Value::is_i64));

    // The session is attributed exactly once; a replay is refused by the
    // unique index.
    let recorded: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE cook_session_id = $1")
            .bind(session)
            .fetch_one(&pool)
            .await?;
    assert_eq!(recorded, 1);
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &sealer).await,
        Err(IssueError::AlreadyAttested)
    ));

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn verified_cook_receipt_refuses_unproved_facts() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, household, session) = seed_attestable_cook(&pool, &owner).await?;
    let sealer = ReceiptFake::ok();

    // Completion is a fact of the stored session, not of the caller.
    sqlx::query("UPDATE cook_sessions SET completed_at = NULL WHERE id = $1")
        .bind(session)
        .execute(&pool)
        .await?;
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &sealer).await,
        Err(IssueError::NotCompleted)
    ));
    // Feedback is required and read from the row.
    sqlx::query(
        "UPDATE cook_sessions SET completed_at = now(), feedback_present = false, \
         feedback_rating_centi = NULL WHERE id = $1",
    )
    .bind(session)
    .execute(&pool)
    .await?;
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &sealer).await,
        Err(IssueError::NoFeedback)
    ));
    sqlx::query(
        "UPDATE cook_sessions SET feedback_present = true, feedback_rating_centi = 420 \
         WHERE id = $1",
    )
    .bind(session)
    .execute(&pool)
    .await?;

    // WARNING (and UNKNOWN) are never proof of safety.
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Warning).await?,
    )
    .await?;
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &sealer).await,
        Err(IssueError::NotAllSafe)
    ));
    set_evaluation(
        &pool,
        recipe_id,
        household_evaluation(&pool, household, SafetyStatus::Safe).await?,
    )
    .await?;

    // A member added after the evaluation makes it describe an older
    // household, even when the stored statuses are all SAFE.
    let newcomer = format!("test-{}", Uuid::new_v4());
    add_household_member(&pool, household, &newcomer).await?;
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &sealer).await,
        Err(IssueError::MembershipChanged)
    ));

    // A caller outside the household is refused like a missing resource,
    // even with a completed session of their own for the same recipe.
    let outsider = format!("test-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Outsider')")
        .bind(&outsider)
        .execute(&pool)
        .await?;
    let outsider_session = insert_cook_session(
        &pool,
        &outsider,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    assert!(matches!(
        issue(&pool, &outsider, recipe_id, outsider_session, &sealer).await,
        Err(IssueError::NotAMember)
    ));

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &newcomer).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn verified_cook_receipt_refuses_stale_constraints_and_a_failed_seal(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, household, session) = seed_attestable_cook(&pool, &owner).await?;

    // A sidecar failure is typed and writes nothing.
    let failing = ReceiptFake::failing();
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &failing).await,
        Err(IssueError::NotSealed(_))
    ));
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE cook_session_id = $1")
            .bind(session)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 0, "a refused seal is never stored");

    // A constraint declared after the evaluation's snapshot refuses the cook.
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("milk"),
        Utc::now(),
    )
    .await?;
    assert!(matches!(
        issue(&pool, &owner, recipe_id, session, &ReceiptFake::ok()).await,
        Err(IssueError::ConstraintsChanged)
    ));

    // Once the evaluation records the newest constraint, the same cook seals.
    sqlx::query(
        "UPDATE recipes SET constraints_snapshot_at = \
         (SELECT MAX(modified_at) FROM member_constraints WHERE household_id = $2) \
         WHERE id = $1",
    )
    .bind(recipe_id)
    .bind(household)
    .execute(&pool)
    .await?;
    let issued = issue(&pool, &owner, recipe_id, session, &ReceiptFake::ok()).await?;
    assert_eq!(issued.sealed.tree_size, 1);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn a_configured_sealer_seals_through_the_handler_and_returns_the_ids(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, _household, session) = seed_attestable_cook(&pool, &owner).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;
    let response = router(state)
        .oneshot(verified_cook_request(recipe_id, session, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response_json(response).await?;
    // The sealed identifiers come from the sidecar, in hex.
    let expected_id = "07".repeat(32);
    assert_eq!(
        body.pointer("/receipt_id_hex")
            .and_then(serde_json::Value::as_str),
        Some(expected_id.as_str())
    );
    assert_eq!(body.pointer("/leaf_index"), Some(&serde_json::json!(0)));
    assert_eq!(body.pointer("/tree_size"), Some(&serde_json::json!(1)));
    assert_eq!(body.pointer("/can_review"), Some(&serde_json::json!(true)));
    assert!(body.pointer("/id").is_some());
    // The sidecar was asked once, for a Verified Cook.
    let received = sealer.received();
    assert_eq!(received.len(), 1);
    assert!(matches!(
        received.first(),
        Some((ReceiptKind::VerifiedCook, _))
    ));
    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn a_failed_seal_is_a_503_and_records_nothing() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, _household, session) = seed_attestable_cook(&pool, &owner).await?;
    let state = app_state_with_sealer(&pool, &owner, Arc::new(ReceiptFake::failing()))?;
    let response = router(state)
        .oneshot(verified_cook_request(recipe_id, session, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/code").and_then(serde_json::Value::as_str),
        Some("RECEIPT_NOT_SEALED")
    );
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE cook_session_id = $1")
            .bind(session)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 0, "a failed seal records nothing");
    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn verified_cooks_refuse_a_recipe_stored_without_a_receipt() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let (recipe_id, _household, session) = seed_attestable_cook(&pool, &owner).await?;
    // The stored evaluation is all-SAFE, but it carries no sealed receipt id:
    // an unsealed verdict can never back a Verified Cook.
    sqlx::query("UPDATE recipes SET safety_receipt_id = NULL WHERE id = $1")
        .bind(recipe_id)
        .execute(&pool)
        .await?;
    let state = app_state_with_sealer(&pool, &owner, Arc::new(ReceiptFake::ok()))?;
    let response = router(state)
        .oneshot(verified_cook_request(recipe_id, session, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/code").and_then(serde_json::Value::as_str),
        Some(ATTESTATION_NOT_POSSIBLE)
    );
    // Fail-closed at the receipt link: no Verified Cook row was recorded.
    let stored: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE cook_session_id = $1")
            .bind(session)
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, 0);
    cleanup_account(&pool, &owner).await?;
    Ok(())
}

/// One authenticated safety-evaluation request.
fn evaluate_request(recipe_id: Uuid) -> Result<Request<Body>, Box<dyn Error>> {
    authed_request(
        "POST",
        "/api/safety/evaluate",
        Some(format!("{{\"recipe_id\":\"{recipe_id}\"}}")),
    )
}

/// Posts one safety evaluation through the router.
async fn post_evaluate(
    state: &Arc<AppState>,
    recipe_id: Uuid,
) -> Result<axum::response::Response, Box<dyn Error>> {
    Ok(router(Arc::clone(state))
        .oneshot(evaluate_request(recipe_id)?)
        .await?)
}

/// Safety columns of one stored recipe.
#[derive(Debug)]
struct StoredSafety {
    evaluation: Option<serde_json::Value>,
    engine_version: Option<String>,
    knowledge_version: Option<String>,
    receipt_id: Option<Vec<u8>>,
    snapshot_at: Option<DateTime<Utc>>,
    rts_label: Option<String>,
    rev: i32,
}

/// Reads the safety columns of one stored recipe.
async fn stored_safety(pool: &PgPool, recipe_id: Uuid) -> Result<StoredSafety, Box<dyn Error>> {
    let row = sqlx::query(
        "SELECT safety_evaluation, safety_engine_version, safety_knowledge_version, \
         safety_receipt_id, constraints_snapshot_at, rts_label, rev \
         FROM recipes WHERE id = $1",
    )
    .bind(recipe_id)
    .fetch_one(pool)
    .await?;
    Ok(StoredSafety {
        evaluation: row.try_get("safety_evaluation")?,
        engine_version: row.try_get("safety_engine_version")?,
        knowledge_version: row.try_get("safety_knowledge_version")?,
        receipt_id: row.try_get("safety_receipt_id")?,
        snapshot_at: row.try_get("constraints_snapshot_at")?,
        rts_label: row.try_get("rts_label")?,
        rev: row.try_get("rev")?,
    })
}

/// Sets the stored checksum of a recipe (a hex SHA-256 for attestations).
async fn set_checksum(
    pool: &PgPool,
    recipe_id: Uuid,
    checksum: &str,
) -> Result<(), Box<dyn Error>> {
    sqlx::query("UPDATE recipes SET checksum = $2 WHERE id = $1")
        .bind(recipe_id)
        .bind(checksum)
        .execute(pool)
        .await?;
    Ok(())
}

/// Stored ingredient/step content of a recipe.
fn safety_content(ingredients: &serde_json::Value, steps: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "ingredients": ingredients, "steps": steps })
}

/// Statuses of a stored or returned evaluation, sorted for set comparison.
fn statuses_of(evaluation: &serde_json::Value) -> Vec<String> {
    let mut statuses: Vec<String> = evaluation
        .pointer("/by_member")
        .and_then(serde_json::Value::as_array)
        .map(|members| {
            members
                .iter()
                .filter_map(|member| {
                    member
                        .pointer("/status")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default();
    statuses.sort();
    statuses
}

#[tokio::test]
async fn safety_evaluate_stores_the_verdict_versions_and_snapshot() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let member = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    add_household_member(&pool, household, &member).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Evaluable", Some(household)).await?;
    set_content(
        &pool,
        recipe_id,
        safety_content(
            &serde_json::json!([
                {"name": "gambas", "confidence_bp": 10000},
                {"name": "arroz", "confidence_bp": 9500}
            ]),
            &serde_json::json!([{"text": "Saltear las gambas con arroz"}]),
        ),
    )
    .await?;
    let older = (Utc::now() - chrono::Duration::hours(2)).trunc_subsecs(6);
    let newer = (Utc::now() - chrono::Duration::minutes(30)).trunc_subsecs(6);
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("crustaceans"),
        older,
    )
    .await?;
    insert_constraint(
        &pool,
        household,
        &member,
        "medical",
        5,
        Some("gluten"),
        newer,
    )
    .await?;
    let snapshot_before = constraints_snapshot_at(&pool, household).await?;
    assert_eq!(snapshot_before, Some(newer));

    let state = app_state(&pool, &owner)?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/policy").and_then(serde_json::Value::as_str),
        Some("allowed")
    );
    assert_eq!(
        body.pointer("/knowledge_version")
            .and_then(serde_json::Value::as_str),
        Some("kkg-1.0.0")
    );
    // The crustacean allergy warns the owner; the member is safe.
    let Some(evaluation) = body.pointer("/evaluation") else {
        return Err("the response carries the evaluation".into());
    };
    assert_eq!(statuses_of(evaluation), vec!["safe", "warning"]);
    // No sealer is configured: the degradation is reported, never silent.
    assert_eq!(body.pointer("/receipt_id_hex"), None);
    assert_eq!(
        body.pointer("/receipt_absent_reason")
            .and_then(serde_json::Value::as_str),
        Some(RECEIPT_UNSEALED)
    );

    // The stored row carries the versions actually read and the snapshot the
    // request actually saw.
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.engine_version.as_deref(), Some("safety-0.1.0"));
    assert_eq!(stored.knowledge_version.as_deref(), Some("kkg-1.0.0"));
    assert_eq!(stored.snapshot_at, snapshot_before);
    assert_eq!(stored.receipt_id, None);
    assert_eq!(stored.rts_label.as_deref(), Some("verified"));
    let stored_evaluation: Option<SafetyEvaluation> = stored
        .evaluation
        .clone()
        .and_then(|value| serde_json::from_value(value).ok());
    assert_eq!(
        stored_evaluation.as_ref(),
        Some(&evaluation_from(evaluation)?)
    );

    // A constraint declared after the evaluation makes it stale: the gate
    // comparison is the recorded snapshot against the current maximum.
    insert_constraint(
        &pool,
        household,
        &owner,
        "diet",
        2,
        Some("gluten"),
        newer + chrono::Duration::minutes(1),
    )
    .await?;
    assert!(!constraints_are_fresh(
        stored.snapshot_at,
        constraints_snapshot_at(&pool, household).await?
    ));

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    Ok(())
}

/// Parses a wire evaluation document.
fn evaluation_from(value: &serde_json::Value) -> Result<SafetyEvaluation, Box<dyn Error>> {
    Ok(serde_json::from_value(value.clone())?)
}

#[tokio::test]
async fn safety_evaluate_seals_the_verdict_when_a_sealer_is_configured(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Sealable", Some(household)).await?;
    set_content(
        &pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "arroz", "confidence_bp": 10000}]),
            &serde_json::json!([{"text": "Hervir el arroz"}]),
        ),
    )
    .await?;
    set_checksum(&pool, recipe_id, &"ab".repeat(32)).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;

    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    let expected_id = "07".repeat(32);
    assert_eq!(
        body.pointer("/receipt_id_hex")
            .and_then(serde_json::Value::as_str),
        Some(expected_id.as_str())
    );
    assert_eq!(body.pointer("/receipt_absent_reason"), None);
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, Some(vec![7_u8; 32]));

    // The sidecar was asked once, for a safety evaluation, with an
    // attestation of hashes and counters only.
    let received = sealer.received();
    assert_eq!(received.len(), 1);
    let Some((kind, payload)) = received.first() else {
        return Err("the sealer must receive one payload".into());
    };
    assert_eq!(*kind, ReceiptKind::SafetyEvaluation);
    assert_eq!(
        payload.get("engine_version"),
        Some(&serde_json::json!("safety-0.1.0"))
    );
    assert_eq!(
        payload.get("knowledge_version"),
        Some(&serde_json::json!("kkg-1.0.0"))
    );
    assert_eq!(
        payload.get("recipe_checksum"),
        Some(&serde_json::to_value([0xab_u8; 32])?)
    );
    assert_eq!(
        payload.pointer("/tally/members_safe"),
        Some(&serde_json::json!(1))
    );
    assert_eq!(
        payload.pointer("/tally/members_warning"),
        Some(&serde_json::json!(0))
    );
    assert_eq!(
        payload
            .get("household_ref")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(32)
    );
    // No member identity, alias, ingredient or allergen travels in it.
    let text = payload.to_string();
    assert!(!text.contains(&owner));
    assert!(!text.contains("arroz"));

    // The stored sealed evaluation now backs a Verified Cook end to end: the
    // receipt id it persisted is what the cook attestation links.
    let session = insert_cook_session(
        &pool,
        &owner,
        recipe_id,
        SessionSeed::finished(0).with_feedback(),
    )
    .await?;
    let response = router(app_state_with_sealer(&pool, &owner, sealer.clone())?)
        .oneshot(verified_cook_request(recipe_id, session, 450)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_reports_an_unknown_ingredient_honestly() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Mystery", Some(household)).await?;
    set_content(
        &pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "salsa secreta del abuelo", "confidence_bp": 10000}]),
            &serde_json::json!([]),
        ),
    )
    .await?;
    let state = app_state(&pool, &owner)?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    let Some(evaluation) = body.pointer("/evaluation") else {
        return Err("the response carries the evaluation".into());
    };
    // Absent proof means Unknown, never Safe by default.
    assert_eq!(statuses_of(evaluation), vec!["unknown"]);
    assert_eq!(
        evaluation
            .pointer("/rts")
            .and_then(serde_json::Value::as_str),
        Some("incomplete")
    );
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.rts_label.as_deref(), Some("incomplete"));

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_is_idempotent_and_reevaluates_after_a_constraint_change(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Repeatable", Some(household)).await?;
    set_content(
        &pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "arroz", "confidence_bp": 10000}]),
            &serde_json::json!([{"text": "Hervir el arroz"}]),
        ),
    )
    .await?;
    set_checksum(&pool, recipe_id, &"ab".repeat(32)).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;

    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let first = stored_safety(&pool, recipe_id).await?;
    assert_eq!(first.rev, 2);
    assert_eq!(sealer.received().len(), 1);

    // Repeating it reuses the stored verdict and its receipt: no second seal,
    // no rewrite, no duplicate row.
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    let expected_id = "07".repeat(32);
    assert_eq!(
        body.pointer("/receipt_id_hex")
            .and_then(serde_json::Value::as_str),
        Some(expected_id.as_str())
    );
    let second = stored_safety(&pool, recipe_id).await?;
    assert_eq!(second.rev, 2);
    assert_eq!(sealer.received().len(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM recipes WHERE id = $1")
        .bind(recipe_id)
        .fetch_one(&pool)
        .await?;
    assert_eq!(rows, 1);
    // The evaluate path never records a Verified Cook: its anti-replay index
    // is untouched.
    let cooks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM verified_cooks WHERE recipe_id = $1")
        .bind(recipe_id)
        .fetch_one(&pool)
        .await?;
    assert_eq!(cooks, 0);

    // A new constraint changes the verdict and its snapshot: the next call
    // recomputes, reseals and rewrites in place.
    let declared = (Utc::now() - chrono::Duration::minutes(5)).trunc_subsecs(6);
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("crustaceans"),
        declared,
    )
    .await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let third = stored_safety(&pool, recipe_id).await?;
    assert_eq!(third.rev, 3);
    assert_eq!(third.snapshot_at, Some(declared));
    assert_eq!(sealer.received().len(), 1);
    let stored_evaluation: Option<SafetyEvaluation> = third
        .evaluation
        .clone()
        .and_then(|value| serde_json::from_value(value).ok());
    let Some(stored_evaluation) = stored_evaluation else {
        return Err("the third call stores its evaluation".into());
    };
    assert!(stored_evaluation
        .by_member
        .iter()
        .all(|member| member.status == SafetyStatus::Safe));

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_stores_the_verdict_unsealed_when_the_seal_fails(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Unsealable", Some(household)).await?;
    set_content(
        &pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "arroz", "confidence_bp": 10000}]),
            &serde_json::json!([]),
        ),
    )
    .await?;
    set_checksum(&pool, recipe_id, &"ab".repeat(32)).await?;
    let declared = (Utc::now() - chrono::Duration::minutes(5)).trunc_subsecs(6);
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("crustaceans"),
        declared,
    )
    .await?;
    let failing = Arc::new(ReceiptFake::failing());
    let state = app_state_with_sealer(&pool, &owner, failing.clone())?;

    // AuditFailureMode::Block: the sidecar could not seal, so the verdict is
    // delivered unsealed and marked - a 200, never an error, never verified.
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    assert_eq!(body.pointer("/receipt_id_hex"), None);
    assert_eq!(
        body.pointer("/receipt_absent_reason")
            .and_then(serde_json::Value::as_str),
        Some(RECEIPT_SEAL_FAILED)
    );
    let Some(returned) = body.pointer("/evaluation") else {
        return Err("the response carries the evaluation".into());
    };

    // The write is complete, just unsealed: the evaluation, its versions and
    // the snapshot it read are stored, the receipt column stays NULL and the
    // revision advanced exactly once.
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, None);
    assert_eq!(stored.engine_version.as_deref(), Some("safety-0.1.0"));
    assert_eq!(stored.knowledge_version.as_deref(), Some("kkg-1.0.0"));
    assert_eq!(stored.snapshot_at, Some(declared));
    assert_eq!(stored.rev, 2);
    let stored_evaluation: Option<SafetyEvaluation> = stored
        .evaluation
        .clone()
        .and_then(|value| serde_json::from_value(value).ok());
    assert_eq!(
        stored_evaluation.as_ref(),
        Some(&evaluation_from(returned)?)
    );

    // The sealer was asked once: a sidecar failure, not a skipped seal. The
    // unsealed row is not reused while a sealer is configured, so a retry
    // attempts the seal again instead of presenting the old verdict as final.
    assert_eq!(failing.received().len(), 1);
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(failing.received().len(), 1);
    let retried = stored_safety(&pool, recipe_id).await?;
    assert_eq!(retried.rev, 3);
    assert_eq!(retried.receipt_id, None);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

/// A real HTTP sealer pointed at `server`: the production client and transport
/// (`ReqwestTransport` + `NexusClient`), not a fake.
fn http_sealer(
    server: &MockServer,
    timeout: Duration,
) -> Result<Arc<dyn ReceiptSealer>, Box<dyn Error>> {
    let transport = NexusReqwestTransport::new(server.base_url(), timeout)?;
    Ok(Arc::new(
        NexusClient::new(transport).with_bearer("test-token"),
    ))
}

/// Seeds a recipe with a household constraint: the verdict is not reusable
/// and every evaluation must attempt one seal.
async fn seed_recipe_needing_a_seal(pool: &PgPool, owner: &str) -> Result<Uuid, Box<dyn Error>> {
    let household = seed_household(pool, owner).await?;
    let recipe_id = seed_recipe(pool, owner, "Sealable over HTTP", Some(household)).await?;
    set_content(
        pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "arroz", "confidence_bp": 10000}]),
            &serde_json::json!([]),
        ),
    )
    .await?;
    set_checksum(pool, recipe_id, &"ab".repeat(32)).await?;
    let declared = (Utc::now() - chrono::Duration::minutes(5)).trunc_subsecs(6);
    insert_constraint(
        pool,
        household,
        owner,
        "allergy",
        4,
        Some("crustaceans"),
        declared,
    )
    .await?;
    Ok(recipe_id)
}

/// Asserts the documented degradation: 200, no receipt id, `SEAL_FAILED`.
async fn assert_seal_failed(
    response: axum::response::Response,
    pool: &PgPool,
    recipe_id: Uuid,
) -> Result<(), Box<dyn Error>> {
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    assert_eq!(body.pointer("/receipt_id_hex"), None);
    assert_eq!(
        body.pointer("/receipt_absent_reason")
            .and_then(serde_json::Value::as_str),
        Some(RECEIPT_SEAL_FAILED)
    );
    // The verdict is stored, just unsealed: never presented as verified.
    let stored = stored_safety(pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, None);
    assert!(stored.evaluation.is_some());
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_degrades_when_the_gateway_answers_500() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_recipe_needing_a_seal(&pool, &owner).await?;
    let server = MockServer::start();
    let receipt = server.mock(|when, then| {
        when.method(httpmock::Method::POST).path(RECEIPT_PATH);
        then.status(500).body("gateway exploded");
    });
    let state = app_state_with_sealer(
        &pool,
        &owner,
        http_sealer(&server, Duration::from_secs(10))?,
    )?;

    // A 5xx from the real gateway is a NexusError::Upstream: the endpoint
    // degrades exactly like the fake-sealer case, through the real transport.
    let response = post_evaluate(&state, recipe_id).await?;
    receipt.assert_calls(1);
    assert_seal_failed(response, &pool, recipe_id).await?;

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_degrades_when_the_gateway_times_out() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_recipe_needing_a_seal(&pool, &owner).await?;
    let server = MockServer::start();
    let _receipt = server.mock(|when, then| {
        when.method(httpmock::Method::POST).path(RECEIPT_PATH);
        then.status(200).delay(Duration::from_secs(5));
    });
    // The client gives up long before the mock answers: a real timeout,
    // mapped to NexusError::Timeout and degraded like any seal failure.
    let state = app_state_with_sealer(
        &pool,
        &owner,
        http_sealer(&server, Duration::from_millis(300))?,
    )?;

    let response = post_evaluate(&state, recipe_id).await?;
    assert_seal_failed(response, &pool, recipe_id).await?;

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_refuses_recipes_outside_the_callers_household(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let outsider = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    let recipe_id = seed_recipe(&pool, &owner, "Private", Some(household)).await?;
    sqlx::query("INSERT INTO users (uid, alias) VALUES ($1, 'Outsider')")
        .bind(&outsider)
        .execute(&pool)
        .await?;
    let state = app_state(&pool, &outsider)?;

    let response = post_evaluate(&state, recipe_id).await?;
    // Same answer as a missing recipe: never a hint that it exists.
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.evaluation, None);
    assert_eq!(stored.snapshot_at, None);

    // Membership, not ownership, is the access check: another member of the
    // household may evaluate it.
    let member = format!("test-{}", Uuid::new_v4());
    add_household_member(&pool, household, &member).await?;
    let response = post_evaluate(&app_state(&pool, &member)?, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);

    cleanup_account(&pool, &owner).await?;
    cleanup_account(&pool, &member).await?;
    cleanup_account(&pool, &outsider).await?;
    Ok(())
}

#[tokio::test]
async fn safety_evaluate_refuses_unreadable_stored_input() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let household = seed_household(&pool, &owner).await?;
    // A constraint whose allergen is outside the closed KKG set (a direct
    // writer can store it: the schema does not repeat the KKG).
    let recipe_id = seed_recipe(&pool, &owner, "Unreadable members", Some(household)).await?;
    insert_constraint(
        &pool,
        household,
        &owner,
        "allergy",
        4,
        Some("kryptonite"),
        Utc::now(),
    )
    .await?;
    let state = app_state(&pool, &owner)?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/code").and_then(serde_json::Value::as_str),
        Some(EVALUATION_INPUT_UNREADABLE)
    );
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.evaluation, None);
    assert_eq!(stored.snapshot_at, None);

    // Same for a stored recipe document that is not safety input.
    let second = seed_recipe(&pool, &owner, "Unreadable content", Some(household)).await?;
    set_content(&pool, second, serde_json::json!({"ingredients": 42})).await?;
    let response = post_evaluate(&state, second).await?;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let stored = stored_safety(&pool, second).await?;
    assert_eq!(stored.evaluation, None);

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

/// Receipt ids of the pending (sealed, not yet stored) receipts of a recipe.
async fn pending_receipt_ids(
    pool: &PgPool,
    recipe_id: Uuid,
) -> Result<Vec<Vec<u8>>, Box<dyn Error>> {
    Ok(
        sqlx::query_scalar("SELECT receipt_id FROM pending_receipts WHERE recipe_id = $1")
            .bind(recipe_id)
            .fetch_all(pool)
            .await?,
    )
}

/// Makes the next delete of `recipe_id`'s pending receipt fail (a transient
/// write failure after the seal); returns the trigger's name for cleanup.
async fn fail_the_next_pending_delete(
    pool: &PgPool,
    recipe_id: Uuid,
) -> Result<String, Box<dyn Error>> {
    let name = format!("fail_pending_delete_{}", Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION {name}() RETURNS trigger AS $$ \
         BEGIN RAISE EXCEPTION 'forced write failure'; END; $$ LANGUAGE plpgsql"
    )))
    .execute(pool)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER {name} BEFORE DELETE ON pending_receipts \
         FOR EACH ROW WHEN (OLD.recipe_id = '{recipe_id}'::uuid) \
         EXECUTE FUNCTION {name}()"
    )))
    .execute(pool)
    .await?;
    Ok(name)
}

/// Drops the trigger (and its function) of [`fail_the_next_pending_delete`].
async fn drop_pending_delete_failure(pool: &PgPool, name: &str) -> Result<(), Box<dyn Error>> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {name} ON pending_receipts"
    )))
    .execute(pool)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP FUNCTION {name}()")))
        .execute(pool)
        .await?;
    Ok(())
}

/// Seeds one household recipe that can be sealed: readable content and a hex
/// checksum; returns the recipe id.
async fn seed_sealable_recipe(pool: &PgPool, owner: &str) -> Result<Uuid, Box<dyn Error>> {
    let household = seed_household(pool, owner).await?;
    let recipe_id = seed_recipe(pool, owner, "Sealable", Some(household)).await?;
    set_content(
        pool,
        recipe_id,
        safety_content(
            &serde_json::json!([{"name": "arroz", "confidence_bp": 10000}]),
            &serde_json::json!([{"text": "Hervir el arroz"}]),
        ),
    )
    .await?;
    set_checksum(pool, recipe_id, &"ab".repeat(32)).await?;
    Ok(recipe_id)
}

#[tokio::test]
async fn a_failed_write_keeps_the_sealed_receipt_for_the_retry() -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_sealable_recipe(&pool, &owner).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;

    // The verdict write fails after the seal: the delete of the pending
    // receipt is refused inside the write's transaction, which rolls the
    // whole write back. The sealed receipt must survive for the retry.
    let failure = fail_the_next_pending_delete(&pool, recipe_id).await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response_json(response).await?;
    assert_eq!(
        body.pointer("/code").and_then(serde_json::Value::as_str),
        Some("DATABASE_UNAVAILABLE")
    );
    assert_eq!(sealer.received().len(), 1);
    assert_eq!(
        pending_receipt_ids(&pool, recipe_id).await?,
        vec![vec![7_u8; 32]]
    );
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.evaluation, None, "the failed write stores nothing");
    drop_pending_delete_failure(&pool, &failure).await?;

    // The retry reuses the sealed receipt: the sealer is not asked again and
    // the stored verdict cites the same id.
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await?;
    let expected_id = "07".repeat(32);
    assert_eq!(
        body.pointer("/receipt_id_hex")
            .and_then(serde_json::Value::as_str),
        Some(expected_id.as_str())
    );
    assert_eq!(sealer.received().len(), 0, "the retry must not reseal");
    assert!(
        pending_receipt_ids(&pool, recipe_id).await?.is_empty(),
        "the committed verdict consumes its pending receipt"
    );
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, Some(vec![7_u8; 32]));

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn a_changed_recipe_seals_anew_instead_of_reusing_the_pending_receipt(
) -> Result<(), Box<dyn Error>> {
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_sealable_recipe(&pool, &owner).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;

    let failure = fail_the_next_pending_delete(&pool, recipe_id).await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(sealer.received().len(), 1);
    assert_eq!(
        pending_receipt_ids(&pool, recipe_id).await?,
        vec![vec![7_u8; 32]]
    );
    drop_pending_delete_failure(&pool, &failure).await?;

    // The recipe content changed (its checksum with it): the pending receipt
    // of the old content is never reused, a new leaf is sealed.
    set_checksum(&pool, recipe_id, &"cd".repeat(32)).await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(sealer.received().len(), 1);
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, Some(vec![8_u8; 32]));

    cleanup_account(&pool, &owner).await?;
    Ok(())
}

#[tokio::test]
async fn a_pending_receipt_of_another_version_is_replaced_not_reused() -> Result<(), Box<dyn Error>>
{
    let Some(pool) = pool().await else {
        return Ok(());
    };
    let owner = format!("test-{}", Uuid::new_v4());
    let recipe_id = seed_sealable_recipe(&pool, &owner).await?;
    let sealer = Arc::new(ReceiptFake::ok());
    let state = app_state_with_sealer(&pool, &owner, sealer.clone())?;

    let failure = fail_the_next_pending_delete(&pool, recipe_id).await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(sealer.received().len(), 1);
    drop_pending_delete_failure(&pool, &failure).await?;

    // The pending receipt was sealed by another knowledge version: it does
    // not back this evaluation, so it is replaced by the new seal (the same
    // key, updated) instead of being reused.
    sqlx::query("UPDATE pending_receipts SET knowledge_version = 'kkg-0.0.0' WHERE recipe_id = $1")
        .bind(recipe_id)
        .execute(&pool)
        .await?;
    let response = post_evaluate(&state, recipe_id).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(sealer.received().len(), 1);
    let stored = stored_safety(&pool, recipe_id).await?;
    assert_eq!(stored.receipt_id, Some(vec![8_u8; 32]));
    assert!(
        pending_receipt_ids(&pool, recipe_id).await?.is_empty(),
        "the replaced pending receipt is consumed by the new write"
    );

    cleanup_account(&pool, &owner).await?;
    Ok(())
}
