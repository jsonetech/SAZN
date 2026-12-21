//! Account data export and deletion: the rights PRIVACY.md promises
//! ("Derechos": complete export and account deletion, R13).
//!
//! Both operations are scoped to the authenticated subject: every statement
//! binds the caller's own `uid` and no `uid` is ever read from the request, so
//! one account can never address another's data.
//!
//! Deletion policy (PRIVACY.md is silent about legal retention, so the safest
//! reading is implemented):
//!
//! - Account profile, recipes, the account's verified cooks and cook
//!   sessions, the caller's shopping items and their reviews are
//!   hard-deleted. Recipes are deleted explicitly (their owner foreign key
//!   does not cascade); verified cooks cascade from the account row and from
//!   the recipe row, cook sessions cascade from the account row and the
//!   recipe row, and reviews cascade from the account row.
//! - Household membership is resolved before the account row goes: an owned
//!   household passes to its earliest remaining member, or is deleted when
//!   nobody is left in it, and a member simply leaves. Erasure is never
//!   refused for household reasons (see [`crate::households`]).
//! - The AI credit ledger is an accounting record. It is kept, but its rows
//!   are re-attributed to a fresh random tombstone identity, so the amounts
//!   survive for legal retention while the link to the person does not.
//! - Deletion is idempotent: a second call reports `deleted: false` and
//!   changes nothing.

use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::credits::{self, LedgerQueryError};
use crate::error::AppError;

/// Version of the export document. Bump it when a field is removed or its
/// meaning changes; clients must tolerate unknown fields.
pub const EXPORT_SCHEMA_VERSION: u32 = 1;

/// Static explanation of what the export does and does not contain.
pub const EXPORT_NOTES: [&str; 2] = [
    "Import requests are processed without persistence: no import history is stored.",
    "AI credit usage is summarized; accounting ledger rows are retained pseudonymized after account deletion.",
];

/// Everything personal the account owns, in one machine-readable document.
#[derive(Debug, Clone, Serialize)]
pub struct DataExport {
    /// Export format version.
    pub schema_version: u32,
    /// When the export was produced, seconds since the Unix epoch.
    pub generated_at_epoch_s: i64,
    /// The account profile itself.
    pub account: AccountProfile,
    /// Household membership of the account, with the members it owns.
    pub households: Vec<HouseholdRecord>,
    /// Constraints the account declared for itself (allergies, diets, ...).
    ///
    /// Only the caller's own rows: another member's constraints are their
    /// health data (PRIVACY.md), not this account's export.
    pub member_constraints: Vec<MemberConstraintRecord>,
    /// Every recipe owned by the account, including soft-deleted ones.
    pub recipes: Vec<RecipeRecord>,
    /// Cooks the account made or that happened on its recipes.
    pub verified_cooks: Vec<VerifiedCookRecord>,
    /// Cook Mode sessions the account persisted on the server.
    pub cook_sessions: Vec<CookSessionRecord>,
    /// Shopping items the account added, including soft-deleted ones.
    pub shopping_items: Vec<ShoppingItemRecord>,
    /// Reviews the account published.
    pub reviews: Vec<ReviewRecord>,
    /// Stripe billing records linked to the account.
    pub billing: BillingRecord,
    /// Integer usage summary derived from the credit ledger.
    pub usage: UsageSummary,
    /// What is intentionally absent, in English API text.
    pub notes: Vec<&'static str>,
}

/// The account profile row.
#[derive(Debug, Clone, Serialize)]
pub struct AccountProfile {
    /// OIDC subject: the account's own identifier.
    pub uid: String,
    /// Display alias.
    pub alias: String,
    /// Preferred locale.
    pub locale: String,
    /// Entitlement plan name.
    pub entitlement_plan: String,
    /// Plan expiry, when set.
    pub entitlement_expires_at_epoch_s: Option<i64>,
    /// Account creation instant.
    pub created_at_epoch_s: i64,
}

/// One household the account belongs to.
#[derive(Debug, Clone, Serialize)]
pub struct HouseholdRecord {
    /// Household UUID.
    pub id: String,
    /// The account's role in it (`owner` or `member`).
    pub role: String,
    /// When the account joined, seconds since the Unix epoch.
    pub joined_at_epoch_s: i64,
    /// Members of the household, listed only for a household the account
    /// owns: an owner administers them, while a member's export does not
    /// carry other people's identities.
    pub members: Vec<HouseholdMemberRecord>,
}

