//! Stored safety evaluations: the production writer of a recipe's verdict.
//!
//! `POST /api/safety/evaluate` used to be provisional: it computed and stored
//! nothing, so `recipes.safety_evaluation`, `safety_engine_version`,
//! `safety_knowledge_version`, `safety_receipt_id` (migration 0008) and
//! `constraints_snapshot_at` (migration 0007) had no writer, and
//! [`crate::verified_cook_receipt::issue`] could never attest a cook. This
//! module owns that writer.
//!
//! # Inputs, all server facts
//!
//! - The recipe is addressed by `recipes.id` and authorized here: the owner,
//!   or a member of the recipe's household. Anything else is the same `404` as
//!   a missing recipe, so the answer never hints that it exists.
//! - Ingredients and steps are read from the stored `recipes.content`
//!   document. An ingredient is a string or an object with `name`/`text`; its
//!   confidence follows the source table of `sazn-safety` (SAFETY.md section
//!   3.1) through [`sazn_safety::ConfidenceSource`], and a stored
//!   `confidence_bp`/`confidence` is trusted only inside `0..=10000`. An
//!   ingredient with no provenance gets zero confidence: absent proof is not
//!   proof, so the engine answers `Unknown`, never `Safe`.
//! - Household members and their constraints are read in one statement (one
//!   snapshot): the maximum `modified_at` of exactly the rows loaded is the
//!   value recorded in `recipes.constraints_snapshot_at`, never a value read
//!   after the verdict (a change in between must make the evaluation stale,
//!   not be stamped as seen).
//!
//! # Sealing
//!
//! With a configured receipt sealer (`SAZN_NEXUS_TOKEN`) the verdict is
//! sealed as a [`sazn_receipt::SafetyAttestation`] of
//! [`sazn_receipt::ReceiptKind::SafetyEvaluation`] and the sealed id is stored
//! in `recipes.safety_receipt_id`; the Verified Cook path links it. Without a
//! sealer the evaluation is stored unsealed, the receipt column stays `NULL`
//! and the response says so ([`RECEIPT_UNSEALED`]): a deployment without the
//! trust layer degrades visibly, never silently.
//!
//! A failing sealer is the same degradation, never an error: SAFETY.md's
//! `AuditFailureMode::Block` says a receipt that cannot be written is
//! delivered unsealed and marked as such, never as verified. The evaluation is
//! stored with a `NULL` receipt id and the response reports
//! [`RECEIPT_SEAL_FAILED`]; the sidecar's message is neither returned nor
//! logged (only the failure category is). The Verified Cook gate still refuses
//! the unsealed recipe: it requires the safety receipt id.
//!
//! # Failure and idempotency
//!
//! The seal is attempted before the write and the write is one transaction:
//! the evaluation, its versions, its constraint snapshot and (when sealing
//! succeeded) the receipt id are stored together or not at all. A failed seal
//! does not abort it - the row is stored unsealed - while a database failure
//! does. The row is updated in place, never inserted, and a recipe whose
//! stored evaluation still describes exactly the current verdict, constraints
//! snapshot and versions is reused as-is: a repeated call neither rewrites the
//! row nor seals a second receipt. A row left unsealed by a failed seal is not
//! reused while a sealer is configured: the next call retries the seal.
//!
//! A seal that succeeded but whose write failed is not lost either: the
//! sealed evaluation and its receipt id are recorded in `pending_receipts`
//! (migration 0009) right after the seal, keyed by recipe, recipe checksum and
//! constraints snapshot, and a retry that recomputes exactly the same
//! evaluation reuses that receipt instead of sealing a second leaf. The row is
//! deleted in the same transaction that stores the verdict: a write that fails
//! transiently leaves it for the retry, and one that fails for good (a
//! revision conflict or a deleted recipe) deletes it because the evaluation is
//! void with the state it described.
//!
//! What remains open, honestly: two concurrent calls can both miss the
//! pending row and both seal before one wins the recipe row; the loser's
//! receipt stays in the append-only `NexusZT` log unattributed, which proves
//! nothing false (the same residue documented by
//! [`crate::verified_cook_receipt`]). True cross-process dedupe needs the
//! gateway to deduplicate submissions, a `NexusZT` contract change this side
//! cannot make. A crash between the seal and the pending write has the same
//! residue, and so does a recipe whose content changed after a failed write:
//! its old pending row is never reused again (the checksum is part of the key)
//! and goes away with the recipe.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use sazn_core::num::ConfidenceBp;
use sazn_kkg::Allergen;
use sazn_nexus::{NexusError, SealedReceipt};
use sazn_proto as wire;
use sazn_receipt::attestation::{household_ref, sha256, SafetyAttestation, SafetyTally};
use sazn_receipt::kinds::ReceiptKind;
use sazn_safety::{
    evaluate, run_sanity, ConfidenceSource, HouseholdMember, IngredientFact, SafetyEvaluation,
    SafetyReasonCode, SafetyStatus, SanityIngredient, SanityRecipe, SanityStep, Severity,
};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::constraints::record_evaluation_snapshot;
use crate::error::AppError;
use crate::households::member_ref;
use crate::state::AppState;
use crate::verified_cook_receipt::{decode_hash_hex, ReceiptSealer};
use crate::verified_cooks::{stored_evaluation, ATTESTATION_NOT_POSSIBLE};

/// Stable code of a stored document that cannot be evaluated.
pub const EVALUATION_INPUT_UNREADABLE: &str = "EVALUATION_INPUT_UNREADABLE";

/// Stable code of a recipe changed between the read and the write.
pub const RECIPE_CHANGED: &str = "RECIPE_CHANGED";

/// Reason reported when no receipt sealer is configured: the evaluation is
/// stored unsealed and a Verified Cook receipt cannot cite it.
pub const RECEIPT_UNSEALED: &str = "NEXUSZT_NOT_CONFIGURED";

/// Reason reported when the configured sealer failed: the evaluation is
/// stored unsealed and a Verified Cook receipt cannot cite it.
pub const RECEIPT_SEAL_FAILED: &str = "SEAL_FAILED";

/// Domain separator of the member reference of a recipe with no household.
///
/// Distinct from [`crate::households::member_ref`]'s domain, so a solo
/// reference can never collide with one the Verified Cook gate derives.
const SOLO_MEMBER_REF_DOMAIN: &[u8] = b"sazn.solo_member_ref.v1";

/// One stored evaluation, as the endpoint reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluationOutcome {
    /// The stored evaluation document (the same one `recipes.safety_evaluation`
    /// holds).
    pub evaluation: wire::SafetyEvaluation,
    /// Knowledge version used to resolve ingredients.
    pub knowledge_version: String,
    /// Hex id of the receipt backing the stored evaluation, when one exists.
    pub receipt_id_hex: Option<String>,
    /// Why no receipt id is present, when none is.
    pub receipt_absent_reason: Option<&'static str>,
}

