//! Verified Cooks: the server owns the fact that an account cooked a recipe.
//!
//! SOCIAL.md §1.2 defines a Verified Cook as `completed AND (every member
//! SAFE) AND feedback_present AND household`. The review gate (`POST
//! /api/reviews`, DESIGN A.5.3: only whoever has a Verified Cook may rate)
//! asks this module; the UI only renders the answer.
//!
//! What the server checks when it records one:
//!
//! - the caller is a member of the recipe's household
//!   (`household_members`, migration 0006). Membership is the access check,
//!   so a non-member gets the same `404` as a missing recipe and the answer
//!   never hints that it exists;
//! - the cook session named by the request belongs to the caller, matches the
//!   recipe, and is completed with feedback (both read from the stored
//!   session, never from the request body);
//! - the recipe belongs to a household (`recipes.household_id`), and the
//!   pseudonymous reference is derived from that household with the caller
//!   as per-user salt - never the id in clear;
//! - the stored safety evaluation exists and every member is `SAFE`
//!   ([`sazn_proto::SafetyEvaluation::all_members_safe`]), which excludes both
//!   `WARNING` and `UNKNOWN`;
//! - the evaluation is attributed to exactly the current household members:
//!   each verdict carries a pseudonymous member reference
//!   ([`crate::households::member_ref`], a hash of household id and account
//!   id, never the account id in clear), and the multiset of references must
//!   equal the current `household_members` set. A member added, removed or
//!   swapped after the evaluation refuses the cook (`409 COOK_NOT_VERIFIED`);
//! - the evaluation does not predate the household data it claims to describe:
//!   its `evaluated_at_epoch_s` must not be older than the newest
//!   `household_members` row. The exact set comparison already catches every
//!   add/remove/swap; the timestamp also catches a member who left and
//!   rejoined (same set, new row).
//! - the evaluation saw the current member constraints: `member_constraints`
//!   (migration 0007) stores every allergy, intolerance or diet of a member,
//!   and `recipes.constraints_snapshot_at` records the newest modification the
//!   evaluation read. A constraint changed after it refuses the cook
//!   (`409 COOK_NOT_VERIFIED`); see [`crate::constraints`] for the comparison.
//!
//! What it still cannot check, and why (documented, never silently trusted):
//!
//! - that the stored evaluation itself was computed with the constraints now
//!   on record: the snapshot proves *when* it read them, and the engine that
//!   would consume them is not wired to the evaluate endpoint yet. Until it
//!   is, a re-evaluation after a constraint change is required but its
//!   verdict still ignores the stored constraints - the gap is the engine
//!   wiring, not this gate.
//!
//! The account link is what the server does own: a cook always belongs to the
//! authenticated caller, and the review gate only trusts rows of the caller.
//! The `completed` and `feedback_present` facts come from the caller's
//! persisted cook session ([`crate::cook_sessions`], migration 0005), the same
//! move that made the safety verdict and the review gate server facts.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use sazn_core::num::CentiStars;
use sazn_nexus::SealedReceipt;
use sazn_proto::ReviewEligibility;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::constraints::constraints_gate_passes;
use crate::error::AppError;
use crate::households::member_ref;
use crate::state::AppState;
use crate::verified_cook_receipt::{issue, IssueError, ReceiptSealer};

/// Machine-readable code of the review gate refusal.
pub const VERIFIED_COOK_REQUIRED: &str = "VERIFIED_COOK_REQUIRED";

/// Machine-readable code of a cook refused because the recipe has no
/// household.
pub const HOUSEHOLD_REQUIRED: &str = "HOUSEHOLD_REQUIRED";

/// Machine-readable code of a cook refused because the stored evaluation is
/// missing or not all-`SAFE`.
pub const SAFETY_NOT_VERIFIED: &str = "SAFETY_NOT_VERIFIED";