/// One member of an owned household.
#[derive(Debug, Clone, Serialize)]
pub struct HouseholdMemberRecord {
    /// Account identifier (OIDC subject).
    pub uid: String,
    /// `owner` or `member`.
    pub role: String,
    /// When the account joined, seconds since the Unix epoch.
    pub joined_at_epoch_s: i64,
}

/// One constraint the account declared for itself.
///
/// Health data (special category, PRIVACY.md): exported to its owner only.
#[derive(Debug, Clone, Serialize)]
pub struct MemberConstraintRecord {
    /// Row UUID.
    pub id: String,
    /// Household the member belongs to.
    pub household_id: String,
    /// HCS severity code (`preference` .. `medical`).
    pub severity: String,
    /// Allergen code, when one is named.
    pub allergen: Option<String>,
    /// When it was declared, seconds since the Unix epoch.
    pub created_at_epoch_s: i64,
    /// When it last changed, seconds since the Unix epoch.
    pub modified_at_epoch_s: i64,
}

/// One recipe owned by the account.
#[derive(Debug, Clone, Serialize)]
pub struct RecipeRecord {
    /// Recipe UUID.
    pub id: String,
    /// Household the recipe is shared with, when set.
    pub household_id: Option<String>,
    /// Title.
    pub title: String,
    /// Full stored recipe body.
    pub content: Value,
    /// Content checksum.
    pub checksum: String,
    /// Last stored safety evaluation.
    pub safety_evaluation: Option<Value>,
    /// When safety was last evaluated.
    pub safety_evaluated_at_epoch_s: Option<i64>,
    /// Engine version that produced the evaluation.
    pub safety_engine_version: Option<String>,
    /// Knowledge version that produced the evaluation.
    pub safety_knowledge_version: Option<String>,
    /// Trust label of the data.
    pub rts_label: Option<String>,
    /// `private` or the sharing level.
    pub visibility: String,
    /// Verified cooks of this recipe.
    pub cook_count: i32,
    /// Last cook instant.
    pub last_cooked_at_epoch_s: Option<i64>,
    /// Soft-deletion instant (trash), if any.
    pub deleted_at_epoch_s: Option<i64>,
    /// Revision counter.
    pub rev: i32,
    /// Creation instant.
    pub created_at_epoch_s: i64,
    /// Last update instant.
    pub updated_at_epoch_s: i64,
}

/// One verified cook of one of the account's recipes.
#[derive(Debug, Clone, Serialize)]
pub struct VerifiedCookRecord {
    /// Cook UUID.
    pub id: String,
    /// Recipe it belongs to.
    pub recipe_id: String,
    /// Pseudonymous household reference, hex encoded.
    pub household_ref_hex: String,
    /// Whether every household member was safe.
    pub all_members_safe: bool,
    /// Post-cook rating in centi-stars.
    pub rating_centi: i16,
    /// Whether the cook finished.
    pub completed: bool,
    /// Whether the household left feedback.
    pub feedback_present: bool,
    /// When it happened.
    pub cooked_at_epoch_s: i64,
}

/// One cook session of the account.
#[derive(Debug, Clone, Serialize)]
pub struct CookSessionRecord {
    /// Session UUID.
    pub id: String,
    /// Recipe it cooks.
    pub recipe_id: String,
    /// 0-based current step.
    pub step_index: i64,
    /// Highest step reached.
    pub furthest_step: i64,
    /// Checked checklist indexes, integer-only.
    pub checked_steps: Value,
    /// Timer state in whole seconds, integer-only.
    pub timers: Value,
    /// When the cook opened it.
    pub started_at_epoch_s: i64,
    /// Last progress write.
    pub updated_at_epoch_s: i64,
    /// When the server accepted the completion.
    pub completed_at_epoch_s: Option<i64>,
    /// Whether feedback was recorded.
    pub feedback_present: bool,
    /// Feedback rating in centi-stars.
    pub feedback_rating_centi: Option<i16>,
}