/// Evaluates one authorized recipe and stores the verdict, its versions, its
/// constraint snapshot and its sealed receipt id.
///
/// `uid` is the authenticated caller; `recipe_id` names the recipe.
///
/// A sidecar failure is not an error: per SAFETY.md's `AuditFailureMode::Block`
/// the evaluation is stored unsealed and reported with
/// [`RECEIPT_SEAL_FAILED`], never as verified. The same holds without a
/// configured sealer ([`RECEIPT_UNSEALED`]).
///
/// # Errors
///
/// Returns [`AppError::NotFound`] when the recipe is missing, deleted or not
/// visible to the caller, [`AppError::UnprocessableEntity`] when the stored
/// recipe or household document cannot be read as safety input,
/// [`AppError::Forbidden`] with [`ATTESTATION_NOT_POSSIBLE`] when a sealer is
/// configured but the recipe cannot fill an attestation,
/// [`AppError::Conflict`] with [`RECIPE_CHANGED`] when the recipe changed
/// under the evaluation, and [`AppError::Database`] when Postgres fails.
pub async fn evaluate_and_store(
    state: &AppState,
    uid: &str,
    recipe_id: Uuid,
) -> Result<EvaluationOutcome, AppError> {
    let recipe = load_recipe(&state.db, uid, recipe_id).await?;
    let parsed = parse_recipe_content(&recipe.content)?;
    let household = match recipe.household_id {
        Some(household) => Some(household),
        None => caller_household(&state.db, uid).await?,
    };
    let snapshot = match household {
        Some(household) => load_household_members(&state.db, household).await?,
        None => load_solo_member(&state.db, recipe_id, uid).await?,
    };
    let findings = sanity_findings(&parsed);
    let facts = ingredient_facts(&parsed);
    let members = engine_members(&snapshot.members);
    let engine_evaluation = evaluate(&facts, &members, &findings, snapshot.now_epoch_s);
    let knowledge_version = engine_evaluation.knowledge_version.clone();
    let evaluation = to_proto(&engine_evaluation, &snapshot.members);

    let sealer = state.sealer.as_deref();
    if let Some(stored) = reusable(&recipe, &evaluation, &knowledge_version, &snapshot, sealer) {
        let stored_receipt_hex = recipe
            .stored_receipt_id
            .as_deref()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .map(|id| hex_encode(&id));
        return Ok(outcome(
            stored,
            knowledge_version,
            stored_receipt_hex,
            Unsealed::NotConfigured,
        ));
    }

    // The seal is attempted before the write, but its failure does not
    // withhold the verdict: AuditFailureMode::Block delivers it unsealed and
    // marked, never as verified.
    let pending_key = PendingKey {
        recipe_id,
        constraints_snapshot_at: snapshot.constraints_snapshot_at,
        recipe_checksum: &recipe.checksum,
    };
    let SealStage {
        evaluation,
        receipt_id,
        unsealed,
    } = seal_stage(
        state,
        &pending_key,
        &recipe,
        evaluation,
        &knowledge_version,
        &snapshot,
        uid,
    )
    .await?;
    let stored = store(
        &state.db,
        &pending_key,
        recipe.rev,
        &evaluation,
        &knowledge_version,
        receipt_id,
    )
    .await;
    if let Err(error) = stored {
        if voids_pending_receipt(&error) {
            // The evaluation is void with the state it described: its pending
            // receipt must not be reused by a retry. A failed cleanup does not
            // mask the original error, and the row stays bounded by the recipe.
            if delete_pending(&state.db, &pending_key).await.is_err() {
                tracing::warn!("could not delete the void pending receipt");
            }
        }
        return Err(error);
    }
    Ok(outcome(
        evaluation,
        knowledge_version,
        receipt_id.map(|id| hex_encode(&id)),
        unsealed,
    ))
}

/// Reason reported when an evaluation is stored without a sealed receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsealed {
    /// No receipt sealer is configured for this deployment.
    NotConfigured,
    /// The configured sealer failed: transport, timeout, upstream, rejection
    /// or a malformed answer.
    SealFailed,
}

impl Unsealed {
    /// Documented, stable reason code reported to the caller.
    const fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => RECEIPT_UNSEALED,
            Self::SealFailed => RECEIPT_SEAL_FAILED,
        }
    }
}

/// Builds the response value, keeping the degradation explicit.
///
/// `unsealed` names the degradation to report when `receipt_id_hex` is `None`
/// and is ignored otherwise: a sealed evaluation is never marked unsealed.
fn outcome(
    evaluation: wire::SafetyEvaluation,
    knowledge_version: String,
    receipt_id_hex: Option<String>,
    unsealed: Unsealed,
) -> EvaluationOutcome {
    let receipt_absent_reason = if receipt_id_hex.is_some() {
        None
    } else {
        Some(unsealed.code())
    };
    EvaluationOutcome {
        evaluation,
        knowledge_version,
        receipt_id_hex,
        receipt_absent_reason,
    }
}

/// The recipe row this endpoint reads and rewrites.
struct StoredRecipe {
    /// Household the recipe belongs to; `None` for a personal recipe.
    household_id: Option<Uuid>,
    /// Stored recipe document (ingredients, steps, ...).
    content: serde_json::Value,
    /// Stored checksum of the recipe, hex SHA-256.
    checksum: String,
    /// Optimistic-concurrency revision.
    rev: i32,
    /// Currently stored evaluation document, if any.
    stored_evaluation: Option<serde_json::Value>,
    /// Engine version stored with it.
    stored_engine_version: Option<String>,
    /// Knowledge version stored with it.
    stored_knowledge_version: Option<String>,
    /// Sealed receipt id stored with it (32 bytes when present).
    stored_receipt_id: Option<Vec<u8>>,
    /// Constraint snapshot stored with it.
    stored_snapshot_at: Option<DateTime<Utc>>,
}

/// Reads one recipe the caller may evaluate.
///
/// The access check is part of the same statement: the owner, or a member of
/// the recipe's household. A recipe that fails it is indistinguishable from a
/// missing one.
async fn load_recipe(pool: &PgPool, uid: &str, recipe_id: Uuid) -> Result<StoredRecipe, AppError> {
    let row = sqlx::query(
        "SELECT r.household_id, r.content, r.checksum, r.rev, \
                r.safety_evaluation, r.safety_engine_version, r.safety_knowledge_version, \
                r.safety_receipt_id, r.constraints_snapshot_at \
         FROM recipes r \
         WHERE r.id = $1 AND r.deleted_at IS NULL \
           AND (r.owner_uid = $2 OR EXISTS ( \
                 SELECT 1 FROM household_members m \
                 WHERE m.household_id = r.household_id AND m.uid = $2))",
    )
    .bind(recipe_id)
    .bind(uid)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(StoredRecipe {
        household_id: row.try_get("household_id")?,
        content: row.try_get("content")?,
        checksum: row.try_get("checksum")?,
        rev: row.try_get("rev")?,
        stored_evaluation: row.try_get("safety_evaluation")?,
        stored_engine_version: row.try_get("safety_engine_version")?,
        stored_knowledge_version: row.try_get("safety_knowledge_version")?,
        stored_receipt_id: row.try_get("safety_receipt_id")?,
        stored_snapshot_at: row.try_get("constraints_snapshot_at")?,
    })
}

/// The caller's household id, when it belongs to one.
async fn caller_household(pool: &PgPool, uid: &str) -> Result<Option<Uuid>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT household_id FROM household_members WHERE uid = $1")
            .bind(uid)
            .fetch_optional(pool)
            .await?,
    )
}

/// One household member as the engine and the stored verdict see it.
struct MemberInput {
    /// Account id; never stored in the evaluation.
    uid: String,
    /// Display alias, stored in the evaluation for the UI only.
    alias: String,
    /// Pseudonymous reference the verdict is attributed by.
    member_ref: [u8; 32],
    /// Stored constraints of the member.
    constraints: Vec<(Severity, Allergen)>,
}

/// Everything one read of the household returned, from a single snapshot.
struct MemberSnapshot {
    /// Members to evaluate, at least one.
    members: Vec<MemberInput>,
    /// Newest constraint change among exactly the rows loaded.
    constraints_snapshot_at: Option<DateTime<Utc>>,
    /// Newest membership instant, for the timestamp half of the gate.
    latest_join_epoch_s: i64,
    /// Database clock at read time, the evaluation instant.
    now_epoch_s: i64,
    /// Id the attestation reference is bound to: the household, or the recipe
    /// when the account belongs to no household.
    binding_id: Uuid,
}