/// Machine-readable code of a cook refused because its session is not
/// completed with feedback.
pub const COOK_NOT_VERIFIED: &str = "COOK_NOT_VERIFIED";

/// Machine-readable code of a cook refused because its session was already
/// attested.
pub const COOK_ALREADY_ATTESTED: &str = "COOK_ALREADY_ATTESTED";

/// Machine-readable code of a cook whose stored rows cannot fill an
/// attestation.
pub const ATTESTATION_NOT_POSSIBLE: &str = "ATTESTATION_NOT_POSSIBLE";

/// Domain separator of the household reference hash.
const HOUSEHOLD_REF_DOMAIN: &[u8] = b"sazn.household_ref.v1";

/// What the client sends when recording a cook.
///
/// It cannot claim anything: `completed` and `feedback_present` are read from
/// the named cook session, and the safety verdict from the stored evaluation.
#[derive(Debug, Clone, Deserialize)]
pub struct VerifiedCookRequest {
    /// Recipe that was cooked.
    pub recipe_id: Uuid,
    /// Persisted cook session the facts come from.
    pub cook_session_id: Uuid,
    /// Post-cook rating in centi-stars (`100` = one star, `500` = five).
    pub rating_centi: u16,
}

/// Confirmation of one recorded cook.
///
/// The receipt fields are present only when a sealer is configured: they are
/// the identifiers of the attestation `NexusZT` sealed, so an offline client
/// can fetch and verify the bundle. Without a sealer the cook is recorded
/// unsealed and they are omitted - never defaulted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifiedCookResponse {
    /// Record UUID.
    pub id: Uuid,
    /// Recipe it attests.
    pub recipe_id: Uuid,
    /// The review gate is open for this account and recipe.
    pub can_review: bool,
    /// Full lowercase hex id of the sealed receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt_id_hex: Option<String>,
    /// Leaf position of the receipt in the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaf_index: Option<u64>,
    /// Number of leaves the checkpoint commits to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_size: Option<u64>,
}

impl VerifiedCookResponse {
    /// A cook recorded without a sealed receipt (no sealer configured).
    fn unsealed(id: Uuid, recipe_id: Uuid) -> Self {
        Self {
            id,
            recipe_id,
            can_review: true,
            receipt_id_hex: None,
            leaf_index: None,
            tree_size: None,
        }
    }

    /// A cook whose attestation the sidecar sealed.
    fn sealed(id: Uuid, recipe_id: Uuid, sealed: &SealedReceipt) -> Self {
        Self {
            id,
            recipe_id,
            can_review: true,
            receipt_id_hex: Some(sealed.receipt_id_hex()),
            leaf_index: Some(sealed.leaf_index),
            tree_size: Some(sealed.tree_size),
        }
    }
}

/// Whether `uid` has a Verified Cook of `recipe_id`.
///
/// This is the review gate: it requires the full SOCIAL.md §1.2 conditions on
/// the stored row, so a half-recorded cook never unlocks a review.
///
/// # Errors
///
/// Returns [`AppError::Database`] when Postgres fails.
pub async fn has_verified_cook(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
) -> Result<bool, AppError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
           SELECT 1 FROM verified_cooks \
           WHERE uid = $1 AND recipe_id = $2 \
             AND completed AND all_members_safe AND feedback_present)",
    )
    .bind(uid)
    .bind(recipe_id)
    .fetch_one(pool)
    .await?;
    Ok(exists)
}

/// Server-owned review eligibility of `recipe_id` for `uid`.
///
/// The reference is the canonical UUID text of the recipe: the only recipe
/// identity the server has. `sazn-core`'s numeric `RecipeId` and
/// `recipes.id` have not converged yet (migration 0003's note).
///
/// # Errors
///
/// Returns [`AppError::Database`] when Postgres fails.
pub async fn review_eligibility(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
) -> Result<ReviewEligibility, AppError> {
    Ok(ReviewEligibility {
        recipe_ref: recipe_id.to_string(),
        can_review: has_verified_cook(pool, uid, recipe_id).await?,
    })
}

