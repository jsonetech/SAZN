//! Member constraints: the household's safety input, stored by the server.
//!
//! SAFETY.md section 5 defines the HCS over the constraints of every household
//! member. Until migration 0007 they were not stored anywhere, so a stored
//! safety evaluation could not prove which constraints it had seen: an allergy
//! declared after the evaluation still verified cooks. This module owns the
//! rows and the freshness comparison that closes that hole.
//!
//! # Model (migration 0007)
//!
//! - A constraint belongs to one member of one household. The handoff spec
//!   referenced a surrogate `household_members.id`; the real table has the
//!   natural key `(household_id, uid)` (migration 0006), so the foreign key is
//!   composite instead. No second identity is added.
//! - The severity is [`Severity`] from `sazn-safety`, the closed HCS enum.
//!   `kind` stores its serde name and `severity` its rank (0 `preference` ..
//!   5 `medical`); a database check keeps the two columns agreeing.
//! - The allergen is a `sazn_kkg::Allergen` code. The endpoints validate it
//!   against the closed set; the KKG stays the only source of allergen
//!   knowledge.
//!
//! # Freshness (the Verified Cook gate)
//!
//! [`constraints_snapshot_at`] is `MAX(modified_at)` over a household's
//! constraints, the newest change. An evaluation records the value it read in
//! `recipes.constraints_snapshot_at` ([`record_evaluation_snapshot`]); a cook
//! is refused when the current value is newer (see
//! [`crate::verified_cooks`]). Absence of proof is not proof: when a
//! constraint exists and the evaluation carries no snapshot, the evaluation is
//! stale.
//!
//! # Access
//!
//! A member reads and replaces its own constraints; the household owner
//! administers the members of its household ([`list`], [`set`]). A non-owner
//! acting on another member gets `403 HOUSEHOLD_OWNER_ONLY`, and a caller
//! outside the household gets the same `404` as a missing household, so the
//! answer never hints that the member exists (the convention of
//! [`crate::households`]).
//!
//! Constraints are health data (special category, PRIVACY.md): they are never
//! logged, they cascade with the member on account deletion, and the account
//! export carries the caller's own rows.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use sazn_kkg::Allergen;
use sazn_safety::Severity;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::households::{normalize_uid, HOUSEHOLD_OWNER_ONLY, ROLE_OWNER};
use crate::state::AppState;

/// Most constraints one member may declare.
///
/// A person can be allergic to the 14 EU allergens at several severities, so
/// the bound is generous; it only keeps one request from inserting an
/// unbounded set.
pub const MAX_CONSTRAINTS_PER_MEMBER: usize = 64;

/// One stored constraint, display-safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConstraintView {
    /// Row UUID.
    pub id: Uuid,
    /// HCS severity code (`preference` .. `medical`).
    pub severity: String,
    /// Numeric HCS rank, 0 (least severe) to 5 (most severe).
    pub severity_rank: i16,
    /// Allergen code, when the constraint names one.
    pub allergen: Option<String>,
    /// When it was declared, seconds since the Unix epoch.
    pub created_at_epoch_s: i64,
    /// When it last changed, seconds since the Unix epoch.
    pub modified_at_epoch_s: i64,
}

/// Every constraint of one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConstraintsView {
    /// The member they belong to (OIDC subject).
    pub member_uid: String,
    /// Most severe first (HCS resolution order).
    pub constraints: Vec<ConstraintView>,
}

/// One constraint of a replacement request.
#[derive(Debug, Clone, Deserialize)]
pub struct ConstraintInput {
    /// HCS severity; the closed enum rejects any other name.
    pub severity: Severity,
    /// Allergen code. Required for restrictions (`diet`, `intolerance`,
    /// `allergy`, `medical`), optional for taste.
    pub allergen: Option<String>,
}

/// Body of a replace request: the member's complete new set.
#[derive(Debug, Clone, Deserialize)]
pub struct SetConstraintsRequest {
    /// The whole set; an empty list removes every constraint.
    pub constraints: Vec<ConstraintInput>,
}