/// Loads every member of `household_id` and its constraints in one statement.
///
/// One statement is one snapshot: the recorded maximum `modified_at` belongs
/// to exactly the rows the verdict was computed from.
async fn load_household_members(
    pool: &PgPool,
    household_id: Uuid,
) -> Result<MemberSnapshot, AppError> {
    let rows = sqlx::query(
        "SELECT m.uid, u.alias, mc.kind, mc.allergen, mc.modified_at, \
                MAX(EXTRACT(EPOCH FROM m.created_at)::bigint) OVER () AS latest_join_epoch_s, \
                EXTRACT(EPOCH FROM now())::bigint AS now_epoch_s \
         FROM household_members m \
         JOIN users u ON u.uid = m.uid \
         LEFT JOIN member_constraints mc \
           ON mc.household_id = m.household_id AND mc.member_uid = m.uid \
         WHERE m.household_id = $1 \
         ORDER BY m.uid, mc.severity DESC NULLS LAST, mc.allergen NULLS LAST, mc.id",
    )
    .bind(household_id)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Err(unreadable("the household has no members to evaluate"));
    }
    let mut members: Vec<MemberInput> = Vec::new();
    let mut constraints_snapshot_at: Option<DateTime<Utc>> = None;
    let mut latest_join_epoch_s = 0;
    let mut now_epoch_s = 0;
    for row in rows {
        let uid: String = row.try_get("uid")?;
        let alias: String = row.try_get("alias")?;
        latest_join_epoch_s = row.try_get("latest_join_epoch_s")?;
        now_epoch_s = row.try_get("now_epoch_s")?;
        if members.last().map(|member| member.uid.as_str()) != Some(uid.as_str()) {
            members.push(MemberInput {
                member_ref: member_ref(household_id, &uid),
                uid,
                alias,
                constraints: Vec::new(),
            });
        }
        let kind: Option<String> = row.try_get("kind")?;
        let Some(kind) = kind else {
            continue;
        };
        let modified_at: Option<DateTime<Utc>> = row.try_get("modified_at")?;
        if let Some(modified_at) = modified_at {
            constraints_snapshot_at = Some(match constraints_snapshot_at {
                Some(current) => current.max(modified_at),
                None => modified_at,
            });
        }
        let severity = severity_from_code(&kind)
            .ok_or_else(|| unreadable(format!("unknown constraint kind `{kind}`")))?;
        let allergen: Option<String> = row.try_get("allergen")?;
        let allergen = match allergen {
            Some(code) => Some(
                allergen_from_code(&code)
                    .ok_or_else(|| unreadable(format!("unknown constraint allergen `{code}`")))?,
            ),
            None => None,
        };
        if severity.is_restriction() && allergen.is_none() {
            return Err(unreadable(
                "a restriction without an allergen cannot be enforced",
            ));
        }
        // Taste without an allergen never changes a verdict; it is stored for
        // display and skipped here, exactly as the HCS treats it.
        if let Some(allergen) = allergen {
            let Some(member) = members.last_mut() else {
                return Err(AppError::Internal);
            };
            member.constraints.push((severity, allergen));
        }
    }
    Ok(MemberSnapshot {
        members,
        constraints_snapshot_at,
        latest_join_epoch_s,
        now_epoch_s,
        binding_id: household_id,
    })
}

/// Loads the caller as the only member of a recipe that has no household and
/// whose caller belongs to none either.
///
/// The reference is recipe-scoped ([`solo_member_ref`]): with no household
/// there is no member set for the Verified Cook gate to compare, and that gate
/// refuses such a recipe outright.
async fn load_solo_member(
    pool: &PgPool,
    recipe_id: Uuid,
    uid: &str,
) -> Result<MemberSnapshot, AppError> {
    let now_epoch_s: i64 = sqlx::query_scalar("SELECT EXTRACT(EPOCH FROM now())::bigint")
        .fetch_one(pool)
        .await?;
    let alias: Option<String> = sqlx::query_scalar("SELECT alias FROM users WHERE uid = $1")
        .bind(uid)
        .fetch_optional(pool)
        .await?;
    Ok(MemberSnapshot {
        members: vec![MemberInput {
            uid: uid.to_owned(),
            alias: alias.unwrap_or_default(),
            member_ref: solo_member_ref(recipe_id, uid),
            constraints: Vec::new(),
        }],
        constraints_snapshot_at: None,
        latest_join_epoch_s: 0,
        now_epoch_s,
        binding_id: recipe_id,
    })
}

/// Member reference of a recipe evaluated without any household.
fn solo_member_ref(recipe_id: Uuid, uid: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(SOLO_MEMBER_REF_DOMAIN);
    hasher.update(recipe_id.as_bytes());
    hasher.update(uid.as_bytes());
    hasher.finalize().into()
}

/// Severity of a stored constraint kind, through the closed enum.
fn severity_from_code(code: &str) -> Option<Severity> {
    serde_json::from_value(serde_json::Value::String(code.to_owned())).ok()
}

/// Allergen of a stored constraint code, through the closed KKG set.
fn allergen_from_code(code: &str) -> Option<Allergen> {
    let normalized = code.trim().to_ascii_lowercase();
    Allergen::ALL
        .iter()
        .copied()
        .find(|allergen| allergen.code() == normalized)
}

/// Ingredients and steps read from a stored recipe document.
struct ParsedRecipe {
    /// Ingredients, in recipe order.
    ingredients: Vec<ParsedIngredient>,
    /// Step texts, in recipe order.
    steps: Vec<String>,
}

/// One ingredient of a stored recipe document.
struct ParsedIngredient {
    /// Free-text name, as stored.
    name: String,
    /// Confidence of the stored data.
    confidence_bp: ConfidenceBp,
    /// Declared cross-contact allergens.
    traces: Vec<Allergen>,
}

/// Why a stored recipe document is not usable safety input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
enum ContentError {
    /// `ingredients` is present but not an array.
    #[error("`ingredients` is not an array")]
    IngredientsNotArray,
    /// An ingredient carries no readable name.
    #[error("an ingredient has no readable name")]
    IngredientWithoutName,
    /// An ingredient declares an allergen code outside the closed set.
    #[error("an ingredient declares an unknown trace allergen")]
    UnknownTraceAllergen,
    /// `steps` is present but not an array.
    #[error("`steps` is not an array")]
    StepsNotArray,
    /// A step carries no readable text.
    #[error("a step has no readable text")]
    StepWithoutText,
}

impl From<ContentError> for AppError {
    fn from(error: ContentError) -> Self {
        unreadable(error.to_string())
    }
}

/// A typed refusal of stored data that cannot be evaluated.
fn unreadable(detail: impl Into<String>) -> AppError {
    AppError::UnprocessableEntity {
        code: EVALUATION_INPUT_UNREADABLE,
        detail: detail.into(),
    }
}

/// Reads the safety inputs of a stored recipe document.
fn parse_recipe_content(content: &serde_json::Value) -> Result<ParsedRecipe, AppError> {
    if !content.is_object() {
        return Err(unreadable("the stored recipe is not a JSON object"));
    }
    let ingredients = match content.get("ingredients") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(entries)) => entries
            .iter()
            .map(parse_ingredient)
            .collect::<Result<Vec<_>, ContentError>>()?,
        Some(_) => return Err(ContentError::IngredientsNotArray.into()),
    };
    let steps = match content.get("steps") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(entries)) => entries
            .iter()
            .map(parse_step)
            .collect::<Result<Vec<_>, ContentError>>()?,
        Some(_) => return Err(ContentError::StepsNotArray.into()),
    };
    Ok(ParsedRecipe { ingredients, steps })
}

/// Reads one ingredient entry.
fn parse_ingredient(entry: &serde_json::Value) -> Result<ParsedIngredient, ContentError> {
    let name = ingredient_name(entry)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or(ContentError::IngredientWithoutName)?;
    Ok(ParsedIngredient {
        name: name.to_owned(),
        confidence_bp: stored_confidence(entry),
        traces: stored_traces(entry)?,
    })
}

/// Name of an ingredient entry: a plain string, or `name`/`text` of an object.
fn ingredient_name(entry: &serde_json::Value) -> Option<&str> {
    match entry {
        serde_json::Value::String(text) => Some(text),
        serde_json::Value::Object(_) => entry
            .get("name")
            .or_else(|| entry.get("text"))
            .and_then(serde_json::Value::as_str),
        _ => None,
    }
}

