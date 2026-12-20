//! Postgres persistence for Stripe customers, subscriptions and processed
//! webhook events.
//!
//! Every write takes a caller-owned connection so a webhook can record its
//! event id and apply the state change in one transaction: either both land
//! or Stripe retries the delivery. Amounts are never stored here: entitlement
//! derives from the resolved price id, never from a payload amount.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Row};

use crate::billing::provider::StripeSubscription;
use crate::billing::{effective_entitlement, PriceCatalog, SubscriptionRow, SubscriptionState};
use crate::policy::Plan;

/// Customer id linked to `uid`, if any.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn customer_for_uid(
    conn: &mut PgConnection,
    uid: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query("SELECT customer_id FROM stripe_customers WHERE uid = $1")
        .bind(uid)
        .fetch_optional(&mut *conn)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(row.try_get("customer_id")?)),
    }
}

/// Account linked to `customer_id`, if any.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn uid_for_customer(
    conn: &mut PgConnection,
    customer_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query("SELECT uid FROM stripe_customers WHERE customer_id = $1")
        .bind(customer_id)
        .fetch_optional(&mut *conn)
        .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(row.try_get("uid")?)),
    }
}

/// Links `customer_id` to `uid`. The first link wins: a later event can never
/// re-point an existing customer at another account, and an unknown account
/// is ignored instead of violating the foreign key (which would make Stripe
/// retry a delivery forever).
///
/// Returns `true` when the link was stored.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn link_customer(
    conn: &mut PgConnection,
    uid: &str,
    customer_id: &str,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO stripe_customers (uid, customer_id) \
         SELECT $1, $2 WHERE EXISTS (SELECT 1 FROM users WHERE uid = $1) \
         ON CONFLICT DO NOTHING",
    )
    .bind(uid)
    .bind(customer_id)
    .execute(&mut *conn)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Records a webhook event id. Returns `true` when it is the first delivery
/// and `false` on a replay.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn record_event(
    conn: &mut PgConnection,
    event_id: &str,
    event_type: &str,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO stripe_webhook_events (event_id, event_type) VALUES ($1, $2) \
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(event_id)
    .bind(event_type)
    .execute(&mut *conn)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Whether `event_id` was already recorded. Fast path only: the unique
/// constraint on insert remains the authority.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn event_seen(conn: &mut PgConnection, event_id: &str) -> Result<bool, sqlx::Error> {
    let row = sqlx::query("SELECT 1 FROM stripe_webhook_events WHERE event_id = $1")
        .bind(event_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.is_some())
}

/// Inserts or refreshes one subscription row for `uid`.
///
/// The raw Stripe status is kept next to the normalized state for audit; the
/// price id is the only thing entitlement ever reads.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn upsert_subscription(
    conn: &mut PgConnection,
    uid: &str,
    subscription: &StripeSubscription,
) -> Result<(), sqlx::Error> {
    let state = SubscriptionState::from_stripe_status(&subscription.status);
    let price_id = subscription.price_id();
    let period_end = subscription
        .period_end_epoch_s()
        .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0));
    sqlx::query(
        "INSERT INTO stripe_subscriptions \
         (subscription_id, uid, customer_id, state, stripe_status, price_id, \
          current_period_end, cancel_at_period_end, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now()) \
         ON CONFLICT (subscription_id) DO UPDATE SET \
         uid = EXCLUDED.uid, customer_id = EXCLUDED.customer_id, state = EXCLUDED.state, \
         stripe_status = EXCLUDED.stripe_status, price_id = EXCLUDED.price_id, \
         current_period_end = EXCLUDED.current_period_end, \
         cancel_at_period_end = EXCLUDED.cancel_at_period_end, updated_at = now()",
    )
    .bind(&subscription.id)
    .bind(uid)
    .bind(&subscription.customer)
    .bind(state.as_str())
    .bind(&subscription.status)
    .bind(price_id)
    .bind(period_end)
    .bind(subscription.cancel_at_period_end)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Every stored subscription of `uid`.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails or a row is unreadable.
pub async fn load_subscriptions(
    conn: &mut PgConnection,
    uid: &str,
) -> Result<Vec<SubscriptionRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT state, price_id, \
         EXTRACT(EPOCH FROM current_period_end)::bigint AS period_end_epoch_s \
         FROM stripe_subscriptions WHERE uid = $1 ORDER BY subscription_id",
    )
    .bind(uid)
    .fetch_all(&mut *conn)
    .await?;
    let mut subscriptions = Vec::with_capacity(rows.len());
    for row in rows {
        let raw_state: String = row.try_get("state")?;
        subscriptions.push(SubscriptionRow {
            state: SubscriptionState::parse(&raw_state).unwrap_or(SubscriptionState::None),
            price_id: row.try_get("price_id")?,
            current_period_end_epoch_s: row.try_get("period_end_epoch_s")?,
        });
    }
    Ok(subscriptions)
}

/// Recomputes `users.entitlement_plan` (and its renewal instant) from the
/// stored subscriptions and returns the resulting plan.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn apply_entitlement(
    conn: &mut PgConnection,
    uid: &str,
    catalog: &PriceCatalog,
) -> Result<Plan, sqlx::Error> {
    let rows = load_subscriptions(&mut *conn, uid).await?;
    let (plan, expires_at_epoch_s) = effective_entitlement(&rows, catalog);
    let expires_at =
        expires_at_epoch_s.and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0));
    sqlx::query(
        "UPDATE users SET entitlement_plan = $2, entitlement_expires_at = $3 WHERE uid = $1",
    )
    .bind(uid)
    .bind(plan.as_str())
    .bind(expires_at)
    .execute(&mut *conn)
    .await?;
    Ok(plan)
}