/// One shopping item added by the account.
#[derive(Debug, Clone, Serialize)]
pub struct ShoppingItemRecord {
    /// Item UUID.
    pub id: String,
    /// Shopping list UUID.
    pub list_id: String,
    /// Canonical ingredient id, when resolved.
    pub canonical_id: Option<String>,
    /// Free-text name.
    pub name: String,
    /// Exact quantity numerator.
    pub quantity_num: Option<i64>,
    /// Exact quantity denominator.
    pub quantity_den: Option<i32>,
    /// Unit label.
    pub unit: Option<String>,
    /// Whether it is checked off.
    pub checked: bool,
    /// When it was checked.
    pub checked_at_epoch_s: Option<i64>,
    /// Soft-deletion instant, if any.
    pub deleted_at_epoch_s: Option<i64>,
    /// Last update instant.
    pub updated_at_epoch_s: i64,
    /// Revision counter.
    pub rev: i32,
}

/// One review published by the account.
#[derive(Debug, Clone, Serialize)]
pub struct ReviewRecord {
    /// Review UUID.
    pub id: String,
    /// Recipe reference the review is about.
    pub recipe_ref: String,
    /// Rating in centi-stars.
    pub rating_centi: i16,
    /// Review text.
    pub text: String,
    /// Publication instant.
    pub created_at_epoch_s: i64,
    /// Last edit instant.
    pub updated_at_epoch_s: i64,
}

/// Stripe billing records linked to the account.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BillingRecord {
    /// Stripe customer id, when the account ever started a checkout.
    pub stripe_customer_id: Option<String>,
    /// Stored subscriptions, ordered by subscription id.
    pub subscriptions: Vec<SubscriptionRecord>,
}

/// One stored Stripe subscription.
#[derive(Debug, Clone, Serialize)]
pub struct SubscriptionRecord {
    /// Provider subscription id.
    pub subscription_id: String,
    /// Provider customer id.
    pub customer_id: String,
    /// Normalized state (`none`, `active`, `past_due`, `canceled`).
    pub state: String,
    /// Raw Stripe status.
    pub stripe_status: String,
    /// Resolved price id, never an amount.
    pub price_id: Option<String>,
    /// End of the current period, Unix seconds.
    pub current_period_end_epoch_s: Option<i64>,
    /// Whether it ends at the period end instead of renewing.
    pub cancel_at_period_end: bool,
}

/// Integer usage summary derived from the credit ledger.
#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    /// Credits ready to spend, micro-USD.
    pub available_micro_usd: u64,
    /// Credits reserved by in-flight calls, micro-USD.
    pub held_micro_usd: u64,
    /// Credits definitively spent, micro-USD.
    pub spent_micro_usd: u64,
    /// Per-capability spend.
    pub by_capability: Vec<CapabilityUsage>,
}

/// Aggregated ledger spend of one capability.
#[derive(Debug, Clone, Serialize)]
pub struct CapabilityUsage {
    /// Capability name (`recipe_import`, ...), `None` for unmetered entries.
    pub capability: Option<String>,
    /// Number of ledger entries.
    pub entries: i64,
    /// Total recorded cost, micro-USD.
    pub cost_micro_usd: i64,
}

/// Result of an account deletion call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DeleteOutcome {
    /// `true` only on the call that actually removed the account.
    pub deleted: bool,
    /// Ledger entries re-attributed to the tombstone identity.
    pub pseudonymized_ledger_entries: u64,
}

