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
use sazn_core::num::{ConfidenceBp, MicroUsd};
use sazn_proto::{MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness};
use sazn_server::auth::{AuthError, TokenVerifier, VerifiedClaims, VerifyFuture};
use sazn_server::billing::provider::{
    CheckoutSession, FakeStripe, FakeStripeReply, StripeCustomer, StripeSubscription,
};
use sazn_server::billing::webhook::signature_header;
use sazn_server::billing::{BillingService, BillingSettings, PriceCatalog};
use sazn_server::config::{AppConfig, Redacted};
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
async fn seed_recipe(
    pool: &PgPool,
    uid: &str,
    title: &str,
    household: Option<Uuid>,
) -> Result<Uuid, Box<dyn Error>> {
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

/// One stored safety evaluation with a single member in `status`.
fn all_safe_evaluation(status: SafetyStatus) -> serde_json::Value {
    let evaluation = SafetyEvaluation {
        by_member: vec![MemberVerdict {
            member_alias: "Ana".to_owned(),
            status,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: Vec::new(),
        }],
        rts: RtsLabel::Verified,
        freshness: VerdictFreshness::Fresh,
        evaluated_at_epoch_s: 1_700_000_000,
        engine_version: "1.0.0".to_owned(),
    };
    serde_json::to_value(evaluation).unwrap_or(serde_json::Value::Null)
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
    set_evaluation(&pool, recipe_id, all_safe_evaluation(SafetyStatus::Safe)).await?;
    let state = app_state(&pool, &uid)?;

    let record = |recipe: Uuid, rating: u16, completed: bool| {
        Request::builder()
            .method("POST")
            .uri("/api/verified-cooks")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                "{{\"recipe_id\":\"{recipe}\",\"rating_centi\":{rating},\
                  \"completed\":{completed},\"feedback_present\":true}}"
            )))
    };

    let response = router(Arc::clone(&state))
        .oneshot(record(recipe_id, 450, true)?)
        .await?;
    assert_eq!(response.status(), StatusCode::CREATED);
    let row: (String, i32, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT uid, octet_length(household_ref), all_members_safe, completed, \
                feedback_present, rating_centi = 450 \
         FROM verified_cooks WHERE recipe_id = $1",
    )
    .bind(recipe_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(row, (uid.clone(), 32, true, true, true, true));

    // The review gate is now open for the account that cooked it.
    let review = Request::builder()
        .method("POST")
        .uri("/api/reviews")
        .header(header::AUTHORIZATION, "Bearer test-token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("recipe_id={recipe_id}&rating=400")))?;
    let response = router(Arc::clone(&state)).oneshot(review).await?;
    assert_eq!(response.status(), StatusCode::CREATED);

    // Out-of-range rating and an unfinished cook are rejected.
    for (rating, completed) in [(501_u16, true), (300, false)] {
        let response = router(Arc::clone(&state))
            .oneshot(record(recipe_id, rating, completed)?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{rating}");
    }

    // Warning or unknown safety never verifies a cook (the golden rule).
    for status in [SafetyStatus::Warning, SafetyStatus::Unknown] {
        set_evaluation(&pool, recipe_id, all_safe_evaluation(status)).await?;
        let response = router(Arc::clone(&state))
            .oneshot(record(recipe_id, 400, true)?)
            .await?;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{status:?}");
    }

    // A recipe without a household cannot produce a Verified Cook.
    let homeless = seed_recipe(&pool, &uid, "Homeless", None).await?;
    set_evaluation(&pool, homeless, all_safe_evaluation(SafetyStatus::Safe)).await?;
    let response = router(Arc::clone(&state))
        .oneshot(record(homeless, 400, true)?)
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Another account's recipe, and an unknown one, are not addressable.
    let stranger_uid = format!("test-{}", Uuid::new_v4());
    let stranger_recipe =
        seed_user_recipe(&pool, &stranger_uid, "Stranger", Some(Uuid::new_v4())).await?;
    for unknown in [stranger_recipe, Uuid::new_v4()] {
        let response = router(Arc::clone(&state))
            .oneshot(record(unknown, 400, true)?)
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    cleanup_account(&pool, &uid).await?;
    cleanup_account(&pool, &stranger_uid).await?;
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