/// Reads one member's constraints (`GET
/// /api/households/members/{uid}/constraints`).
///
/// # Errors
///
/// Returns `400` for an empty or oversized uid, `403 HOUSEHOLD_OWNER_ONLY`
/// when a non-owner targets another member, `404` when the caller has no
/// household or the target is not a member of it, and `503` when Postgres is
/// unreachable.
pub async fn list(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(target): Path<String>,
) -> Result<Json<ConstraintsView>, AppError> {
    let target = normalize_uid(&target)?;
    let mut conn = state.db.acquire().await?;
    let household_id = authorized_member(&mut conn, &subject, &target, false).await?;
    let constraints = load(&mut conn, household_id, &target).await?;
    Ok(Json(ConstraintsView {
        member_uid: target,
        constraints,
    }))
}

/// Replaces one member's constraints (`PUT
/// /api/households/members/{uid}/constraints`).
///
/// The set is replaced atomically. An identical set is a no-op, so repeating
/// the request does not invalidate evaluations. Every change moves
/// `modified_at` forward, which makes stored evaluations stale (the
/// Verified Cook gate then refuses them until re-evaluation).
///
/// # Errors
///
/// Returns `400` for a malformed body, an empty or oversized uid, more than
/// [`MAX_CONSTRAINTS_PER_MEMBER`] constraints, an allergen outside the closed
/// KKG set, or a restriction without an allergen; `403 HOUSEHOLD_OWNER_ONLY`
/// when a non-owner targets another member; `404` when the caller has no
/// household or the target is not a member of it; and `503` when Postgres is
/// unreachable.
pub async fn set(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(target): Path<String>,
    payload: Result<Json<SetConstraintsRequest>, JsonRejection>,
) -> Result<Json<ConstraintsView>, AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let target = normalize_uid(&target)?;
    let requested = normalize_constraints(&request.constraints)?;
    let mut tx = state.db.begin().await?;
    let household_id = authorized_member(&mut tx, &subject, &target, true).await?;
    let current = load(&mut tx, household_id, &target).await?;
    let unchanged = current.len() == requested.len()
        && requested.iter().all(|(severity, allergen)| {
            current
                .iter()
                .any(|row| row.severity == severity_code(*severity) && row.allergen == *allergen)
        });
    if !unchanged {
        sqlx::query("DELETE FROM member_constraints WHERE household_id = $1 AND member_uid = $2")
            .bind(household_id)
            .bind(&target)
            .execute(&mut *tx)
            .await?;
        for (severity, allergen) in &requested {
            sqlx::query(
                "INSERT INTO member_constraints \
                 (id, household_id, member_uid, kind, allergen, severity) \
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(Uuid::new_v4())
            .bind(household_id)
            .bind(&target)
            .bind(severity_code(*severity))
            .bind(allergen.as_deref())
            .bind(severity_rank(*severity))
            .execute(&mut *tx)
            .await?;
        }
    }
    let constraints = load(&mut tx, household_id, &target).await?;
    tx.commit().await?;
    Ok(Json(ConstraintsView {
        member_uid: target,
        constraints,
    }))
}

/// The newest constraint change of one household, or `None` without any.
///
/// This is the value an evaluation must record, read in the same snapshot
/// that loaded the constraints (never after computing the verdict: a change
/// in between would be stamped as seen).
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn constraints_snapshot_at(
    pool: &PgPool,
    household_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("SELECT MAX(modified_at) FROM member_constraints WHERE household_id = $1")
        .bind(household_id)
        .fetch_one(pool)
        .await
}