/// Loads every personal record of `uid` into one export document.
///
/// # Errors
///
/// Returns [`AppError::NotFound`] when the account does not exist, and
/// [`AppError::Database`] / [`AppError::Internal`] when Postgres fails or the
/// ledger violates an invariant.
pub async fn export(pool: &PgPool, uid: &str) -> Result<DataExport, AppError> {
    let account_row = sqlx::query(
        "SELECT uid, alias, locale, entitlement_plan, \
         EXTRACT(EPOCH FROM entitlement_expires_at)::bigint AS entitlement_expires_at_epoch_s, \
         EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s \
         FROM users WHERE uid = $1",
    )
    .bind(uid)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let account = AccountProfile {
        uid: account_row.try_get("uid")?,
        alias: account_row.try_get("alias")?,
        locale: account_row.try_get("locale")?,
        entitlement_plan: account_row.try_get("entitlement_plan")?,
        entitlement_expires_at_epoch_s: account_row.try_get("entitlement_expires_at_epoch_s")?,
        created_at_epoch_s: account_row.try_get("created_at_epoch_s")?,
    };
    let recipes = load_recipes(pool, uid).await?;
    let households = load_households(pool, uid).await?;
    let member_constraints = load_member_constraints(pool, uid).await?;
    let verified_cooks = load_verified_cooks(pool, uid).await?;
    let cook_sessions = load_cook_sessions(pool, uid).await?;
    let shopping_items = load_shopping_items(pool, uid).await?;
    let reviews = load_reviews(pool, uid).await?;
    let billing = load_billing(pool, uid).await?;
    let usage = load_usage(pool, uid).await?;
    Ok(DataExport {
        schema_version: EXPORT_SCHEMA_VERSION,
        generated_at_epoch_s: Utc::now().timestamp(),
        account,
        households,
        member_constraints,
        recipes,
        verified_cooks,
        cook_sessions,
        shopping_items,
        reviews,
        billing,
        usage,
        notes: EXPORT_NOTES.to_vec(),
    })
}

/// Every recipe owned by `uid`, oldest first.
async fn load_recipes(pool: &PgPool, uid: &str) -> Result<Vec<RecipeRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, household_id::text AS household_id, title, content, checksum, \
         safety_evaluation, \
         EXTRACT(EPOCH FROM safety_evaluated_at)::bigint AS safety_evaluated_at_epoch_s, \
         safety_engine_version, safety_knowledge_version, rts_label, visibility, cook_count, \
         EXTRACT(EPOCH FROM last_cooked_at)::bigint AS last_cooked_at_epoch_s, \
         EXTRACT(EPOCH FROM deleted_at)::bigint AS deleted_at_epoch_s, rev, \
         EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s, \
         EXTRACT(EPOCH FROM updated_at)::bigint AS updated_at_epoch_s \
         FROM recipes WHERE owner_uid = $1 ORDER BY created_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut recipes = Vec::with_capacity(rows.len());
    for row in rows {
        recipes.push(RecipeRecord {
            id: row.try_get("id")?,
            household_id: row.try_get("household_id")?,
            title: row.try_get("title")?,
            content: row.try_get("content")?,
            checksum: row.try_get("checksum")?,
            safety_evaluation: row.try_get("safety_evaluation")?,
            safety_evaluated_at_epoch_s: row.try_get("safety_evaluated_at_epoch_s")?,
            safety_engine_version: row.try_get("safety_engine_version")?,
            safety_knowledge_version: row.try_get("safety_knowledge_version")?,
            rts_label: row.try_get("rts_label")?,
            visibility: row.try_get("visibility")?,
            cook_count: row.try_get("cook_count")?,
            last_cooked_at_epoch_s: row.try_get("last_cooked_at_epoch_s")?,
            deleted_at_epoch_s: row.try_get("deleted_at_epoch_s")?,
            rev: row.try_get("rev")?,
            created_at_epoch_s: row.try_get("created_at_epoch_s")?,
            updated_at_epoch_s: row.try_get("updated_at_epoch_s")?,
        });
    }
    Ok(recipes)
}

/// Every household `uid` belongs to, ordered by household id, with the member
/// list of the ones it owns.
async fn load_households(pool: &PgPool, uid: &str) -> Result<Vec<HouseholdRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT h.id, m.role, \
         EXTRACT(EPOCH FROM m.created_at)::bigint AS joined_at_epoch_s, \
         (h.owner_uid = $1) AS owned \
         FROM household_members m JOIN households h ON h.id = m.household_id \
         WHERE m.uid = $1 ORDER BY h.id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut households = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let owned: bool = row.try_get("owned")?;
        let members = if owned {
            load_household_members(pool, id).await?
        } else {
            Vec::new()
        };
        households.push(HouseholdRecord {
            id: id.to_string(),
            role: row.try_get("role")?,
            joined_at_epoch_s: row.try_get("joined_at_epoch_s")?,
            members,
        });
    }
    Ok(households)
}