/// Records one Verified Cook (`POST /api/verified-cooks`).
///
/// When the deployment configures a receipt sealer (`SAZN_NEXUS_TOKEN`), the
/// cook is recorded by [`issue`], which re-validates every fact from the
/// database and seals the attestation through `NexusZT`, and the response
/// carries the sealed receipt identifiers. Without a sealer the cook is
/// recorded unsealed, exactly as before, and the response omits them
/// (see [`crate::verified_cook_receipt`] for the documented degradation).
///
/// # Errors
///
/// Returns `400` for a malformed body or a rating out of range; `401` without
/// a valid token; `403` when the recipe has no household or its evaluation is
/// not all-`SAFE`; `404` when the account, the caller's recipe, the caller's
/// membership or the caller's cook session does not exist; `409
/// COOK_NOT_VERIFIED` when the session is not completed with feedback or the
/// evaluation does not describe the current household; `409
/// COOK_ALREADY_ATTESTED` when the session was already attested; `502`/`503`/
/// `504` when the sealer fails; and `503` when Postgres is unreachable.
pub async fn create_verified_cook(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<VerifiedCookRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<VerifiedCookResponse>), AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let response = match state.sealer.as_deref() {
        Some(sealer) => issue_and_record(&state.db, &subject, &request, sealer).await?,
        None => record(&state.db, &subject, &request).await?,
    };
    tracing::info!(
        uid = %subject,
        recipe_id = %request.recipe_id,
        sealed = response.receipt_id_hex.is_some(),
        "verified cook recorded"
    );
    Ok((StatusCode::CREATED, Json(response)))
}

/// Records a Verified Cook by issuing its sealed receipt.
///
/// [`issue`] owns every check: the session is completed, the stored
/// evaluation is all-`SAFE` and describes the current household, the caller
/// is one of its members, the constraints are fresh and the feedback rating
/// exists. The request rating is validated for shape only: the attested
/// rating is the one stored with the session's feedback, a server fact.
async fn issue_and_record(
    pool: &PgPool,
    uid: &str,
    request: &VerifiedCookRequest,
    sealer: &dyn ReceiptSealer,
) -> Result<VerifiedCookResponse, AppError> {
    CentiStars::new(request.rating_centi).map_err(|_| AppError::BadRequest {
        detail: format!(
            "rating_centi must be an integer between 0 and {}",
            CentiStars::MAX
        ),
    })?;
    let issued = issue(
        pool,
        uid,
        request.recipe_id,
        request.cook_session_id,
        sealer,
    )
    .await
    .map_err(issue_error)?;
    Ok(VerifiedCookResponse::sealed(
        issued.verified_cook_id,
        request.recipe_id,
        &issued.sealed,
    ))
}

/// Maps a refused or failed issuance to the endpoint's problem document.
///
/// Safety and cook refusals reuse the codes the unsealed path already
/// returns, so the endpoint's contract does not change with the deployment's
/// sealer configuration. The sidecar's own message is never disclosed.
fn issue_error(error: IssueError) -> AppError {
    match error {
        IssueError::NotCompleted => AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the cook session is not completed: a Verified Cook is a finished cook"
                .to_owned(),
        },
        IssueError::NotAllSafe => AppError::Forbidden {
            code: SAFETY_NOT_VERIFIED,
            detail: "the stored evaluation is missing or not every member is SAFE".to_owned(),
        },
        IssueError::MembershipChanged => AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the stored evaluation does not describe the current household members"
                .to_owned(),
        },
        IssueError::ConstraintsChanged => AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "a member constraint changed after the stored evaluation".to_owned(),
        },
        IssueError::NoFeedback => AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the cook session has no feedback rating".to_owned(),
        },
        IssueError::AlreadyAttested => already_attested(),
        // The recipe is addressed through the caller's own session; a
        // non-member is told nothing more than a missing resource.
        IssueError::NotAMember => AppError::NotFound,
        IssueError::NotSealed(nexus) => AppError::Nexus(nexus),
        IssueError::NotAttestable => AppError::Forbidden {
            code: ATTESTATION_NOT_POSSIBLE,
            detail: "the stored rows cannot fill a Verified Cook attestation".to_owned(),
        },
        IssueError::Database(error) => AppError::Database(error),
    }
}