/// Records the constraint snapshot an evaluation was computed from.
///
/// Call it in the same transaction that stores `recipes.safety_evaluation`,
/// with the value [`constraints_snapshot_at`] returned from the snapshot that
/// loaded the constraints (or the maximum `modified_at` of exactly the rows
/// loaded). `executor` accepts both a pool and a transaction's connection.
/// Returns whether the recipe existed.
///
/// The caller is
/// [`crate::safety_evaluation::evaluate_and_store`]: the evaluate endpoint
/// writes the verdict, its versions and this snapshot in one transaction, so a
/// stored evaluation always carries the constraints it actually read. The
/// Verified Cook gate reads the column and refuses an evaluation older than
/// the current maximum.
///
/// # Errors
///
/// Returns [`sqlx::Error`] when Postgres fails.
pub async fn record_evaluation_snapshot<'e, E>(
    executor: E,
    recipe_id: Uuid,
    snapshot_at: Option<DateTime<Utc>>,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let done = sqlx::query("UPDATE recipes SET constraints_snapshot_at = $2 WHERE id = $1")
        .bind(recipe_id)
        .bind(snapshot_at)
        .execute(executor)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Whether an evaluation is at least as new as the constraints it claims to
/// describe.
///
/// `None` on either side is never fresh: an unknown snapshot or an unknown
/// current state is absence of proof, and absence of proof is not proof. A
/// household without any constraint has nothing to compare; callers that know
/// that use [`constraints_gate_passes`] instead.
#[must_use]
pub fn constraints_are_fresh(
    evaluated: Option<DateTime<Utc>>,
    current: Option<DateTime<Utc>>,
) -> bool {
    match (evaluated, current) {
        (Some(evaluated), Some(current)) => evaluated >= current,
        _ => false,
    }
}

/// The Verified Cook gate over constraints.
///
/// With no constraint in the household there is nothing an evaluation could
/// have missed, so the gate passes. With constraints, the evaluation must
/// carry a snapshot at least as new as the newest change
/// ([`constraints_are_fresh`]). Deleting constraints cannot make an old
/// evaluation unsafe - it was computed under more restrictions - so a snapshot
/// newer than the current maximum is accepted.
#[must_use]
pub fn constraints_gate_passes(
    evaluated: Option<DateTime<Utc>>,
    current: Option<DateTime<Utc>>,
) -> bool {
    match current {
        None => true,
        Some(current) => constraints_are_fresh(evaluated, Some(current)),
    }
}

/// Validates and normalizes a requested set.
///
/// - An allergen must be one of the 14 codes of the closed KKG set (trimmed,
///   lowercased to the canonical code).
/// - A restriction (`diet`, `intolerance`, `allergy`, `medical`) must name an
///   allergen: the HCS can only enforce what it can name, and storing an
///   unenforceable restriction would let it verify a cook it never checked.
/// - Taste (`preference`, `dislike`) may omit it; it never changes a verdict.
/// - Duplicates collapse to one constraint, in first-seen order.
fn normalize_constraints(
    requested: &[ConstraintInput],
) -> Result<Vec<(Severity, Option<String>)>, AppError> {
    if requested.len() > MAX_CONSTRAINTS_PER_MEMBER {
        return Err(AppError::BadRequest {
            detail: format!("at most {MAX_CONSTRAINTS_PER_MEMBER} constraints per member"),
        });
    }
    let mut normalized: Vec<(Severity, Option<String>)> = Vec::with_capacity(requested.len());
    for constraint in requested {
        let allergen = match &constraint.allergen {
            Some(raw) => {
                let code = raw.trim().to_ascii_lowercase();
                let known = Allergen::ALL
                    .iter()
                    .find(|allergen| allergen.code() == code)
                    .ok_or_else(|| AppError::BadRequest {
                        detail: "unknown allergen: use one of the 14 EU allergen codes".to_owned(),
                    })?;
                Some(known.code().to_owned())
            }
            None => None,
        };
        if constraint.severity.is_restriction() && allergen.is_none() {
            return Err(AppError::BadRequest {
                detail: format!(
                    "a {} constraint needs an allergen: the engine cannot enforce a \
                     restriction it cannot name",
                    severity_code(constraint.severity)
                ),
            });
        }
        let pair = (constraint.severity, allergen);
        if !normalized.contains(&pair) {
            normalized.push(pair);
        }
    }
    Ok(normalized)
}