/// Text of a step entry: a plain string, or `text` of an object.
fn parse_step(entry: &serde_json::Value) -> Result<String, ContentError> {
    let text = match entry {
        serde_json::Value::String(text) => Some(text.as_str()),
        serde_json::Value::Object(_) => entry.get("text").and_then(serde_json::Value::as_str),
        _ => None,
    };
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(ContentError::StepWithoutText)
}

/// Confidence of one stored ingredient, following SAFETY.md section 3.1.
///
/// A stored `confidence_bp`/`confidence` is already quantized server-side and
/// is kept only inside `0..=10000`; anything else is no proof at all. Without
/// one, the stored `source` picks the band of
/// [`sazn_safety::ConfidenceSource`]. An AI value never keeps evidence credit
/// here: the evidence can only be verified against the source document, which
/// is not stored, and the model is never trusted to assert its own check.
fn stored_confidence(entry: &serde_json::Value) -> ConfidenceBp {
    if let Some(stored) = stored_confidence_field(entry) {
        return stored;
    }
    match entry.get("source").and_then(serde_json::Value::as_str) {
        Some("json_ld" | "jsonld") => ConfidenceSource::JsonLd.confidence(),
        Some("microdata") => ConfidenceSource::Microdata.confidence(),
        Some("ai") => ConfidenceSource::Ai {
            claimed_bp: 0,
            evidence_verified: false,
        }
        .confidence(),
        Some("user_edit" | "user") => ConfidenceSource::UserEdit.confidence(),
        _ => ConfidenceBp::ZERO,
    }
}

/// The stored confidence field, validated; out of range is zero, not a guess.
fn stored_confidence_field(entry: &serde_json::Value) -> Option<ConfidenceBp> {
    for key in ["confidence_bp", "confidence"] {
        if let Some(value) = entry.get(key) {
            return Some(
                value
                    .as_u64()
                    .and_then(|raw| u16::try_from(raw).ok())
                    .and_then(|raw| ConfidenceBp::new(raw).ok())
                    .unwrap_or(ConfidenceBp::ZERO),
            );
        }
    }
    None
}

/// Declared cross-contact allergens of one stored ingredient.
///
/// The set is closed: an unknown code is refused instead of silently dropping
/// a trace that could have warned a member.
fn stored_traces(entry: &serde_json::Value) -> Result<Vec<Allergen>, ContentError> {
    let Some(value) = entry
        .get("may_contain_traces")
        .or_else(|| entry.get("traces"))
    else {
        return Ok(Vec::new());
    };
    let Some(codes) = value.as_array() else {
        return Err(ContentError::UnknownTraceAllergen);
    };
    let mut traces = Vec::new();
    for code in codes {
        let Some(code) = code.as_str() else {
            return Err(ContentError::UnknownTraceAllergen);
        };
        let allergen = allergen_from_code(code).ok_or(ContentError::UnknownTraceAllergen)?;
        if !traces.contains(&allergen) {
            traces.push(allergen);
        }
    }
    Ok(traces)
}

/// Runs the deterministic sanity rules over the parsed recipe.
fn sanity_findings(recipe: &ParsedRecipe) -> Vec<sazn_safety::SanityFinding> {
    let ingredients: Vec<SanityIngredient<'_>> = recipe
        .ingredients
        .iter()
        .map(|ingredient| SanityIngredient {
            name: &ingredient.name,
            quantity: None,
            unit: None,
        })
        .collect();
    let steps: Vec<SanityStep<'_>> = recipe
        .steps
        .iter()
        .map(|text| SanityStep { text })
        .collect();
    run_sanity(&SanityRecipe {
        ingredients: &ingredients,
        steps: &steps,
        declared_total_time_s: None,
    })
}

/// Resolves every stored ingredient through the KKG.
fn ingredient_facts(recipe: &ParsedRecipe) -> Vec<IngredientFact> {
    recipe
        .ingredients
        .iter()
        .map(|ingredient| {
            IngredientFact::from_name(&ingredient.name, ingredient.confidence_bp)
                .with_traces(ingredient.traces.clone())
        })
        .collect()
}

/// Builds the engine's household input from the stored members.
fn engine_members(members: &[MemberInput]) -> Vec<HouseholdMember> {
    members
        .iter()
        .map(|member| {
            let mut engine_member = HouseholdMember::new(member.member_ref);
            for (severity, allergen) in &member.constraints {
                engine_member = engine_member.with(*severity, *allergen);
            }
            engine_member
        })
        .collect()
}

/// Maps the engine's verdict to the client-safe DTO that gets stored.
fn to_proto(evaluation: &SafetyEvaluation, members: &[MemberInput]) -> wire::SafetyEvaluation {
    wire::SafetyEvaluation {
        by_member: evaluation
            .by_member
            .iter()
            .map(|member| wire::MemberVerdict {
                member_alias: members
                    .iter()
                    .find(|input| input.member_ref == member.member_ref)
                    .map(|input| input.alias.clone())
                    .unwrap_or_default(),
                member_ref: Some(member.member_ref),
                status: proto_status(member.verdict.status),
                confidence_bp: member.verdict.confidence_bp,
                reasons: member.verdict.reasons.iter().map(proto_reason).collect(),
            })
            .collect(),
        rts: proto_rts(evaluation.rts),
        freshness: wire::VerdictFreshness::Fresh,
        evaluated_at_epoch_s: evaluation.evaluated_at_epoch_s,
        engine_version: evaluation.engine_version.clone(),
    }
}

/// Closed mapping of the engine status to the wire status.
const fn proto_status(status: SafetyStatus) -> wire::SafetyStatus {
    match status {
        SafetyStatus::Safe => wire::SafetyStatus::Safe,
        SafetyStatus::Warning => wire::SafetyStatus::Warning,
        SafetyStatus::Unknown => wire::SafetyStatus::Unknown,
    }
}

/// Closed mapping of the engine reason code to the wire code.
const fn proto_reason_code(code: SafetyReasonCode) -> wire::SafetyReasonCode {
    match code {
        SafetyReasonCode::AllergenPresent => wire::SafetyReasonCode::AllergenPresent,
        SafetyReasonCode::MayContainTraces => wire::SafetyReasonCode::MayContainTraces,
        SafetyReasonCode::UnresolvedIngredient => wire::SafetyReasonCode::UnresolvedIngredient,
        SafetyReasonCode::LowConfidence => wire::SafetyReasonCode::LowConfidence,
        SafetyReasonCode::NoIngredients => wire::SafetyReasonCode::NoIngredients,
    }
}

/// Closed mapping of the engine RTS label to the wire label.
const fn proto_rts(rts: sazn_safety::RtsLabel) -> wire::RtsLabel {
    match rts {
        sazn_safety::RtsLabel::Verified => wire::RtsLabel::Verified,
        sazn_safety::RtsLabel::Review => wire::RtsLabel::Review,
        sazn_safety::RtsLabel::Incomplete => wire::RtsLabel::Incomplete,
    }
}

/// One display-safe reason: the code plus the allergen code, never the
/// ingredient table.
fn proto_reason(reason: &sazn_safety::SafetyReason) -> wire::SafetyReason {
    wire::SafetyReason {
        code: proto_reason_code(reason.code),
        allergen: reason.allergen.map(|allergen| allergen.code().to_owned()),
    }
}

/// Whether the stored evaluation still describes exactly this verdict.
///
/// It is reused when the verdict content (everything but the evaluation
/// instant and the display alias), the constraint snapshot, both versions and
/// the membership instant still match, and - when a sealer is configured -
/// a sealed receipt is already stored. Then a repeated call neither rewrites
/// the row nor seals a second receipt.
fn reusable(
    recipe: &StoredRecipe,
    fresh: &wire::SafetyEvaluation,
    knowledge_version: &str,
    snapshot: &MemberSnapshot,
    sealer: Option<&dyn ReceiptSealer>,
) -> Option<wire::SafetyEvaluation> {
    let stored = stored_evaluation(recipe.stored_evaluation.as_ref())?;
    if stored.evaluated_at_epoch_s < snapshot.latest_join_epoch_s {
        return None;
    }
    if recipe.stored_snapshot_at != snapshot.constraints_snapshot_at {
        return None;
    }
    if recipe.stored_engine_version.as_deref() != Some(fresh.engine_version.as_str()) {
        return None;
    }
    if recipe.stored_knowledge_version.as_deref() != Some(knowledge_version) {
        return None;
    }
    if sealer.is_some() && recipe.stored_receipt_id.as_deref().map(<[u8]>::len) != Some(32) {
        return None;
    }
    if normalized(&stored) == normalized(fresh) {
        Some(stored)
    } else {
        None
    }
}