/// Members of one household, owner first.
async fn load_household_members(
    pool: &PgPool,
    household_id: Uuid,
) -> Result<Vec<HouseholdMemberRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT uid, role, EXTRACT(EPOCH FROM created_at)::bigint AS joined_at_epoch_s \
         FROM household_members WHERE household_id = $1 \
         ORDER BY role = 'owner' DESC, created_at, uid",
    )
    .bind(household_id)
    .fetch_all(pool)
    .await?;
    let mut members = Vec::with_capacity(rows.len());
    for row in rows {
        members.push(HouseholdMemberRecord {
            uid: row.try_get("uid")?,
            role: row.try_get("role")?,
            joined_at_epoch_s: row.try_get("joined_at_epoch_s")?,
        });
    }
    Ok(members)
}

/// Every constraint the account declared for itself, oldest first.
///
/// Scoped to `member_uid = uid`: the constraints of other household members
/// are their health data and never enter this account's export, even when
/// the account owns the household and can administer them through the API.
async fn load_member_constraints(
    pool: &PgPool,
    uid: &str,
) -> Result<Vec<MemberConstraintRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, household_id::text AS household_id, kind, allergen, \
         EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s, \
         EXTRACT(EPOCH FROM modified_at)::bigint AS modified_at_epoch_s \
         FROM member_constraints WHERE member_uid = $1 ORDER BY created_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut constraints = Vec::with_capacity(rows.len());
    for row in rows {
        constraints.push(MemberConstraintRecord {
            id: row.try_get("id")?,
            household_id: row.try_get("household_id")?,
            severity: row.try_get("kind")?,
            allergen: row.try_get("allergen")?,
            created_at_epoch_s: row.try_get("created_at_epoch_s")?,
            modified_at_epoch_s: row.try_get("modified_at_epoch_s")?,
        });
    }
    Ok(constraints)
}

/// Every verified cook the account made (`uid`) or that happened on one of its
/// recipes, oldest first.
///
/// The cook's own `uid` is never exported: a row cooked by another account on
/// this account's recipe is household data of this account, but the other
/// identity is not.
async fn load_verified_cooks(
    pool: &PgPool,
    uid: &str,
) -> Result<Vec<VerifiedCookRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT v.id::text AS id, v.recipe_id::text AS recipe_id, v.household_ref, \
         v.all_members_safe, v.rating_centi, v.completed, v.feedback_present, \
         EXTRACT(EPOCH FROM v.cooked_at)::bigint AS cooked_at_epoch_s \
         FROM verified_cooks v JOIN recipes r ON r.id = v.recipe_id \
         WHERE v.uid = $1 OR r.owner_uid = $1 ORDER BY v.cooked_at, v.id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut cooks = Vec::with_capacity(rows.len());
    for row in rows {
        let reference: Vec<u8> = row.try_get("household_ref")?;
        cooks.push(VerifiedCookRecord {
            id: row.try_get("id")?,
            recipe_id: row.try_get("recipe_id")?,
            household_ref_hex: hex(&reference),
            all_members_safe: row.try_get("all_members_safe")?,
            rating_centi: row.try_get("rating_centi")?,
            completed: row.try_get("completed")?,
            feedback_present: row.try_get("feedback_present")?,
            cooked_at_epoch_s: row.try_get("cooked_at_epoch_s")?,
        });
    }
    Ok(cooks)
}

/// Every Cook Mode session the account persisted, oldest first.
///
/// Scoped to the account's own sessions: a session another identity ran on
/// this account's recipe is not this account's data.
async fn load_cook_sessions(pool: &PgPool, uid: &str) -> Result<Vec<CookSessionRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, recipe_id::text AS recipe_id, \
         step_index::bigint AS step_index, furthest_step::bigint AS furthest_step, \
         checked_steps, timers, \
         EXTRACT(EPOCH FROM started_at)::bigint AS started_at_epoch_s, \
         EXTRACT(EPOCH FROM updated_at)::bigint AS updated_at_epoch_s, \
         EXTRACT(EPOCH FROM completed_at)::bigint AS completed_at_epoch_s, \
         feedback_present, feedback_rating_centi \
         FROM cook_sessions WHERE uid = $1 ORDER BY started_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        sessions.push(CookSessionRecord {
            id: row.try_get("id")?,
            recipe_id: row.try_get("recipe_id")?,
            step_index: row.try_get("step_index")?,
            furthest_step: row.try_get("furthest_step")?,
            checked_steps: row.try_get("checked_steps")?,
            timers: row.try_get("timers")?,
            started_at_epoch_s: row.try_get("started_at_epoch_s")?,
            updated_at_epoch_s: row.try_get("updated_at_epoch_s")?,
            completed_at_epoch_s: row.try_get("completed_at_epoch_s")?,
            feedback_present: row.try_get("feedback_present")?,
            feedback_rating_centi: row.try_get("feedback_rating_centi")?,
        });
    }
    Ok(sessions)
}

/// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Every shopping item `uid` added, oldest first.
async fn load_shopping_items(
    pool: &PgPool,
    uid: &str,
) -> Result<Vec<ShoppingItemRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, list_id::text AS list_id, canonical_id, name, quantity_num, \
         quantity_den, unit, checked, \
         EXTRACT(EPOCH FROM checked_at)::bigint AS checked_at_epoch_s, \
         EXTRACT(EPOCH FROM deleted_at)::bigint AS deleted_at_epoch_s, \
         EXTRACT(EPOCH FROM updated_at)::bigint AS updated_at_epoch_s, rev \
         FROM shopping_items WHERE added_by = $1 ORDER BY updated_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(ShoppingItemRecord {
            id: row.try_get("id")?,
            list_id: row.try_get("list_id")?,
            canonical_id: row.try_get("canonical_id")?,
            name: row.try_get("name")?,
            quantity_num: row.try_get("quantity_num")?,
            quantity_den: row.try_get("quantity_den")?,
            unit: row.try_get("unit")?,
            checked: row.try_get("checked")?,
            checked_at_epoch_s: row.try_get("checked_at_epoch_s")?,
            deleted_at_epoch_s: row.try_get("deleted_at_epoch_s")?,
            updated_at_epoch_s: row.try_get("updated_at_epoch_s")?,
            rev: row.try_get("rev")?,
        });
    }
    Ok(items)
}

/// Every review `uid` published, oldest first.
async fn load_reviews(pool: &PgPool, uid: &str) -> Result<Vec<ReviewRecord>, AppError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, recipe_ref, rating_centi, body, \
         EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s, \
         EXTRACT(EPOCH FROM updated_at)::bigint AS updated_at_epoch_s \
         FROM recipe_reviews WHERE uid = $1 ORDER BY created_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut reviews = Vec::with_capacity(rows.len());
    for row in rows {
        reviews.push(ReviewRecord {
            id: row.try_get("id")?,
            recipe_ref: row.try_get("recipe_ref")?,
            rating_centi: row.try_get("rating_centi")?,
            text: row.try_get("body")?,
            created_at_epoch_s: row.try_get("created_at_epoch_s")?,
            updated_at_epoch_s: row.try_get("updated_at_epoch_s")?,
        });
    }
    Ok(reviews)
}