/// Authorizes `caller` to act on `target`'s constraints; returns the
/// household id.
///
/// A caller without a household gets `404` (same as a missing one), a target
/// outside the caller's household gets `404` (never a hint that it exists),
/// and a non-owner acting on another member gets
/// `403 HOUSEHOLD_OWNER_ONLY`. `lock_target` serializes concurrent replaces of
/// one member by locking its membership row.
async fn authorized_member(
    conn: &mut PgConnection,
    caller: &str,
    target: &str,
    lock_target: bool,
) -> Result<Uuid, AppError> {
    let caller_row = sqlx::query("SELECT household_id, role FROM household_members WHERE uid = $1")
        .bind(caller)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(AppError::NotFound)?;
    let household_id: Uuid = caller_row.try_get("household_id")?;
    let role: String = caller_row.try_get("role")?;
    let target_query = if lock_target {
        "SELECT 1 FROM household_members WHERE household_id = $1 AND uid = $2 FOR UPDATE"
    } else {
        "SELECT 1 FROM household_members WHERE household_id = $1 AND uid = $2"
    };
    let target_exists = sqlx::query(target_query)
        .bind(household_id)
        .bind(target)
        .fetch_optional(&mut *conn)
        .await?
        .is_some();
    if !target_exists {
        return Err(AppError::NotFound);
    }
    if caller != target && role != ROLE_OWNER {
        return Err(AppError::Forbidden {
            code: HOUSEHOLD_OWNER_ONLY,
            detail: "only the household owner can change another member's constraints".to_owned(),
        });
    }
    Ok(household_id)
}

/// One member's stored constraints, most severe first.
async fn load(
    conn: &mut PgConnection,
    household_id: Uuid,
    member: &str,
) -> Result<Vec<ConstraintView>, AppError> {
    let rows = sqlx::query(
        "SELECT id, kind, severity, allergen, \
         EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s, \
         EXTRACT(EPOCH FROM modified_at)::bigint AS modified_at_epoch_s \
         FROM member_constraints WHERE household_id = $1 AND member_uid = $2 \
         ORDER BY severity DESC, allergen NULLS LAST, id",
    )
    .bind(household_id)
    .bind(member)
    .fetch_all(conn)
    .await?;
    let mut constraints = Vec::with_capacity(rows.len());
    for row in rows {
        constraints.push(ConstraintView {
            id: row.try_get("id")?,
            severity: row.try_get("kind")?,
            severity_rank: row.try_get("severity")?,
            allergen: row.try_get("allergen")?,
            created_at_epoch_s: row.try_get("created_at_epoch_s")?,
            modified_at_epoch_s: row.try_get("modified_at_epoch_s")?,
        });
    }
    Ok(constraints)
}

/// Stable code of a severity, matching its serde name (tested).
const fn severity_code(severity: Severity) -> &'static str {
    match severity {
        Severity::Preference => "preference",
        Severity::Dislike => "dislike",
        Severity::Diet => "diet",
        Severity::Intolerance => "intolerance",
        Severity::Allergy => "allergy",
        Severity::Medical => "medical",
    }
}