/// The verdict content that must not change for a stored evaluation to be
/// reused: everything but the evaluation instant and the display alias.
fn normalized(evaluation: &wire::SafetyEvaluation) -> wire::SafetyEvaluation {
    let mut copy = evaluation.clone();
    copy.evaluated_at_epoch_s = 0;
    for member in &mut copy.by_member {
        member.member_alias = String::new();
    }
    copy
}

/// Identity of one pending receipt: the recipe, the constraint snapshot the
/// evaluation read and the recipe content it was computed from.
///
/// The checksum and the snapshot are part of the key: a recipe whose content
/// or household constraints changed is a different evaluation and must never
/// reuse an older receipt.
#[derive(Debug, Clone, Copy)]
struct PendingKey<'a> {
    /// Recipe the evaluation belongs to.
    recipe_id: Uuid,
    /// Constraint snapshot the evaluation read (`None` without constraints).
    constraints_snapshot_at: Option<DateTime<Utc>>,
    /// Stored recipe checksum, hex SHA-256.
    recipe_checksum: &'a str,
}

/// A receipt that was sealed for one evaluation but whose verdict write has
/// not succeeded yet (migration 0009).
struct PendingReceipt {
    /// The evaluation document the receipt's result hash commits to.
    evaluation: wire::SafetyEvaluation,
    /// Id of the sealed receipt.
    receipt_id: [u8; 32],
    /// Engine version recorded with the seal.
    engine_version: String,
    /// Knowledge version recorded with the seal.
    knowledge_version: String,
}

impl PendingReceipt {
    /// Whether this pending receipt backs exactly the fresh evaluation.
    ///
    /// The versions must agree, the verdict content (everything but the
    /// evaluation instant and the display alias, [`normalized`]) must be
    /// identical, and the sealed evaluation must not predate the newest
    /// membership row: a member who joined in between makes it stale.
    fn matches(
        &self,
        fresh: &wire::SafetyEvaluation,
        knowledge_version: &str,
        latest_join_epoch_s: i64,
    ) -> bool {
        self.engine_version == fresh.engine_version
            && self.knowledge_version == knowledge_version
            && self.evaluation.evaluated_at_epoch_s >= latest_join_epoch_s
            && normalized(&self.evaluation) == normalized(fresh)
    }
}

/// Reads the pending receipt of `key`, if one exists.
///
/// A row that cannot be read as an evaluation (or whose receipt id is not 32
/// bytes) backs nothing: it is treated as absent and the next seal overwrites
/// it.
async fn load_pending(
    pool: &PgPool,
    key: &PendingKey<'_>,
) -> Result<Option<PendingReceipt>, AppError> {
    let row = sqlx::query(
        "SELECT engine_version, knowledge_version, evaluation, receipt_id \
         FROM pending_receipts \
         WHERE recipe_id = $1 AND constraints_snapshot_at IS NOT DISTINCT FROM $2 \
           AND recipe_checksum = $3",
    )
    .bind(key.recipe_id)
    .bind(key.constraints_snapshot_at)
    .bind(key.recipe_checksum)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let engine_version: String = row.try_get("engine_version")?;
    let knowledge_version: String = row.try_get("knowledge_version")?;
    let evaluation: serde_json::Value = row.try_get("evaluation")?;
    let receipt_id: Vec<u8> = row.try_get("receipt_id")?;
    let Ok(evaluation) = serde_json::from_value::<wire::SafetyEvaluation>(evaluation) else {
        return Ok(None);
    };
    let Ok(receipt_id) = <[u8; 32]>::try_from(receipt_id) else {
        return Ok(None);
    };
    Ok(Some(PendingReceipt {
        evaluation,
        receipt_id,
        engine_version,
        knowledge_version,
    }))
}

/// Records the sealed evaluation before its verdict write.
///
/// One statement is one transaction: either the row is remembered or it is
/// not. A row of the same key is replaced: it belonged to an evaluation that
/// no longer matches (otherwise it would have been reused).
async fn record_pending(
    pool: &PgPool,
    key: &PendingKey<'_>,
    evaluation: &wire::SafetyEvaluation,
    knowledge_version: &str,
    receipt_id: [u8; 32],
) -> Result<(), AppError> {
    let evaluation_json = serde_json::to_value(evaluation).map_err(|_| AppError::Internal)?;
    sqlx::query(
        "INSERT INTO pending_receipts \
         (recipe_id, constraints_snapshot_at, recipe_checksum, engine_version, \
          knowledge_version, evaluation, receipt_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT ON CONSTRAINT pending_receipts_key DO UPDATE SET \
           engine_version = EXCLUDED.engine_version, \
           knowledge_version = EXCLUDED.knowledge_version, \
           evaluation = EXCLUDED.evaluation, \
           receipt_id = EXCLUDED.receipt_id, \
           sealed_at = now()",
    )
    .bind(key.recipe_id)
    .bind(key.constraints_snapshot_at)
    .bind(key.recipe_checksum)
    .bind(&evaluation.engine_version)
    .bind(knowledge_version)
    .bind(evaluation_json)
    .bind(receipt_id.to_vec())
    .execute(pool)
    .await?;
    Ok(())
}

/// Deletes the pending receipt of `key`, if any.
///
/// `executor` accepts both a pool and a transaction's connection: the verdict
/// write deletes it inside its own transaction, and a void evaluation deletes
/// it after the failure.
async fn delete_pending<'e, E>(executor: E, key: &PendingKey<'_>) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(
        "DELETE FROM pending_receipts \
         WHERE recipe_id = $1 AND constraints_snapshot_at IS NOT DISTINCT FROM $2 \
           AND recipe_checksum = $3",
    )
    .bind(key.recipe_id)
    .bind(key.constraints_snapshot_at)
    .bind(key.recipe_checksum)
    .execute(executor)
    .await?;
    Ok(())
}

/// Whether a failed write makes the pending receipt void instead of merely
/// delayed.
///
/// A revision conflict or a missing recipe means the evaluation describes a
/// state that no longer exists: it can never be reused honestly, so its
/// receipt is discarded. A database failure is transient: the row stays for
/// the retry.
fn voids_pending_receipt(error: &AppError) -> bool {
    matches!(error, AppError::Conflict { .. } | AppError::NotFound)
}

/// Seals one safety attestation through the configured sealer.
async fn seal(
    recipe: &StoredRecipe,
    evaluation: &wire::SafetyEvaluation,
    knowledge_version: &str,
    snapshot: &MemberSnapshot,
    uid: &str,
    sealer: &dyn ReceiptSealer,
) -> Result<SealedReceipt, AppError> {
    let attestation = safety_attestation(recipe, evaluation, knowledge_version, snapshot, uid)?;
    let payload = attestation.to_value().map_err(|_| AppError::Internal)?;
    Ok(sealer.seal(ReceiptKind::SafetyEvaluation, &payload).await?)
}

/// What the sealing stage produced: the evaluation to store, the receipt id
/// backing it (when one does) and the degradation to report otherwise.
struct SealStage {
    /// Evaluation to store: the fresh one, or the sealed one of a reuse.
    evaluation: wire::SafetyEvaluation,
    /// Id of the sealed receipt, `None` when the evaluation is stored unsealed.
    receipt_id: Option<[u8; 32]>,
    /// Why no receipt backs it, when none does.
    unsealed: Unsealed,
}