/// Stores one Verified Cook of `uid` and returns the confirmation.
///
/// This is the unsealed path, used when no receipt sealer is configured: the
/// row is recorded without a cryptographic attestation and the response has
/// no receipt fields.
///
/// # Errors
///
/// Returns [`AppError::BadRequest`] for a rating out of range,
/// [`AppError::Conflict`] when the named cook session is not completed with
/// feedback, when the stored evaluation does not describe the current
/// household members or predates a household change (`COOK_NOT_VERIFIED`), or
/// when the session was already attested, [`AppError::Forbidden`] when the
/// recipe has no household or the stored evaluation is not all-`SAFE` for
/// every member, [`AppError::NotFound`] when the account, the recipe (or the
/// caller's membership in its household) or the caller's session does not
/// exist, and [`AppError::Database`] when Postgres fails.
pub async fn record(
    pool: &PgPool,
    uid: &str,
    request: &VerifiedCookRequest,
) -> Result<VerifiedCookResponse, AppError> {
    let account_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE uid = $1)")
            .bind(uid)
            .fetch_one(pool)
            .await?;
    if !account_exists {
        return Err(AppError::NotFound);
    }
    let rating = CentiStars::new(request.rating_centi).map_err(|_| AppError::BadRequest {
        detail: format!(
            "rating_centi must be an integer between 0 and {}",
            CentiStars::MAX
        ),
    })?;
    let rating_centi = i16::try_from(rating.value()).map_err(|_| AppError::BadRequest {
        detail: "rating_centi does not fit the stored column".to_owned(),
    })?;
    let facts = session_facts(pool, uid, request).await?;
    if !facts.completed || !facts.feedback_present {
        return Err(AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the cook session must be completed with feedback: a Verified Cook \
                     is a finished cook with feedback"
                .to_owned(),
        });
    }
    let household_id = verified_household(pool, uid, request.recipe_id).await?;
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO verified_cooks \
         (id, recipe_id, uid, household_ref, all_members_safe, rating_centi, \
          completed, feedback_present, cook_session_id) \
         VALUES ($1, $2, $3, $4, true, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(request.recipe_id)
    .bind(uid)
    .bind(household_ref(household_id, uid))
    .bind(rating_centi)
    .bind(facts.completed)
    .bind(facts.feedback_present)
    .bind(request.cook_session_id)
    .execute(pool)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => return Err(already_attested()),
        // The unique index on cook_session_id refuses a replay of a session.
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            return Err(already_attested());
        }
        Err(error) => return Err(error.into()),
    }
    Ok(VerifiedCookResponse::unsealed(id, request.recipe_id))
}