/// Stripe customer link and subscriptions of `uid`, oldest subscription first.
async fn load_billing(pool: &PgPool, uid: &str) -> Result<BillingRecord, AppError> {
    let stripe_customer_id: Option<String> =
        sqlx::query_scalar("SELECT customer_id FROM stripe_customers WHERE uid = $1")
            .bind(uid)
            .fetch_optional(pool)
            .await?;
    let rows = sqlx::query(
        "SELECT subscription_id, customer_id, state, stripe_status, price_id, \
         EXTRACT(EPOCH FROM current_period_end)::bigint AS period_end_epoch_s, \
         cancel_at_period_end \
         FROM stripe_subscriptions WHERE uid = $1 ORDER BY subscription_id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut subscriptions = Vec::with_capacity(rows.len());
    for row in rows {
        subscriptions.push(SubscriptionRecord {
            subscription_id: row.try_get("subscription_id")?,
            customer_id: row.try_get("customer_id")?,
            state: row.try_get("state")?,
            stripe_status: row.try_get("stripe_status")?,
            price_id: row.try_get("price_id")?,
            current_period_end_epoch_s: row.try_get("period_end_epoch_s")?,
            cancel_at_period_end: row.try_get("cancel_at_period_end")?,
        });
    }
    Ok(BillingRecord {
        stripe_customer_id,
        subscriptions,
    })
}

/// Integer usage summary: the replayed account plus per-capability spend.
async fn load_usage(pool: &PgPool, uid: &str) -> Result<UsageSummary, AppError> {
    let account = credits::load_account(pool, uid)
        .await
        .map_err(ledger_error)?;
    let rows = sqlx::query(
        "SELECT capability, COUNT(*)::bigint AS entries, \
         COALESCE(SUM(cost_micro_usd), 0)::bigint AS cost_micro_usd \
         FROM ai_credits_ledger WHERE uid = $1 GROUP BY capability ORDER BY capability",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut by_capability = Vec::with_capacity(rows.len());
    for row in rows {
        by_capability.push(CapabilityUsage {
            capability: row.try_get("capability")?,
            entries: row.try_get("entries")?,
            cost_micro_usd: row.try_get("cost_micro_usd")?,
        });
    }
    Ok(UsageSummary {
        available_micro_usd: account.available().value(),
        held_micro_usd: account.held().value(),
        spent_micro_usd: account.spent().value(),
        by_capability,
    })
}

/// Deletes the account and its personal data. Idempotent.
///
/// The ledger keeps its accounting value but is re-attributed to a random
/// tombstone identity in the same transaction.
///
/// # Errors
///
/// Returns [`AppError::Database`] when Postgres fails; the transaction is then
/// rolled back and nothing is deleted.
pub async fn delete(pool: &PgPool, uid: &str) -> Result<DeleteOutcome, AppError> {
    let mut tx = pool.begin().await?;
    let exists = sqlx::query("SELECT uid FROM users WHERE uid = $1 FOR UPDATE")
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?
        .is_some();
    if !exists {
        tx.rollback().await?;
        return Ok(DeleteOutcome {
            deleted: false,
            pseudonymized_ledger_entries: 0,
        });
    }
    // Households survive their owner: ownership passes to the earliest
    // remaining member, and a household nobody is left in is deleted. The
    // departing owner's own membership row goes first so the single owner row
    // can move. A plain member's membership row cascades with the account row
    // deleted below.
    let successors = sqlx::query(
        "SELECT h.id, m.uid FROM households h \
         JOIN LATERAL ( \
           SELECT uid FROM household_members \
           WHERE household_id = h.id AND uid <> $1 \
           ORDER BY created_at, uid LIMIT 1 \
         ) m ON true \
         WHERE h.owner_uid = $1",
    )
    .bind(uid)
    .fetch_all(&mut *tx)
    .await?;
    for row in successors {
        let household_id: Uuid = row.try_get("id")?;
        let heir: String = row.try_get("uid")?;
        sqlx::query("DELETE FROM household_members WHERE household_id = $1 AND uid = $2")
            .bind(household_id)
            .bind(uid)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE households SET owner_uid = $2 WHERE id = $1")
            .bind(household_id)
            .bind(&heir)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE household_members SET role = 'owner' \
             WHERE household_id = $1 AND uid = $2",
        )
        .bind(household_id)
        .bind(&heir)
        .execute(&mut *tx)
        .await?;
    }
    // Households left without members are deleted; their recipes detach
    // (`household_id = NULL`), which makes Verified Cooks fail closed.
    sqlx::query("DELETE FROM households WHERE owner_uid = $1")
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    // Personal rows: cook sessions and verified cooks cascade from the
    // recipe row deleted here and from the account row deleted below;
    // recipe_reviews cascade from the account row. Shopping items are
    // re-attributed by hand because `added_by` has no foreign key.
    sqlx::query("DELETE FROM recipes WHERE owner_uid = $1")
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM shopping_items WHERE added_by = $1")
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    // Accounting retention: keep the amounts, sever the identity. The
    // tombstone user row exists only to satisfy the ledger foreign key.
    let tombstone = format!("deleted:{}", Uuid::new_v4());
    sqlx::query("INSERT INTO users (uid, alias, locale) VALUES ($1, 'Deleted account', 'es')")
        .bind(&tombstone)
        .execute(&mut *tx)
        .await?;
    let moved = sqlx::query("UPDATE ai_credits_ledger SET uid = $2 WHERE uid = $1")
        .bind(uid)
        .bind(&tombstone)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM users WHERE uid = $1")
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(DeleteOutcome {
        deleted: true,
        pseudonymized_ledger_entries: moved.rows_affected(),
    })
}

/// Maps ledger failures the same way the usage handler does.
fn ledger_error(error: LedgerQueryError) -> AppError {
    match error {
        LedgerQueryError::Database(error) => AppError::Database(error),
        other => {
            tracing::error!(error = %other, "credit ledger failure");
            AppError::Internal
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DataExport, DeleteOutcome, EXPORT_NOTES, EXPORT_SCHEMA_VERSION};

    fn sample() -> DataExport {
        DataExport {
            schema_version: EXPORT_SCHEMA_VERSION,
            generated_at_epoch_s: 1_700_000_000,
            account: super::AccountProfile {
                uid: "user-a".to_owned(),
                alias: "Ana".to_owned(),
                locale: "es".to_owned(),
                entitlement_plan: "free".to_owned(),
                entitlement_expires_at_epoch_s: None,
                created_at_epoch_s: 1_600_000_000,
            },
            recipes: Vec::new(),
            households: Vec::new(),
            member_constraints: Vec::new(),
            verified_cooks: Vec::new(),
            cook_sessions: vec![super::CookSessionRecord {
                id: "session-1".to_owned(),
                recipe_id: "recipe-1".to_owned(),
                step_index: 2,
                furthest_step: 2,
                checked_steps: serde_json::json!([0, 1]),
                timers: serde_json::json!([]),
                started_at_epoch_s: 1_600_000_000,
                updated_at_epoch_s: 1_600_000_100,
                completed_at_epoch_s: Some(1_600_000_200),
                feedback_present: true,
                feedback_rating_centi: Some(450),
            }],
            shopping_items: Vec::new(),
            reviews: Vec::new(),
            billing: super::BillingRecord {
                stripe_customer_id: Some("cus_test".to_owned()),
                subscriptions: Vec::new(),
            },
            usage: super::UsageSummary {
                available_micro_usd: 750,
                held_micro_usd: 0,
                spent_micro_usd: 250,
                by_capability: vec![super::CapabilityUsage {
                    capability: Some("recipe_import".to_owned()),
                    entries: 2,
                    cost_micro_usd: 250,
                }],
            },
            notes: EXPORT_NOTES.to_vec(),
        }
    }

    #[test]
    fn export_serializes_as_self_describing_json_without_secrets() {
        // A failed serialization yields `Null`, which the assertions below
        // reject; no panic is needed to report it.
        let json = serde_json::to_value(sample()).unwrap_or_default();
        assert_eq!(json.get("schema_version"), Some(&serde_json::json!(1)));
        assert_eq!(
            json.pointer("/usage/available_micro_usd"),
            Some(&serde_json::json!(750))
        );
        assert_eq!(
            json.pointer("/billing/stripe_customer_id"),
            Some(&serde_json::json!("cus_test"))
        );
        // The document is attributed to its owner and never carries another
        // identity or an internal deduplication key.
        let text = json.to_string();
        assert!(text.contains("user-a"));
        // Cook sessions are personal data and are exported with their
        // integer-only progress.
        assert_eq!(
            json.pointer("/cook_sessions/0/step_index"),
            Some(&serde_json::json!(2))
        );
        assert!(!text.contains("idempotency"));
        assert!(!text.contains("password"));
        assert!(!text.contains("token"));
    }

    #[test]
    fn notes_explain_the_two_absences() {
        assert_eq!(EXPORT_NOTES.len(), 2);
        assert!(EXPORT_NOTES[0].contains("Import"));
        assert!(EXPORT_NOTES[1].contains("pseudonymized"));
    }

    #[test]
    fn household_refs_are_exported_as_lowercase_hex() {
        assert_eq!(super::hex(&[0x00, 0x0F, 0xA1, 0xFF]), "000fa1ff");
        assert_eq!(super::hex(&[]), "");
    }

    #[test]
    fn delete_outcome_is_plain_integer_data() {
        let outcome = DeleteOutcome {
            deleted: true,
            pseudonymized_ledger_entries: 3,
        };
        assert_eq!(
            serde_json::to_string(&outcome).unwrap_or_default(),
            "{\"deleted\":true,\"pseudonymized_ledger_entries\":3}"
        );
    }
}