/// Numeric HCS rank of a severity, 0 (least) to 5 (most).
const fn severity_rank(severity: Severity) -> i16 {
    match severity {
        Severity::Preference => 0,
        Severity::Dislike => 1,
        Severity::Diet => 2,
        Severity::Intolerance => 3,
        Severity::Allergy => 4,
        Severity::Medical => 5,
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use sazn_safety::Severity;

    use super::{
        constraints_are_fresh, constraints_gate_passes, normalize_constraints, severity_code,
        severity_rank, ConstraintInput,
    };

    const AT: i64 = 1_700_000_000;

    /// One instant, with optional nanoseconds.
    fn at(seconds: i64, nanos: u32) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp(seconds, nanos)
    }

    #[test]
    fn freshness_never_passes_on_absent_proof() {
        type FreshnessCase = (Option<DateTime<Utc>>, Option<DateTime<Utc>>, bool);
        let cases: &[FreshnessCase] = &[
            // Unknown on either side: no proof.
            (None, None, false),
            (None, at(AT, 0), false),
            (at(AT, 0), None, false),
            // The evaluation saw the newest change.
            (at(AT, 0), at(AT, 0), true),
            // A newer evaluation is still valid (over-cautious, never unsafe).
            (at(AT + 1, 0), at(AT, 0), true),
            // A change after the evaluation: stale.
            (at(AT, 0), at(AT + 1, 0), false),
            // Sub-second precision counts: same second, newer nanosecond.
            (at(AT, 0), at(AT, 1), false),
        ];
        for (evaluated, current, fresh) in cases {
            assert_eq!(
                constraints_are_fresh(*evaluated, *current),
                *fresh,
                "{evaluated:?} / {current:?}"
            );
        }
    }

    #[test]
    fn the_gate_is_vacuous_without_constraints_and_strict_with_them() {
        // No constraint exists: nothing an evaluation could have missed.
        assert!(constraints_gate_passes(None, None));
        assert!(constraints_gate_passes(at(AT, 0), None));
        // A constraint exists: only a snapshot at least as new passes.
        assert!(!constraints_gate_passes(None, at(AT, 0)));
        assert!(constraints_gate_passes(at(AT, 0), at(AT, 0)));
        assert!(!constraints_gate_passes(at(AT, 0), at(AT + 1, 0)));
    }

    #[test]
    fn severity_codes_and_ranks_agree_with_the_closed_enum() {
        // The enum is the only source: rank is its resolution order reversed
        // (most severe first there, 5 = most severe here).
        for (rank, severity) in Severity::RESOLUTION_ORDER.iter().rev().enumerate() {
            assert_eq!(
                severity_rank(*severity),
                i16::try_from(rank).unwrap_or_default(),
                "{severity:?}"
            );
            assert_eq!(
                serde_json::to_value(severity)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                severity_code(*severity),
                "{severity:?}"
            );
        }
        // Traces only warn for the two most severe levels (Allergy, Medical):
        // the hierarchy and the trace rule cannot drift apart.
        for severity in Severity::RESOLUTION_ORDER {
            assert_eq!(
                severity.warns_on_traces(),
                severity_rank(severity) >= severity_rank(Severity::Allergy),
                "{severity:?}"
            );
        }
    }

    fn input(severity: Severity, allergen: Option<&str>) -> ConstraintInput {
        ConstraintInput {
            severity,
            allergen: allergen.map(str::to_owned),
        }
    }

    #[test]
    fn normalization_keeps_the_hcs_enforceable() {
        // A restriction without an allergen is refused, never stored blind.
        assert!(normalize_constraints(&[input(Severity::Allergy, None)]).is_err());
        assert!(normalize_constraints(&[input(Severity::Diet, None)]).is_err());
        // Taste may omit it: it never changes a verdict.
        assert_eq!(
            normalize_constraints(&[input(Severity::Dislike, None)]).ok(),
            Some(vec![(Severity::Dislike, None)])
        );
        // The allergen is canonicalized and must be in the closed set.
        assert_eq!(
            normalize_constraints(&[input(Severity::Allergy, Some(" Crustaceans "))]).ok(),
            Some(vec![(Severity::Allergy, Some("crustaceans".to_owned()))])
        );
        assert!(normalize_constraints(&[input(Severity::Allergy, Some("kryptonite"))]).is_err());
        // Duplicates collapse, in first-seen order.
        assert_eq!(
            normalize_constraints(&[
                input(Severity::Allergy, Some("milk")),
                input(Severity::Allergy, Some("milk")),
                input(Severity::Diet, Some("gluten")),
            ])
            .ok(),
            Some(vec![
                (Severity::Allergy, Some("milk".to_owned())),
                (Severity::Diet, Some("gluten".to_owned())),
            ])
        );
    }
}
