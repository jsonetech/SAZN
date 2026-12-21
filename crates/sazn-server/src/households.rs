//! Households and their members: the level-0 unit of SAZN.
//!
//! DESIGN section 2 defines the household ("HOGAR, 2-6 miembros") as the
//! minimum unit of the social graph, and SAFETY.md evaluates a recipe per
//! household member. Before this module the concept had no tables:
//! `recipes.household_id` was a free UUID with no owner and no members, so a
//! Verified Cook could only be recorded by the recipe owner and its
//! pseudonymous `household_ref` could not be tied to any membership.
//!
//! # Model (ADR-0019; the docs/DECISIONS.md entry is pending)
//!
//! The docs define the household concept but not its tables, so this is the
//! smallest safe model that supports per-member safety and the Verified Cook
//! trust fix:
//!
//! - **One household per account.** `household_members.uid` is UNIQUE: an
//!   account belongs to at most one household. Creating a household while
//!   already belonging to one is `409 HOUSEHOLD_EXISTS`.
//! - **Exactly one owner.** `households.owner_uid` is UNIQUE and a partial
//!   unique index keeps one `owner` row per household. Only the owner adds or
//!   removes members; every member may read the member list.
//! - **Membership by OIDC subject.** Members are added by `uid` of an existing
//!   account. The docs define no email invitations, so none are implemented.
//! - **At most 6 members** (DESIGN's upper bound). A solo household of one is
//!   allowed: before this table a lone owner could already record cooks.
//! - **Recipes point at real households.** `recipes.household_id` references
//!   `households(id)` with `ON DELETE SET NULL`, so deleting a household
//!   detaches recipes instead of leaving a dangling reference or blocking the
//!   erasure.
//!
//! # Deletion rules (PRIVACY.md "Derechos")
//!
//! Account deletion is never refused for household reasons: erasure is a
//! right and [`crate::account::delete`] already keeps only what the ledger
//! rules require.
//!
//! - A deleted member simply leaves the household (the membership row
//!   cascades with the account).
//! - If the owner is deleted while other members remain, ownership passes to
//!   the earliest remaining member (deterministic: `created_at`, then `uid`),
//!   so the household is not silently orphaned.
//! - If no member remains, the household row is deleted and its recipes are
//!   detached (`household_id = NULL`, fail closed for Verified Cooks).
//! - Removing a member detaches the recipes that member owns from the
//!   household: leaving withdraws your recipes from it.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::state::AppState;

/// Machine-readable code of a second household for one account.
pub const HOUSEHOLD_EXISTS: &str = "HOUSEHOLD_EXISTS";

/// Machine-readable code of a mutation by a member that is not the owner.
pub const HOUSEHOLD_OWNER_ONLY: &str = "HOUSEHOLD_OWNER_ONLY";

/// Machine-readable code of adding an account that already has a household.
pub const HOUSEHOLD_MEMBER_EXISTS: &str = "HOUSEHOLD_MEMBER_EXISTS";

/// Machine-readable code of a household at the member limit.
pub const HOUSEHOLD_MEMBER_LIMIT: &str = "HOUSEHOLD_MEMBER_LIMIT";

/// Machine-readable code of the owner trying to remove itself.
pub const HOUSEHOLD_LAST_OWNER: &str = "HOUSEHOLD_LAST_OWNER";

/// Role of the account that created a household.
pub const ROLE_OWNER: &str = "owner";

/// Role of an added account.
pub const ROLE_MEMBER: &str = "member";

/// Most members of one household, the owner included (DESIGN section 2).
pub const MAX_HOUSEHOLD_MEMBERS: i64 = 6;

/// Longest accepted account identifier, matching practical OIDC subjects.
pub const MAX_UID_LEN: usize = 255;

/// Domain separator of the member reference hash.
const MEMBER_REF_DOMAIN: &[u8] = b"sazn.member_ref.v1";

/// Stable pseudonymous reference of one member within one household.
///
/// SHA-256 of a domain tag, the household UUID bytes and the account id. A
/// stored safety evaluation carries it per verdict, so the server can
/// attribute each verdict to the member it was computed for and recompute the
/// set for the current household without storing the account id in clear
/// (SAFETY.md section 8: `member_ref` is a hash, not the alias).
///
/// The household id binds the reference to one household (the same account
/// hashes differently in another one), and the alias never enters the hash:
/// renaming a member is display data, not an identity change.
#[must_use]
pub fn member_ref(household_id: Uuid, uid: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(MEMBER_REF_DOMAIN);
    hasher.update(household_id.as_bytes());
    hasher.update(uid.as_bytes());
    hasher.finalize().into()
}

/// One member of the caller's household.
#[derive(Debug, Clone, Serialize)]
pub struct MemberView {
    /// Account identifier (OIDC subject).
    pub uid: String,
    /// `owner` or `member`.
    pub role: String,
    /// When the account joined, seconds since the Unix epoch.
    pub joined_at_epoch_s: i64,
}