/// Checks that `uid` belongs to the recipe's household and that the stored
/// evaluation verifies exactly that household; returns the household id.
///
/// The recipe is addressable by any member of its household; membership here
/// is the access check, so a non-member gets the same `404` as a missing
/// recipe. One statement reads the recipe, its household members, the newest
/// membership instant and the newest constraint instant from a single
/// snapshot, so the evaluation is compared against one consistent household
/// state.
///
/// # Errors
///
/// [`AppError::NotFound`] when the recipe is missing or the caller is not a
/// member, [`AppError::Forbidden`] for a missing household or a stored
/// evaluation that is absent or not all-`SAFE`, and [`AppError::Conflict`]
/// when the evaluation does not describe the current household, predates it,
/// or predates a member constraint change.
async fn verified_household(pool: &PgPool, uid: &str, recipe_id: Uuid) -> Result<Uuid, AppError> {
    let row = sqlx::query(
        "SELECT r.household_id, r.safety_evaluation, r.constraints_snapshot_at, \
           (SELECT MAX(mc.modified_at) FROM member_constraints mc \
             WHERE mc.household_id = r.household_id) AS constraints_modified_at, \
           ARRAY(SELECT m.uid FROM household_members m \
                  WHERE m.household_id = r.household_id ORDER BY m.uid) AS member_uids, \
           COALESCE((SELECT MAX(EXTRACT(EPOCH FROM m.created_at)::bigint) \
                       FROM household_members m \
                      WHERE m.household_id = r.household_id), 0) AS latest_join_epoch_s \
         FROM recipes r WHERE r.id = $1 AND r.deleted_at IS NULL",
    )
    .bind(recipe_id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let household_id: Option<Uuid> = row.try_get("household_id")?;
    let Some(household_id) = household_id else {
        return Err(AppError::Forbidden {
            code: HOUSEHOLD_REQUIRED,
            detail: "the recipe has no household and a Verified Cook needs one".to_owned(),
        });
    };
    let member_uids: Vec<String> = row.try_get("member_uids")?;
    if !member_uids.iter().any(|member| member == uid) {
        return Err(AppError::NotFound);
    }
    let member_refs: Vec<[u8; 32]> = member_uids
        .iter()
        .map(|member| member_ref(household_id, member))
        .collect();
    let latest_join_epoch_s: i64 = row.try_get("latest_join_epoch_s")?;
    let constraints_snapshot_at: Option<DateTime<Utc>> = row.try_get("constraints_snapshot_at")?;
    let constraints_modified_at: Option<DateTime<Utc>> = row.try_get("constraints_modified_at")?;
    let evaluation: Option<serde_json::Value> = row.try_get("safety_evaluation")?;
    match evaluation_gate(
        evaluation.as_ref(),
        &member_refs,
        latest_join_epoch_s,
        constraints_snapshot_at,
        constraints_modified_at,
    ) {
        EvaluationGate::Verified => Ok(household_id),
        EvaluationGate::NotSafe => Err(AppError::Forbidden {
            code: SAFETY_NOT_VERIFIED,
            detail: "the stored evaluation is missing or not every member is SAFE".to_owned(),
        }),
        EvaluationGate::NeedsReevaluation => Err(AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the stored evaluation does not describe the current household \
                     members, predates a household change or predates a member \
                     constraint change: re-evaluate before attesting the cook"
                .to_owned(),
        }),
    }
}

/// The facts a Verified Cook reads from the caller's persisted session.
struct SessionFacts {
    /// The server accepted the completion of the cook.
    completed: bool,
    /// The cook recorded feedback.
    feedback_present: bool,
}

/// Loads the facts of the session named by `request`, scoped to the caller
/// and the recipe.
///
/// Another account's session, or one of another recipe, is indistinguishable
/// from a missing one (`404`), so the answer never hints that it exists.
async fn session_facts(
    pool: &PgPool,
    uid: &str,
    request: &VerifiedCookRequest,
) -> Result<SessionFacts, AppError> {
    let row = sqlx::query(
        "SELECT completed_at IS NOT NULL AS completed, feedback_present \
         FROM cook_sessions WHERE id = $1 AND uid = $2 AND recipe_id = $3",
    )
    .bind(request.cook_session_id)
    .bind(uid)
    .bind(request.recipe_id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(SessionFacts {
        completed: row.try_get("completed")?,
        feedback_present: row.try_get("feedback_present")?,
    })
}

/// The typed refusal of a session attested twice.
fn already_attested() -> AppError {
    AppError::Conflict {
        code: COOK_ALREADY_ATTESTED,
        detail: "this cook session already produced a Verified Cook".to_owned(),
    }
}

/// Outcome of comparing a stored evaluation with the current household.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EvaluationGate {
    /// All members `SAFE`, attributed to exactly the current members, and not
    /// older than the household data it was computed from.
    Verified,
    /// Absent, unreadable, empty household, or some member is not `SAFE`
    /// (`WARNING`/`UNKNOWN` never verify a cook).
    NotSafe,
    /// All `SAFE`, but computed for another member set or before a household
    /// change: only a new evaluation can verify a cook.
    NeedsReevaluation,
}