/// Seals `evaluation`, or reuses the receipt a previous attempt sealed for it.
///
/// A pending receipt of the same key that matches the fresh evaluation is
/// reused: its document is returned as sealed (it is what the receipt's
/// result hash commits to) and the sealer is not called again. Otherwise the
/// evaluation is sealed and the result remembered before the write. A failed
/// seal degrades to an unsealed evaluation, never an error.
async fn seal_stage(
    state: &AppState,
    key: &PendingKey<'_>,
    recipe: &StoredRecipe,
    evaluation: wire::SafetyEvaluation,
    knowledge_version: &str,
    snapshot: &MemberSnapshot,
    uid: &str,
) -> Result<SealStage, AppError> {
    let Some(sealer) = state.sealer.as_deref() else {
        return Ok(SealStage {
            evaluation,
            receipt_id: None,
            unsealed: Unsealed::NotConfigured,
        });
    };
    let pending = load_pending(&state.db, key).await?.filter(|pending| {
        pending.matches(&evaluation, knowledge_version, snapshot.latest_join_epoch_s)
    });
    if let Some(pending) = pending {
        // A previous attempt sealed this exact evaluation but its write
        // failed: reuse the sealed receipt instead of sealing a new leaf.
        return Ok(SealStage {
            evaluation: pending.evaluation,
            receipt_id: Some(pending.receipt_id),
            unsealed: Unsealed::NotConfigured,
        });
    }
    match seal(
        recipe,
        &evaluation,
        knowledge_version,
        snapshot,
        uid,
        sealer,
    )
    .await
    {
        Ok(receipt) => {
            // Remembered before the write: a failed write leaves the receipt
            // reusable for the retry.
            record_pending(
                &state.db,
                key,
                &evaluation,
                knowledge_version,
                receipt.receipt_id,
            )
            .await?;
            Ok(SealStage {
                evaluation,
                receipt_id: Some(receipt.receipt_id),
                unsealed: Unsealed::NotConfigured,
            })
        }
        Err(AppError::Nexus(error)) => {
            tracing::warn!(
                category = nexus_failure_category(&error),
                "receipt sealing failed: storing the evaluation unsealed"
            );
            Ok(SealStage {
                evaluation,
                receipt_id: None,
                unsealed: Unsealed::SealFailed,
            })
        }
        Err(error) => Err(error),
    }
}

/// Log-safe category of a sidecar failure.
///
/// A [`NexusError`] can carry transport details, the sidecar's message or an
/// upstream body; none of that is logged. The category is a closed set, one per
/// variant, so operators can tell a timeout from a rejection without seeing
/// what crossed the wire.
const fn nexus_failure_category(error: &NexusError) -> &'static str {
    match error {
        NexusError::Timeout => "timeout",
        NexusError::Transport(_) => "transport",
        NexusError::Upstream { .. } => "upstream",
        NexusError::Rejected { .. } => "rejected",
        NexusError::UnexpectedStatus { .. } => "unexpected_status",
        NexusError::MalformedResponse(_) => "malformed_response",
        NexusError::Serialization(_) => "serialization",
    }
}

/// Builds the attestation of one evaluation: hashes, versions, instant and
/// counters only.
///
/// `result_hash` commits to the stored evaluation document as
/// `SHA-256(serde_json::to_vec(&SafetyEvaluation))`: a verifier that reloads
/// the document can recompute it. `household_ref` is
/// `SHA-256(binding id || the caller's uid)`, never the id in clear; when no
/// household exists it is bound to the recipe id instead.
fn safety_attestation(
    recipe: &StoredRecipe,
    evaluation: &wire::SafetyEvaluation,
    knowledge_version: &str,
    snapshot: &MemberSnapshot,
    uid: &str,
) -> Result<SafetyAttestation, AppError> {
    let result_hash = result_hash(evaluation)?;
    let recipe_checksum = decode_hash_hex(&recipe.checksum).ok_or_else(not_attestable)?;
    let household_ref = household_ref(snapshot.binding_id.as_bytes(), uid.as_bytes());
    SafetyAttestation::new(
        result_hash,
        recipe_checksum,
        household_ref,
        evaluation.engine_version.clone(),
        knowledge_version.to_owned(),
        evaluation.evaluated_at_epoch_s,
        tally(evaluation),
    )
    .map_err(|_| not_attestable())
}

/// SHA-256 of the stored evaluation document.
fn result_hash(evaluation: &wire::SafetyEvaluation) -> Result<[u8; 32], AppError> {
    let bytes = serde_json::to_vec(evaluation).map_err(|_| AppError::Internal)?;
    Ok(sha256(&bytes))
}

/// Member counters of one evaluation, without per-member data.
fn tally(evaluation: &wire::SafetyEvaluation) -> SafetyTally {
    let mut safe = 0_u16;
    let mut warning = 0_u16;
    let mut unknown = 0_u16;
    for member in &evaluation.by_member {
        match member.status {
            wire::SafetyStatus::Safe => safe = safe.saturating_add(1),
            wire::SafetyStatus::Warning => warning = warning.saturating_add(1),
            wire::SafetyStatus::Unknown => unknown = unknown.saturating_add(1),
        }
    }
    SafetyTally::new(
        saturate_u8(safe),
        saturate_u8(warning),
        saturate_u8(unknown),
    )
}

/// A `u16` counter as `u8`, saturating instead of wrapping.
fn saturate_u8(value: u16) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

/// The typed refusal of a recipe that cannot fill an attestation.
fn not_attestable() -> AppError {
    AppError::Forbidden {
        code: ATTESTATION_NOT_POSSIBLE,
        detail: "the stored recipe cannot fill a safety attestation".to_owned(),
    }
}