/// The caller's household and its members.
#[derive(Debug, Clone, Serialize)]
pub struct HouseholdView {
    /// Household UUID.
    pub id: Uuid,
    /// The only account allowed to mutate membership.
    pub owner_uid: String,
    /// Role of the caller in this household.
    pub role: String,
    /// Every member, owner first, then by join instant.
    pub members: Vec<MemberView>,
}

/// Body of an add-member request.
#[derive(Debug, Clone, Deserialize)]
pub struct AddMemberRequest {
    /// Account to add (OIDC subject).
    pub uid: String,
}

/// Validates and normalizes an account identifier from a request.
///
/// The identifier is always bound as a SQL parameter; the bounds only keep
/// one request from carrying an unbounded or empty value.
pub(crate) fn normalize_uid(raw: &str) -> Result<String, AppError> {
    let uid = raw.trim();
    if uid.is_empty() {
        return Err(AppError::BadRequest {
            detail: "uid must not be empty".to_owned(),
        });
    }
    if uid.len() > MAX_UID_LEN {
        return Err(AppError::BadRequest {
            detail: format!("uid must be at most {MAX_UID_LEN} bytes"),
        });
    }
    Ok(uid.to_owned())
}

/// Reads the caller's household, member list included.
///
/// # Errors
///
/// Returns [`AppError::NotFound`] when the caller belongs to no household and
/// [`AppError::Database`] when Postgres fails.
pub async fn load_view(pool: &PgPool, uid: &str) -> Result<HouseholdView, AppError> {
    let row = sqlx::query(
        "SELECT h.id, h.owner_uid, m.role \
         FROM household_members m JOIN households h ON h.id = m.household_id \
         WHERE m.uid = $1",
    )
    .bind(uid)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let household_id: Uuid = row.try_get("id")?;
    let owner_uid: String = row.try_get("owner_uid")?;
    let role: String = row.try_get("role")?;
    let members = sqlx::query(
        "SELECT uid, role, EXTRACT(EPOCH FROM created_at)::bigint AS joined_at_epoch_s \
         FROM household_members WHERE household_id = $1 \
         ORDER BY role = 'owner' DESC, created_at, uid",
    )
    .bind(household_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| {
        Ok(MemberView {
            uid: row.try_get("uid")?,
            role: row.try_get("role")?,
            joined_at_epoch_s: row.try_get("joined_at_epoch_s")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(HouseholdView {
        id: household_id,
        owner_uid,
        role,
        members,
    })
}

/// Creates the caller's household (`POST /api/households`).
///
/// The caller becomes its owner and first member.
///
/// # Errors
///
/// Returns `409 HOUSEHOLD_EXISTS` when the caller already belongs to a
/// household, `404` when the account is not provisioned, and `503` when
/// Postgres is unreachable.
pub async fn create(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<(StatusCode, Json<HouseholdView>), AppError> {
    let inserted = sqlx::query(
        "WITH new_household AS ( \
           INSERT INTO households (id, owner_uid) VALUES ($1, $2) RETURNING id, owner_uid \
         ) \
         INSERT INTO household_members (household_id, uid, role) \
         SELECT id, owner_uid, 'owner' FROM new_household",
    )
    .bind(Uuid::new_v4())
    .bind(&subject)
    .execute(&state.db)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict {
                code: HOUSEHOLD_EXISTS,
                detail: "this account already belongs to a household".to_owned(),
            });
        }
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            return Err(AppError::NotFound);
        }
        Err(error) => return Err(error.into()),
    }
    Ok((
        StatusCode::CREATED,
        Json(load_view(&state.db, &subject).await?),
    ))
}

/// Lists the caller's household and its members (`GET /api/households/members`).
///
/// # Errors
///
/// Returns `404` when the caller belongs to no household and `503` when
/// Postgres is unreachable.
pub async fn list_members(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<Json<HouseholdView>, AppError> {
    Ok(Json(load_view(&state.db, &subject).await?))
}

/// Adds one member by account id (`POST /api/households/members`).
///
/// Owner only.
///
/// # Errors
///
/// Returns `400` for a malformed body or an empty/oversized uid, `403
/// HOUSEHOLD_OWNER_ONLY` when the caller is not the owner, `404` when the
/// caller has no household or the target account does not exist, `409
/// HOUSEHOLD_MEMBER_EXISTS` when the target already belongs to a household,
/// `409 HOUSEHOLD_MEMBER_LIMIT` when the household is full, and `503` when
/// Postgres is unreachable.
pub async fn add_member(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<AddMemberRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<HouseholdView>), AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let target = normalize_uid(&request.uid)?;
    let mut tx = state.db.begin().await?;
    let household_id = owned_household(&mut tx, &subject).await?;
    let target_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE uid = $1)")
            .bind(&target)
            .fetch_one(&mut *tx)
            .await?;
    if !target_exists {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    }
    let members: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM household_members WHERE household_id = $1")
            .bind(household_id)
            .fetch_one(&mut *tx)
            .await?;
    if members >= MAX_HOUSEHOLD_MEMBERS {
        tx.rollback().await?;
        return Err(AppError::Conflict {
            code: HOUSEHOLD_MEMBER_LIMIT,
            detail: format!("a household holds at most {MAX_HOUSEHOLD_MEMBERS} members"),
        });
    }
    // The unique uid rule turns "already in a household" into no row.
    let inserted = sqlx::query(
        "INSERT INTO household_members (household_id, uid, role) VALUES ($1, $2, 'member') \
         ON CONFLICT DO NOTHING",
    )
    .bind(household_id)
    .bind(&target)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => {
            tx.rollback().await?;
            return Err(AppError::Conflict {
                code: HOUSEHOLD_MEMBER_EXISTS,
                detail: "the account already belongs to a household".to_owned(),
            });
        }
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            tx.rollback().await?;
            return Err(AppError::NotFound);
        }
        Err(error) => return Err(error.into()),
    }
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(load_view(&state.db, &subject).await?),
    ))
}