/// Parses a stored evaluation document; `None` when absent or unreadable.
pub(crate) fn stored_evaluation(
    evaluation: Option<&serde_json::Value>,
) -> Option<sazn_proto::SafetyEvaluation> {
    evaluation
        .cloned()
        .and_then(|value| serde_json::from_value::<sazn_proto::SafetyEvaluation>(value).ok())
}

/// Whether the evaluation was computed for exactly `member_refs` (ADR-0020).
///
/// The comparison is exact, not cardinality: every verdict must carry a
/// member reference and the multiset of references must equal `member_refs`,
/// so a same-size swap, an addition, a removal or a duplicated verdict all
/// refuse. A verdict without identity (a legacy evaluation) never matches.
pub(crate) fn member_set_matches(
    evaluation: &sazn_proto::SafetyEvaluation,
    member_refs: &[[u8; 32]],
) -> bool {
    let mut evaluated: Vec<[u8; 32]> = Vec::with_capacity(evaluation.by_member.len());
    for member in &evaluation.by_member {
        let Some(reference) = member.member_ref else {
            return false;
        };
        evaluated.push(reference);
    }
    let mut expected = member_refs.to_vec();
    expected.sort_unstable();
    evaluated.sort_unstable();
    evaluated == expected
}

/// Whether a stored evaluation is all-`SAFE` for exactly the current members
/// and newer than their newest membership row and constraint change.
///
/// The identity comparison is [`member_set_matches`]. `latest_join_epoch_s`
/// is the newest `household_members.created_at`: an evaluation produced before
/// it may describe an older membership even when the set matches again (a
/// member who left and rejoined). Timestamps have second granularity, so an
/// evaluation and a membership row in the same second are treated as ordered
/// (the evaluation is accepted); a same-second remove-and-rejoin keeps the
/// same member set and the same constraints, so it changes nothing the
/// evaluation saw.
///
/// `constraints_snapshot_at` is the newest constraint modification the
/// evaluation read, and `constraints_modified_at` the current one; the
/// comparison is [`constraints_gate_passes`], at full timestamp precision (a
/// change in the same second still refuses).
fn evaluation_gate(
    evaluation: Option<&serde_json::Value>,
    member_refs: &[[u8; 32]],
    latest_join_epoch_s: i64,
    constraints_snapshot_at: Option<DateTime<Utc>>,
    constraints_modified_at: Option<DateTime<Utc>>,
) -> EvaluationGate {
    if member_refs.is_empty() {
        return EvaluationGate::NotSafe;
    }
    let Some(evaluation) = stored_evaluation(evaluation) else {
        return EvaluationGate::NotSafe;
    };
    if !evaluation.all_members_safe() {
        return EvaluationGate::NotSafe;
    }
    if evaluation.evaluated_at_epoch_s < latest_join_epoch_s {
        return EvaluationGate::NeedsReevaluation;
    }
    if !constraints_gate_passes(constraints_snapshot_at, constraints_modified_at) {
        return EvaluationGate::NeedsReevaluation;
    }
    if member_set_matches(&evaluation, member_refs) {
        EvaluationGate::Verified
    } else {
        EvaluationGate::NeedsReevaluation
    }
}