/// Writes the evaluation, its versions, its snapshot and its receipt id, then
/// commits.
///
/// The recipe row is locked and its revision re-checked: a recipe changed
/// between the read and the write refuses the write instead of storing a
/// verdict of older content. The receipt id is absent when sealing was skipped
/// or failed: the row is then stored unsealed, never marked verified. The
/// pending receipt of this key is deleted in the same transaction, so a
/// committed verdict never leaves one behind while a failed write keeps it for
/// the retry.
async fn store(
    pool: &PgPool,
    key: &PendingKey<'_>,
    expected_rev: i32,
    evaluation: &wire::SafetyEvaluation,
    knowledge_version: &str,
    receipt_id: Option<[u8; 32]>,
) -> Result<(), AppError> {
    let evaluation_json = serde_json::to_value(evaluation).map_err(|_| AppError::Internal)?;
    // The evaluation's own instant, which for a reused receipt is the sealed
    // one: the stored document and the column never disagree.
    let evaluated_at: DateTime<Utc> =
        DateTime::from_timestamp(evaluation.evaluated_at_epoch_s, 0).ok_or(AppError::Internal)?;
    let receipt_id: Option<Vec<u8>> = receipt_id.map(|id| id.to_vec());
    let mut tx = pool.begin().await?;
    let current = sqlx::query(
        "SELECT rev, deleted_at IS NOT NULL AS deleted FROM recipes WHERE id = $1 FOR UPDATE",
    )
    .bind(key.recipe_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(current) = current else {
        return Err(AppError::NotFound);
    };
    let deleted: bool = current.try_get("deleted")?;
    if deleted {
        return Err(AppError::NotFound);
    }
    let rev: i32 = current.try_get("rev")?;
    if rev != expected_rev {
        return Err(AppError::Conflict {
            code: RECIPE_CHANGED,
            detail: "the recipe changed while it was evaluated: retry".to_owned(),
        });
    }
    let updated = sqlx::query(
        "UPDATE recipes SET safety_evaluation = $2, safety_evaluated_at = $3, \
         safety_engine_version = $4, safety_knowledge_version = $5, rts_label = $6, \
         safety_receipt_id = $7, rev = rev + 1, updated_at = now() WHERE id = $1",
    )
    .bind(key.recipe_id)
    .bind(evaluation_json)
    .bind(evaluated_at)
    .bind(&evaluation.engine_version)
    .bind(knowledge_version)
    .bind(evaluation.rts.code())
    .bind(receipt_id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(AppError::NotFound);
    }
    // The snapshot is written from the same transaction as the verdict, with
    // the value this request actually read.
    if !record_evaluation_snapshot(&mut *tx, key.recipe_id, key.constraints_snapshot_at).await? {
        return Err(AppError::NotFound);
    }
    // The pending receipt is consumed by the write that stores its verdict:
    // on success nothing lingers, on failure the row survives the rollback.
    delete_pending(&mut *tx, key).await?;
    tx.commit().await?;
    Ok(())
}

/// Lowercase hex of `bytes`, for the receipt id of a reused evaluation.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::SafetyStatus as WireStatus;
    use sazn_receipt::kinds::ReceiptKind;
    use sazn_safety::{evaluate, HouseholdMember, IngredientFact, SafetyStatus, Severity};

    use super::{
        hex_encode, nexus_failure_category, outcome, parse_recipe_content, proto_status,
        solo_member_ref, stored_confidence, stored_traces, tally, to_proto, voids_pending_receipt,
        MemberInput, PendingReceipt, Unsealed, RECEIPT_SEAL_FAILED, RECEIPT_UNSEALED,
        RECIPE_CHANGED,
    };
    use crate::error::AppError;
    use crate::households::member_ref;
    use sazn_nexus::NexusError;
    use uuid::Uuid;

    #[test]
    fn ingredients_accept_strings_and_objects_with_a_confidence() {
        let content = serde_json::json!({
            "ingredients": [
                "arroz",
                {"name": "gambas", "confidence_bp": 9500},
                {"text": "ajo", "confidence": 8500},
                {"name": "sal", "source": "user_edit"},
                {"name": "pimienta", "source": "microdata"}
            ],
            "steps": [{"text": "Saltear las gambas"}]
        });
        let Ok(parsed) = parse_recipe_content(&content) else {
            unreachable!("fixture is readable");
        };
        assert_eq!(parsed.ingredients.len(), 5);
        let confidences: Vec<u16> = parsed
            .ingredients
            .iter()
            .map(|ingredient| ingredient.confidence_bp.value())
            .collect();
        assert_eq!(
            confidences,
            vec![
                0,
                9_500,
                8_500,
                10_000,
                sazn_safety::ConfidenceSource::Microdata
                    .confidence()
                    .value()
            ]
        );
        assert_eq!(parsed.steps, vec!["Saltear las gambas".to_owned()]);
    }

    #[test]
    fn a_source_without_a_stored_confidence_follows_the_safety_table() {
        let sources: &[(&str, u16)] = &[
            ("json_ld", 9_500),
            ("microdata", 8_500),
            ("user_edit", 10_000),
            // An AI value never keeps evidence credit without the source text.
            ("ai", 0),
            ("unknown", 0),
        ];
        for (source, expected) in sources {
            let entry = serde_json::json!({ "name": "arroz", "source": source });
            assert_eq!(stored_confidence(&entry).value(), *expected, "{source}");
        }
    }

    #[test]
    fn stored_confidences_outside_the_range_are_no_proof() {
        for invalid in [
            serde_json::json!({"confidence_bp": 10_001}),
            serde_json::json!({"confidence": -1}),
            serde_json::json!({"confidence_bp": "high"}),
        ] {
            assert_eq!(stored_confidence(&invalid).value(), 0, "{invalid}");
        }
        assert_eq!(
            stored_confidence(&serde_json::json!({"confidence_bp": 7_000})).value(),
            7_000
        );
    }

    #[test]
    fn traces_come_from_the_closed_allergen_set() {
        let entry = serde_json::json!({"name": "arroz", "traces": ["nuts", "Nuts", "milk"]});
        assert_eq!(
            stored_traces(&entry).ok(),
            Some(vec![sazn_kkg::Allergen::Nuts, sazn_kkg::Allergen::Milk])
        );
        // An unknown code is refused, never silently dropped.
        assert!(stored_traces(&serde_json::json!({"traces": ["kryptonite"]})).is_err());
        assert!(stored_traces(&serde_json::json!({"traces": "nuts"})).is_err());
        assert_eq!(
            stored_traces(&serde_json::json!({"name": "arroz"})).ok(),
            Some(Vec::new())
        );
    }

    #[test]
    fn unreadable_documents_are_refused_not_guessed() {
        for content in [
            serde_json::json!("not a recipe"),
            serde_json::json!([1, 2]),
            serde_json::json!({"ingredients": 42}),
            serde_json::json!({"ingredients": [42]}),
            serde_json::json!({"ingredients": [{"confidence_bp": 9_000}]}),
            serde_json::json!({"ingredients": [""]}),
            serde_json::json!({"steps": {"text": "Mix"}}),
            serde_json::json!({"steps": [42]}),
            serde_json::json!({"steps": [""]}),
        ] {
            assert!(parse_recipe_content(&content).is_err(), "{content}");
        }
        // Absent fields are an empty recipe, which the engine judges Unknown.
        let Ok(empty) = parse_recipe_content(&serde_json::json!({})) else {
            unreachable!("an empty document is readable");
        };
        assert_eq!(empty.ingredients.len(), 0);
        assert_eq!(empty.steps.len(), 0);
    }

    #[test]
    fn every_status_maps_to_its_wire_variant() {
        let cases: &[(SafetyStatus, WireStatus)] = &[
            (SafetyStatus::Safe, WireStatus::Safe),
            (SafetyStatus::Warning, WireStatus::Warning),
            (SafetyStatus::Unknown, WireStatus::Unknown),
        ];
        for (engine, wire) in cases {
            assert_eq!(proto_status(*engine), *wire, "{engine:?}");
        }
    }

    #[test]
    fn the_wire_verdict_keeps_identity_status_and_allergen_codes() {
        let ana = Uuid::from_u128(0x1);
        let luis = Uuid::from_u128(0x2);
        let members = vec![
            MemberInput {
                uid: "ana".to_owned(),
                alias: "Ana".to_owned(),
                member_ref: member_ref(ana, "ana"),
                constraints: vec![(Severity::Allergy, sazn_kkg::Allergen::Crustaceans)],
            },
            MemberInput {
                uid: "luis".to_owned(),
                alias: "Luis".to_owned(),
                member_ref: member_ref(luis, "luis"),
                constraints: Vec::new(),
            },
        ];
        let engine_members: Vec<HouseholdMember> = members
            .iter()
            .map(|member| {
                let mut engine_member = HouseholdMember::new(member.member_ref);
                for (severity, allergen) in &member.constraints {
                    engine_member = engine_member.with(*severity, *allergen);
                }
                engine_member
            })
            .collect();
        let facts = vec![
            IngredientFact::from_name("gambas", ConfidenceBp::CERTAIN),
            IngredientFact::from_name("arroz", ConfidenceBp::CERTAIN),
        ];
        let engine_evaluation = evaluate(&facts, &engine_members, &[], 1_700_000_000);
        let wire = to_proto(&engine_evaluation, &members);
        assert_eq!(wire.by_member.len(), 2);
        assert_eq!(wire.evaluated_at_epoch_s, 1_700_000_000);
        assert_eq!(wire.engine_version, engine_evaluation.engine_version);
        assert_eq!(wire.freshness, sazn_proto::VerdictFreshness::Fresh);
        let (Some(ana), Some(luis)) = (members.first(), members.get(1)) else {
            unreachable!("two fixture members");
        };
        let ana_verdict = wire
            .by_member
            .iter()
            .find(|member| member.member_ref == Some(ana.member_ref));
        let Some(ana_verdict) = ana_verdict else {
            unreachable!("Ana was evaluated");
        };
        assert_eq!(ana_verdict.member_alias, "Ana");
        assert_eq!(ana_verdict.status, WireStatus::Warning);
        assert!(ana_verdict.reasons.iter().any(|reason| {
            reason.code == sazn_proto::SafetyReasonCode::AllergenPresent
                && reason.allergen.as_deref() == Some("crustaceans")
        }));
        let luis_verdict = wire
            .by_member
            .iter()
            .find(|member| member.member_ref == Some(luis.member_ref));
        assert!(matches!(
            luis_verdict,
            Some(verdict) if verdict.status == WireStatus::Safe
        ));
    }

    #[test]
    fn the_tally_counts_every_status_without_member_data() {
        let members = vec![
            member_verdict(WireStatus::Safe),
            member_verdict(WireStatus::Warning),
            member_verdict(WireStatus::Warning),
            member_verdict(WireStatus::Unknown),
        ];
        let evaluation = sazn_proto::SafetyEvaluation {
            by_member: members,
            rts: sazn_proto::RtsLabel::Review,
            freshness: sazn_proto::VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 0,
            engine_version: "safety-0.1.0".to_owned(),
        };
        let counters = tally(&evaluation);
        assert_eq!(counters.members_safe, 1);
        assert_eq!(counters.members_warning, 2);
        assert_eq!(counters.members_unknown, 1);
    }

    /// One member verdict with `status` and no evidence.
    fn member_verdict(status: WireStatus) -> sazn_proto::MemberVerdict {
        sazn_proto::MemberVerdict {
            member_alias: "Ana".to_owned(),
            member_ref: Some([1; 32]),
            status,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: Vec::new(),
        }
    }

    #[test]
    fn a_solo_reference_is_domain_separated_from_household_members() {
        let recipe = Uuid::from_u128(0x1234);
        let reference = solo_member_ref(recipe, "user-1");
        assert_eq!(reference, solo_member_ref(recipe, "user-1"));
        assert_ne!(reference, member_ref(recipe, "user-1"));
        assert_ne!(reference, solo_member_ref(recipe, "user-2"));
        for clear in [recipe.as_bytes().as_slice(), b"user-1"] {
            assert!(!reference.windows(clear.len()).any(|window| window == clear));
        }
    }

    #[test]
    fn a_receipt_id_is_rendered_as_lowercase_hex() {
        assert_eq!(hex_encode(&[0x00, 0x0f, 0xa1, 0xff]), "000fa1ff");
        assert_eq!(hex_encode(&[]), "");
        // The kind of the sealed safety attestation is the registered one.
        assert_eq!(ReceiptKind::SafetyEvaluation.code(), 1);
    }

    /// One minimal wire evaluation.
    fn wire_evaluation() -> sazn_proto::SafetyEvaluation {
        sazn_proto::SafetyEvaluation {
            by_member: Vec::new(),
            rts: sazn_proto::RtsLabel::Incomplete,
            freshness: sazn_proto::VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 0,
            engine_version: "safety-0.1.0".to_owned(),
        }
    }

    #[test]
    fn unsealed_reasons_are_distinct_and_documented() {
        assert_eq!(Unsealed::NotConfigured.code(), RECEIPT_UNSEALED);
        assert_eq!(Unsealed::SealFailed.code(), RECEIPT_SEAL_FAILED);
        assert_ne!(Unsealed::NotConfigured.code(), Unsealed::SealFailed.code());
        // The codes are part of the API contract.
        assert_eq!(RECEIPT_UNSEALED, "NEXUSZT_NOT_CONFIGURED");
        assert_eq!(RECEIPT_SEAL_FAILED, "SEAL_FAILED");
    }

    #[test]
    fn a_sealed_evaluation_is_never_marked_unsealed() {
        let sealed_id = "07".repeat(32);
        let sealed = outcome(
            wire_evaluation(),
            "kkg-1.0.0".to_owned(),
            Some(sealed_id.clone()),
            Unsealed::SealFailed,
        );
        assert_eq!(sealed.receipt_id_hex, Some(sealed_id));
        assert_eq!(sealed.receipt_absent_reason, None);

        let failed = outcome(
            wire_evaluation(),
            "kkg-1.0.0".to_owned(),
            None,
            Unsealed::SealFailed,
        );
        assert_eq!(failed.receipt_id_hex, None);
        assert_eq!(failed.receipt_absent_reason, Some(RECEIPT_SEAL_FAILED));

        let unconfigured = outcome(
            wire_evaluation(),
            "kkg-1.0.0".to_owned(),
            None,
            Unsealed::NotConfigured,
        );
        assert_eq!(unconfigured.receipt_absent_reason, Some(RECEIPT_UNSEALED));
    }

    #[test]
    fn every_sidecar_failure_has_its_own_log_category() {
        let errors = [
            NexusError::Timeout,
            NexusError::Transport("internal detail".to_owned()),
            NexusError::Upstream { status: 503 },
            NexusError::Rejected {
                code: "KIND_NOT_ALLOWED".to_owned(),
                message: "internal detail".to_owned(),
                retryable: false,
            },
            NexusError::UnexpectedStatus { status: 302 },
            NexusError::MalformedResponse("internal detail".to_owned()),
            NexusError::Serialization("internal detail".to_owned()),
        ];
        let categories: Vec<&str> = errors.iter().map(nexus_failure_category).collect();
        let unique: std::collections::BTreeSet<&str> = categories.iter().copied().collect();
        assert_eq!(unique.len(), categories.len());
        // Only the category is loggable: never the error's own detail.
        for (error, category) in errors.iter().zip(&categories) {
            assert!(!category.contains("internal detail"), "{error:?}");
            assert!(!category.contains("KIND_NOT_ALLOWED"), "{error:?}");
        }
    }

    #[test]
    fn a_pending_receipt_is_reused_only_for_the_same_sealed_evaluation() {
        let fresh = wire_evaluation();
        let pending = PendingReceipt {
            evaluation: fresh.clone(),
            receipt_id: [7; 32],
            engine_version: fresh.engine_version.clone(),
            knowledge_version: "kkg-1.0.0".to_owned(),
        };
        assert!(pending.matches(&fresh, "kkg-1.0.0", 0));

        // The evaluation instant is not part of the identity: the retry
        // recomputes it.
        let mut replayed = fresh.clone();
        replayed.evaluated_at_epoch_s = 42;
        assert!(pending.matches(&replayed, "kkg-1.0.0", 0));

        // A different knowledge or engine version is a different evaluation.
        assert!(!pending.matches(&fresh, "kkg-2.0.0", 0));
        let other_engine = PendingReceipt {
            evaluation: fresh.clone(),
            receipt_id: [8; 32],
            engine_version: "safety-9.9.9".to_owned(),
            knowledge_version: "kkg-1.0.0".to_owned(),
        };
        assert!(!other_engine.matches(&fresh, "kkg-1.0.0", 0));

        // A member row newer than the sealed evaluation makes it stale.
        assert!(!pending.matches(&fresh, "kkg-1.0.0", 1));

        // Different verdict content is never reused.
        let mut changed = fresh.clone();
        changed.rts = sazn_proto::RtsLabel::Review;
        assert!(!pending.matches(&changed, "kkg-1.0.0", 0));

        // The display alias is not part of the identity (the sealed document
        // is reused as-is, alias included).
        let mut aliased = fresh.clone();
        aliased.by_member = vec![member_verdict(WireStatus::Safe)];
        let mut sealed = aliased.clone();
        if let Some(member) = sealed.by_member.first_mut() {
            member.member_alias = "Old alias".to_owned();
        }
        let pending_alias = PendingReceipt {
            evaluation: sealed,
            receipt_id: [9; 32],
            engine_version: aliased.engine_version.clone(),
            knowledge_version: "kkg-1.0.0".to_owned(),
        };
        assert!(pending_alias.matches(&aliased, "kkg-1.0.0", 0));
    }

    #[test]
    fn only_a_void_evaluation_discards_its_pending_receipt() {
        assert!(voids_pending_receipt(&AppError::Conflict {
            code: RECIPE_CHANGED,
            detail: String::new(),
        }));
        assert!(voids_pending_receipt(&AppError::NotFound));
        // A transient database failure keeps the receipt for the retry.
        assert!(!voids_pending_receipt(&AppError::Database(
            sqlx::Error::PoolTimedOut
        )));
        assert!(!voids_pending_receipt(&AppError::Internal));
    }
}