/// Removes one member by account id (`DELETE /api/households/members/{uid}`).
///
/// Owner only. The removed member's recipes are detached from the household.
///
/// # Errors
///
/// Returns `400` for an empty/oversized uid, `403 HOUSEHOLD_OWNER_ONLY` when
/// the caller is not the owner, `404` when the caller has no household or the
/// target is not a member, `409 HOUSEHOLD_LAST_OWNER` when the owner targets
/// itself, and `503` when Postgres is unreachable.
pub async fn remove_member(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(target): Path<String>,
) -> Result<StatusCode, AppError> {
    let target = normalize_uid(&target)?;
    if target == subject {
        return Err(AppError::Conflict {
            code: HOUSEHOLD_LAST_OWNER,
            detail: "the owner cannot remove itself; delete the account to transfer \
                     ownership"
                .to_owned(),
        });
    }
    let mut tx = state.db.begin().await?;
    let household_id = owned_household(&mut tx, &subject).await?;
    let removed = sqlx::query("DELETE FROM household_members WHERE household_id = $1 AND uid = $2")
        .bind(household_id)
        .bind(&target)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        tx.rollback().await?;
        return Err(AppError::NotFound);
    }
    // Leaving withdraws the member's recipes from the household.
    sqlx::query(
        "UPDATE recipes SET household_id = NULL WHERE owner_uid = $1 AND household_id = $2",
    )
    .bind(&target)
    .bind(household_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Locks and returns the caller's household if the caller owns it.
///
/// The row lock serializes member additions so the size check cannot be
/// raced past the limit.
async fn owned_household(tx: &mut Transaction<'_, Postgres>, uid: &str) -> Result<Uuid, AppError> {
    let row = sqlx::query(
        "SELECT h.id, m.role \
         FROM household_members m JOIN households h ON h.id = m.household_id \
         WHERE m.uid = $1 FOR UPDATE OF h",
    )
    .bind(uid)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let role: String = row.try_get("role")?;
    if role != ROLE_OWNER {
        return Err(AppError::Forbidden {
            code: HOUSEHOLD_OWNER_ONLY,
            detail: "only the household owner can change membership".to_owned(),
        });
    }
    Ok(row.try_get("id")?)
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{member_ref, normalize_uid, MAX_UID_LEN};

    #[test]
    fn member_ref_is_deterministic_per_household_and_member() {
        let household = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
        let reference = member_ref(household, "user-1");
        // Same input, same hash: the gate can recompute it from the tables.
        assert_eq!(reference, member_ref(household, "user-1"));
        // Distinct members and distinct households never collide in the gate.
        assert_ne!(reference, member_ref(household, "user-2"));
        assert_ne!(reference, member_ref(Uuid::from_u128(0), "user-1"));
        // The account id stays out of the stored reference.
        assert!(!reference
            .windows(b"user-1".len())
            .any(|window| window == b"user-1"));
    }

    #[test]
    fn uid_is_trimmed_and_bounded() {
        assert_eq!(normalize_uid("  user-1 ").ok().as_deref(), Some("user-1"));
        assert!(normalize_uid("   ").is_err());
        assert!(normalize_uid(&"a".repeat(MAX_UID_LEN + 1)).is_err());
        assert!(normalize_uid(&"a".repeat(MAX_UID_LEN)).is_ok());
        // A SQL-looking value is just a value: it is bound, never formatted.
        assert_eq!(
            normalize_uid("x'; DROP TABLE users; --").ok().as_deref(),
            Some("x'; DROP TABLE users; --")
        );
    }
}