/// Pseudonymous household reference: SHA-256 of a domain tag, the household
/// UUID bytes and the caller's uid as per-user salt (SAFETY.md section 2:
/// `SHA-256(household_id || salt_por_usuario)`). Neither id appears in clear.
fn household_ref(household_id: Uuid, uid: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(HOUSEHOLD_REF_DOMAIN);
    hasher.update(household_id.as_bytes());
    hasher.update(uid.as_bytes());
    hasher.finalize().to_vec()
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness};
    use uuid::Uuid;

    use super::{evaluation_gate, household_ref, EvaluationGate};

    const ANA: [u8; 32] = [1; 32];
    const LUIS: [u8; 32] = [2; 32];
    const MARTA: [u8; 32] = [3; 32];
    const AT: i64 = 1_700_000_000;

    fn member(member_ref: Option<[u8; 32]>, status: SafetyStatus) -> MemberVerdict {
        MemberVerdict {
            member_alias: "Ana".to_owned(),
            member_ref,
            status,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: Vec::new(),
        }
    }

    fn evaluation(
        members: &[(Option<[u8; 32]>, SafetyStatus)],
        evaluated_at_epoch_s: i64,
    ) -> SafetyEvaluation {
        SafetyEvaluation {
            by_member: members
                .iter()
                .map(|(reference, status)| member(*reference, *status))
                .collect(),
            rts: RtsLabel::Verified,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s,
            engine_version: "1.0.0".to_owned(),
        }
    }

    /// An all-`SAFE` evaluation attributed to exactly `refs`, produced at `AT`.
    fn all_safe(refs: &[[u8; 32]]) -> SafetyEvaluation {
        let members: Vec<(Option<[u8; 32]>, SafetyStatus)> = refs
            .iter()
            .map(|reference| (Some(*reference), SafetyStatus::Safe))
            .collect();
        evaluation(&members, AT)
    }

    fn stored(evaluation: &SafetyEvaluation) -> Option<serde_json::Value> {
        serde_json::to_value(evaluation).ok()
    }

    /// The gate of `evaluation` against `refs` whose newest row is `AT` and
    /// whose constraints are as given.
    fn gate_with(
        evaluation: &SafetyEvaluation,
        refs: &[[u8; 32]],
        constraints_snapshot_at: Option<DateTime<Utc>>,
        constraints_modified_at: Option<DateTime<Utc>>,
    ) -> EvaluationGate {
        evaluation_gate(
            stored(evaluation).as_ref(),
            refs,
            AT,
            constraints_snapshot_at,
            constraints_modified_at,
        )
    }

    /// The gate of `evaluation` against `refs` with no stored constraints.
    fn gate(evaluation: &SafetyEvaluation, refs: &[[u8; 32]]) -> EvaluationGate {
        gate_with(evaluation, refs, None, None)
    }

    /// One instant, with optional nanoseconds.
    fn at(seconds: i64, nanos: u32) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp(seconds, nanos)
    }

    #[test]
    fn an_evaluation_verifies_only_exactly_the_evaluated_member_set() {
        let current = [ANA, LUIS];
        // Identical set: accepted.
        assert_eq!(
            gate(&all_safe(&current), &current),
            EvaluationGate::Verified
        );
        // Same size, one member swapped (Luis out, Marta in): refused.
        assert_eq!(
            gate(&all_safe(&[ANA, MARTA]), &current),
            EvaluationGate::NeedsReevaluation
        );
        // A member removed, or one added: refused.
        assert_eq!(
            gate(&all_safe(&[ANA]), &current),
            EvaluationGate::NeedsReevaluation
        );
        assert_eq!(
            gate(&all_safe(&[ANA, LUIS, MARTA]), &current),
            EvaluationGate::NeedsReevaluation
        );
        // A duplicated verdict cannot stand in for the member it displaced.
        let duplicated = evaluation(
            &[
                (Some(ANA), SafetyStatus::Safe),
                (Some(ANA), SafetyStatus::Safe),
            ],
            AT,
        );
        assert_eq!(
            gate(&duplicated, &current),
            EvaluationGate::NeedsReevaluation
        );
        // A verdict without identity refuses: the alias is display data.
        let legacy = evaluation(
            &[(None, SafetyStatus::Safe), (Some(LUIS), SafetyStatus::Safe)],
            AT,
        );
        assert_eq!(gate(&legacy, &current), EvaluationGate::NeedsReevaluation);
    }

    #[test]
    fn warning_unknown_or_missing_evaluations_are_never_safe() {
        let current = [ANA, LUIS];
        for status in [SafetyStatus::Warning, SafetyStatus::Unknown] {
            let mixed = evaluation(&[(Some(ANA), SafetyStatus::Safe), (Some(LUIS), status)], AT);
            assert_eq!(
                gate(&mixed, &current),
                EvaluationGate::NotSafe,
                "{status:?}"
            );
        }
        // An empty household is not safe, and absent or unreadable data fails
        // closed too.
        assert_eq!(
            evaluation_gate(stored(&evaluation(&[], AT)).as_ref(), &[], AT, None, None),
            EvaluationGate::NotSafe
        );
        assert_eq!(
            evaluation_gate(None, &current, AT, None, None),
            EvaluationGate::NotSafe
        );
        assert_eq!(
            evaluation_gate(
                Some(&serde_json::json!({"members": []})),
                &current,
                AT,
                None,
                None
            ),
            EvaluationGate::NotSafe
        );
        assert_eq!(
            evaluation_gate(Some(&serde_json::json!("safe")), &current, AT, None, None),
            EvaluationGate::NotSafe
        );
    }

    #[test]
    fn an_evaluation_older_than_the_household_refuses() {
        let current = [ANA];
        // The member row is one second newer than the evaluation: the stored
        // verdict may describe an older membership, so re-evaluate.
        assert_eq!(
            evaluation_gate(
                stored(&all_safe(&current)).as_ref(),
                &current,
                AT + 1,
                None,
                None
            ),
            EvaluationGate::NeedsReevaluation
        );
        // Same second: treated as ordered (second granularity).
        assert_eq!(
            gate(&all_safe(&current), &current),
            EvaluationGate::Verified
        );
    }

    #[test]
    fn constraint_changes_after_the_evaluation_refuse() {
        let current = [ANA];
        let verdict = all_safe(&current);
        // No constraint anywhere: nothing the evaluation could have missed.
        assert_eq!(
            gate_with(&verdict, &current, None, None),
            EvaluationGate::Verified
        );
        // A constraint exists but the evaluation has no snapshot: stale.
        assert_eq!(
            gate_with(&verdict, &current, None, at(AT, 0)),
            EvaluationGate::NeedsReevaluation
        );
        // A change after the evaluation refuses, at sub-second precision too.
        assert_eq!(
            gate_with(&verdict, &current, at(AT, 0), at(AT, 1)),
            EvaluationGate::NeedsReevaluation
        );
        // The evaluation read the newest change: verified.
        assert_eq!(
            gate_with(&verdict, &current, at(AT, 0), at(AT, 0)),
            EvaluationGate::Verified
        );
        // A newer evaluation is still valid (deleting constraints only
        // relaxes what it checked).
        assert_eq!(
            gate_with(&verdict, &current, at(AT + 1, 0), at(AT, 0)),
            EvaluationGate::Verified
        );
    }

    #[test]
    fn the_household_reference_is_a_deterministic_salted_hash() {
        let household = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
        let first = household_ref(household, "user-1");
        assert_eq!(first.len(), 32);
        assert_eq!(first, household_ref(household, "user-1"));
        // The clear ids never appear in the reference.
        for clear in [household.as_bytes().as_slice(), b"user-1"] {
            assert!(!first.windows(clear.len()).any(|window| window == clear));
        }
        // Different households and different users hash differently: the
        // uid is the per-user salt.
        assert_ne!(first, household_ref(Uuid::from_u128(0x0), "user-1"));
        assert_ne!(first, household_ref(household, "user-2"));
    }
}
