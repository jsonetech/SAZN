//! Verified Cook receipt: derives the attestation from server facts and
//! seals it through `NexusZT`.
//!
//! SOCIAL.md §1.2 defines a Verified Cook as `completed AND (every member
//! SAFE) AND feedback_present AND household != null`. [`crate::verified_cooks`]
//! records the row; this module produces the cryptographic attestation DESIGN
//! §0 promises ("cada Verified Cook es un atestado criptográfico").
//!
//! # Sources: the database, never the request
//!
//! Every input is read or derived server-side, in this order:
//!
//! 1. the cook session is completed for this account and recipe
//!    (`cook_sessions.completed_at IS NOT NULL`);
//! 2. the stored safety evaluation has every member `SAFE` - `WARNING` and
//!    `UNKNOWN` never attest;
//! 3. the evaluation describes exactly the current household members and is
//!    not older than the newest membership row (the ADR-0020 check);
//! 4. the member constraints did not change after the snapshot the evaluation
//!    read (ADR-0021);
//! 5. the session carries its feedback rating, `0..=500` centi-stars.
//!
//! # Anti-replay
//!
//! The receipt is sealed before the Verified Cook row is written. The unique
//! index on `verified_cooks(cook_session_id)` is the authority: a replay or a
//! concurrent second issue maps `23505` to [`IssueError::AlreadyAttested`], so
//! one session can never produce two receipts. Sealing first means a sealing
//! failure leaves no row behind (the cook stays retryable); the residue of a
//! lost race is a sealed receipt in the append-only `NexusZT` log that the
//! database refused to attribute, which proves nothing false.
//!
//! # Wiring
//!
//! [`issue`] is the production path of `POST /api/verified-cooks`
//! ([`crate::verified_cooks::create_verified_cook`]) when the deployment
//! configures a sealer: `SAZN_NEXUS_TOKEN` (with `SAZN_NEXUS_BASE_URL` and
//! `SAZN_NEXUS_TIMEOUT_MS`) builds a [`NexusClient`] over [`ReqwestTransport`]
//! through [`sealer_from_config`], and the endpoint returns the sealed receipt
//! identifiers. Without the token the endpoint keeps recording the Verified
//! Cook row without a receipt, and the response carries no receipt fields.
//!
//! What still has no caller, and why:
//!
//! - The evaluate endpoint is provisional (`pending_engine_wiring`): no
//!   production path stores `recipes.safety_evaluation`,
//!   `safety_engine_version`, `safety_knowledge_version` or
//!   `safety_receipt_id`, so [`crate::constraints::record_evaluation_snapshot`]
//!   stays callerless. Stamping the current constraint snapshot onto an older
//!   stored evaluation would claim it read constraints it never saw; the
//!   snapshot must be written by the engine in the same transaction as the
//!   evaluation, so wiring it from the stub would be wrong, not just
//!   incomplete.
//! - `NexusZT`'s `POST /v1/acp/receipt` exists upstream, but its kind registry
//!   admits only its own `Decision` and `AuditGap` kinds: a Verified Cook
//!   ([`ReceiptKind::VerifiedCook`], code 2) is refused as not attestable
//!   until the upstream registry admits SAZN's kinds. This client already
//!   speaks the endpoint's actual request and response shapes.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sazn_core::num::CentiStars;
use sazn_nexus::transport::Transport;
use sazn_nexus::{NexusClient, NexusError, ReqwestTransport, SealedReceipt};
use sazn_receipt::kinds::ReceiptKind;
use sazn_receipt::payloads::{OpaqueId, VerifiedCookAttestation};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::config::AppConfig;
use crate::constraints::constraints_are_fresh;
use crate::households::member_ref;
use crate::verified_cooks::{member_set_matches, stored_evaluation};

/// Boxed future returned by [`ReceiptSealer::seal`].
pub type SealFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SealedReceipt, NexusError>> + Send + 'a>>;

/// Seals one attestation through `NexusZT`.
///
/// The trait owns the network call so [`issue`] is testable without one:
/// production uses [`NexusClient`], tests use a fake that records the payload
/// and replays a canned receipt.
pub trait ReceiptSealer: Send + Sync {
    /// Submits `payload` as a receipt of `kind` and returns the sealed receipt.
    ///
    /// # Errors
    ///
    /// Returns [`NexusError`] when the sidecar is unreachable, times out,
    /// rejects the submission or answers outside the contract.
    fn seal<'a>(&'a self, kind: ReceiptKind, payload: &'a serde_json::Value) -> SealFuture<'a>;
}

impl<T: Transport> ReceiptSealer for NexusClient<T> {
    fn seal<'a>(&'a self, kind: ReceiptKind, payload: &'a serde_json::Value) -> SealFuture<'a> {
        Box::pin(self.post_receipt(kind, payload))
    }
}

/// Builds the production sealer from configuration, or `None` when the
/// sidecar bearer token (`SAZN_NEXUS_TOKEN`) is absent.
///
/// This is the `from_config` gate of the AI, voice and TTS services: the
/// feature exists only when its credentials do. The token is a secret: it
/// travels only inside the transport request and [`NexusClient`]'s `Debug`
/// prints it redacted.
///
/// # Errors
///
/// Returns [`NexusError`] when the HTTP transport cannot be built.
pub fn sealer_from_config(
    config: &AppConfig,
) -> Result<Option<Arc<dyn ReceiptSealer>>, NexusError> {
    let Some(token) = config.nexus_token.as_ref() else {
        return Ok(None);
    };
    let transport = ReqwestTransport::new(
        config.nexus_base_url.clone(),
        Duration::from_millis(config.nexus_timeout_ms),
    )?;
    let client = NexusClient::new(transport).with_bearer(token.expose().to_owned());
    Ok(Some(Arc::new(client)))
}

/// Why a Verified Cook receipt was refused.
///
/// The variants are stable API codes: a client branches on [`Self::code`],
/// never on the message text.
#[derive(Debug, thiserror::Error)]
pub enum IssueError {
    /// No completed cook session of this account and recipe.
    #[error("the cook session is not completed")]
    NotCompleted,
    /// The stored safety proof is missing, incomplete, or has a member that is
    /// not `SAFE` (`WARNING` and `UNKNOWN` never attest).
    #[error("the stored safety evaluation is missing or not every member is SAFE")]
    NotAllSafe,
    /// The evaluation does not describe the current household members.
    #[error("the safety evaluation does not describe the current household members")]
    MembershipChanged,
    /// A member constraint changed after the evaluation read them.
    #[error("the member constraints changed after the safety evaluation")]
    ConstraintsChanged,
    /// The cook session carries no valid feedback rating.
    #[error("the cook session has no feedback rating")]
    NoFeedback,
    /// The cook session already produced a Verified Cook.
    #[error("this cook session already produced a Verified Cook")]
    AlreadyAttested,
    /// The caller is not a member of the recipe's household.
    #[error("the caller is not a member of the recipe's household")]
    NotAMember,
    /// The sidecar did not seal the attestation.
    #[error("the receipt could not be sealed: {0}")]
    NotSealed(#[from] NexusError),
    /// The stored rows cannot fill the attestation payload.
    #[error("the stored rows cannot be attested")]
    NotAttestable,
    /// Postgres failed.
    #[error("database unavailable")]
    Database(#[from] sqlx::Error),
}

impl IssueError {
    /// Stable machine-readable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotCompleted => "COOK_NOT_COMPLETED",
            Self::NotAllSafe => "COOK_NOT_ALL_SAFE",
            Self::MembershipChanged => "COOK_MEMBERSHIP_CHANGED",
            Self::ConstraintsChanged => "COOK_CONSTRAINTS_CHANGED",
            Self::NoFeedback => "COOK_NO_FEEDBACK",
            // The same code the recording endpoint already returns.
            Self::AlreadyAttested => "COOK_ALREADY_ATTESTED",
            Self::NotAMember => "COOK_NOT_A_MEMBER",
            Self::NotSealed(_) => "RECEIPT_NOT_SEALED",
            Self::NotAttestable => "ATTESTATION_NOT_POSSIBLE",
            Self::Database(_) => "DATABASE_UNAVAILABLE",
        }
    }
}

/// Facts the attestation copies from the cook session row.
struct SessionFacts {
    /// Server-derived completion instant, seconds since the Unix epoch.
    completed_at_epoch_s: i64,
    /// Whether feedback was recorded.
    feedback_present: bool,
    /// Feedback rating in centi-stars, when recorded.
    feedback_rating_centi: Option<i16>,
}

/// Facts the attestation copies from the recipe row and its household.
struct RecipeProof {
    /// SHA-256(household id || the caller's uid): the salted member reference.
    household_ref: [u8; 32],
    /// The recipe's stored checksum, decoded to its 32 bytes.
    recipe_checksum: [u8; 32],
    /// The sealed safety receipt the stored evaluation came from.
    safety_receipt_id: [u8; 32],
    /// Engine version that produced the stored evaluation.
    engine_version: String,
    /// Knowledge version that produced the stored evaluation.
    knowledge_version: String,
}

/// One issued Verified Cook receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedReceipt {
    /// Row UUID of the Verified Cook the sealed receipt was attributed to.
    pub verified_cook_id: Uuid,
    /// Where the sidecar chained the attestation.
    pub sealed: SealedReceipt,
}

/// Issues the sealed Verified Cook receipt of one completed cook.
///
/// `uid` is the authenticated account; `recipe_id` and `cook_session_id` name
/// the stored rows. Every checked fact is read from the database, never from a
/// request body.
///
/// # Errors
///
/// Returns [`IssueError::NotCompleted`] without a completed session of this
/// account and recipe, [`IssueError::NotAllSafe`] when the stored safety proof
/// is missing, incomplete or not all-`SAFE`,
/// [`IssueError::MembershipChanged`] when it does not describe the current
/// household, [`IssueError::NotAMember`] when the caller is not one of that
/// household's members, [`IssueError::ConstraintsChanged`] when a member
/// constraint is newer than its snapshot, [`IssueError::NoFeedback`] without a
/// valid rating, [`IssueError::AlreadyAttested`] when the session already
/// produced a cook, [`IssueError::NotSealed`] when the sidecar fails,
/// [`IssueError::NotAttestable`] when the stored rows cannot fill the payload,
/// and [`IssueError::Database`] when Postgres fails.
pub async fn issue<S: ReceiptSealer + ?Sized>(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
    cook_session_id: Uuid,
    sealer: &S,
) -> Result<IssuedReceipt, IssueError> {
    // 1. The cook session is completed, for this account and recipe.
    let session = load_session(pool, uid, recipe_id, cook_session_id).await?;
    // 2-4. The stored safety proof, the current household and constraints.
    let proof = load_proof(pool, uid, recipe_id).await?;
    // 5. The feedback rating, from the session row.
    let rating_centi = rating_of(&session)?;
    let attestation = build_attestation(&proof, cook_session_id, &session, rating_centi);
    let payload = serde_json::to_value(attestation).map_err(|_| IssueError::NotAttestable)?;
    // Anti-replay fast path: the unique index below is the authority.
    if already_attested(pool, cook_session_id).await? {
        return Err(IssueError::AlreadyAttested);
    }
    let receipt = sealer.seal(ReceiptKind::VerifiedCook, &payload).await?;
    let verified_cook_id =
        reserve_session(pool, uid, recipe_id, cook_session_id, rating_centi, &proof).await?;
    Ok(IssuedReceipt {
        verified_cook_id,
        sealed: receipt,
    })
}

/// Loads the caller's session of `recipe_id`, requiring completion.
async fn load_session(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
    cook_session_id: Uuid,
) -> Result<SessionFacts, IssueError> {
    let row = sqlx::query(
        "SELECT completed_at IS NOT NULL AS completed, \
         EXTRACT(EPOCH FROM completed_at)::bigint AS completed_at_epoch_s, \
         feedback_present, feedback_rating_centi \
         FROM cook_sessions WHERE id = $1 AND uid = $2 AND recipe_id = $3",
    )
    .bind(cook_session_id)
    .bind(uid)
    .bind(recipe_id)
    .fetch_optional(pool)
    .await?
    .ok_or(IssueError::NotCompleted)?;
    let completed: bool = row.try_get("completed")?;
    let completed_at_epoch_s: Option<i64> = row.try_get("completed_at_epoch_s")?;
    if !completed {
        return Err(IssueError::NotCompleted);
    }
    Ok(SessionFacts {
        completed_at_epoch_s: completed_at_epoch_s.ok_or(IssueError::NotCompleted)?,
        feedback_present: row.try_get("feedback_present")?,
        feedback_rating_centi: row.try_get("feedback_rating_centi")?,
    })
}

/// Runs the safety, membership and constraints checks of one recipe and
/// returns the recipe facts the payload needs.
///
/// It reads the recipe, its household members, the newest membership instant,
/// the newest constraint instant and the stored evaluation from a single
/// snapshot, so every comparison sees one consistent household state.
async fn load_proof(pool: &PgPool, uid: &str, recipe_id: Uuid) -> Result<RecipeProof, IssueError> {
    let row = sqlx::query(
        "SELECT r.household_id, r.checksum, r.safety_evaluation, \
           r.constraints_snapshot_at, r.safety_engine_version, \
           r.safety_knowledge_version, r.safety_receipt_id, \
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
    .ok_or(IssueError::NotAttestable)?;
    let household_id: Option<Uuid> = row.try_get("household_id")?;
    let household_id = household_id.ok_or(IssueError::NotAttestable)?;
    // 2. Every member SAFE: WARNING and UNKNOWN are never proof of safety.
    let stored: Option<serde_json::Value> = row.try_get("safety_evaluation")?;
    let evaluation = stored_evaluation(stored.as_ref()).ok_or(IssueError::NotAllSafe)?;
    if !evaluation.all_members_safe() {
        return Err(IssueError::NotAllSafe);
    }
    // 3. Membership is current (ADR-0020), and the caller is one of it: the
    // recording endpoint's access check, kept when issue() replaces it.
    let member_uids: Vec<String> = row.try_get("member_uids")?;
    if !member_uids.iter().any(|member| member == uid) {
        return Err(IssueError::NotAMember);
    }
    let member_refs: Vec<[u8; 32]> = member_uids
        .iter()
        .map(|member| member_ref(household_id, member))
        .collect();
    let latest_join_epoch_s: i64 = row.try_get("latest_join_epoch_s")?;
    if evaluation.evaluated_at_epoch_s < latest_join_epoch_s
        || !member_set_matches(&evaluation, &member_refs)
    {
        return Err(IssueError::MembershipChanged);
    }
    // 4. Constraints are fresh (ADR-0021). With no constraint the household
    // has nothing the evaluation could have missed, the same vacuous pass the
    // Verified Cook gate applies.
    let constraints_snapshot_at: Option<DateTime<Utc>> = row.try_get("constraints_snapshot_at")?;
    let constraints_modified_at: Option<DateTime<Utc>> = row.try_get("constraints_modified_at")?;
    if constraints_modified_at.is_some()
        && !constraints_are_fresh(constraints_snapshot_at, constraints_modified_at)
    {
        return Err(IssueError::ConstraintsChanged);
    }
    let checksum: String = row.try_get("checksum")?;
    let recipe_checksum = decode_hash_hex(&checksum).ok_or(IssueError::NotAttestable)?;
    let safety_receipt: Option<Vec<u8>> = row.try_get("safety_receipt_id")?;
    let safety_receipt_id = safety_receipt
        .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok())
        .ok_or(IssueError::NotAttestable)?;
    let engine_version: Option<String> = row.try_get("safety_engine_version")?;
    let knowledge_version: Option<String> = row.try_get("safety_knowledge_version")?;
    Ok(RecipeProof {
        household_ref: member_ref(household_id, uid),
        recipe_checksum,
        safety_receipt_id,
        engine_version: engine_version.ok_or(IssueError::NotAttestable)?,
        knowledge_version: knowledge_version.ok_or(IssueError::NotAttestable)?,
    })
}

/// The session's feedback rating as a validated `0..=500` centi-star value.
fn rating_of(session: &SessionFacts) -> Result<CentiStars, IssueError> {
    if !session.feedback_present {
        return Err(IssueError::NoFeedback);
    }
    session
        .feedback_rating_centi
        .and_then(|rating| u16::try_from(rating).ok())
        .and_then(|rating| CentiStars::new(rating).ok())
        .ok_or(IssueError::NoFeedback)
}

/// The attestation payload: every field is a stored fact.
fn build_attestation(
    proof: &RecipeProof,
    cook_session_id: Uuid,
    session: &SessionFacts,
    rating_centi: CentiStars,
) -> VerifiedCookAttestation {
    VerifiedCookAttestation {
        recipe_checksum: proof.recipe_checksum,
        household_ref: proof.household_ref,
        safety_receipt_id: proof.safety_receipt_id,
        cook_session_id: OpaqueId::new(cook_session_id.into_bytes()),
        completed_at_epoch_s: session.completed_at_epoch_s,
        engine_version: proof.engine_version.clone(),
        knowledge_version: proof.knowledge_version.clone(),
        rating_centi,
    }
}

/// Whether the session already produced a Verified Cook.
async fn already_attested(pool: &PgPool, cook_session_id: Uuid) -> Result<bool, IssueError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM verified_cooks WHERE cook_session_id = $1)",
    )
    .bind(cook_session_id)
    .fetch_one(pool)
    .await?;
    Ok(exists)
}

/// Writes the Verified Cook row, attributing the sealed receipt to the
/// session, and returns its row UUID. The unique index on `cook_session_id`
/// is the anti-replay authority: a second row is `23505`, never a second
/// attestation.
async fn reserve_session(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
    cook_session_id: Uuid,
    rating_centi: CentiStars,
    proof: &RecipeProof,
) -> Result<Uuid, IssueError> {
    let rating_centi =
        i16::try_from(rating_centi.value()).map_err(|_| IssueError::NotAttestable)?;
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO verified_cooks \
         (id, recipe_id, uid, household_ref, all_members_safe, rating_centi, \
          completed, feedback_present, cook_session_id) \
         VALUES ($1, $2, $3, $4, true, $5, true, true, $6)",
    )
    .bind(id)
    .bind(recipe_id)
    .bind(uid)
    .bind(proof.household_ref.to_vec())
    .bind(rating_centi)
    .bind(cook_session_id)
    .execute(pool)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => Ok(id),
        Ok(_) => Err(IssueError::AlreadyAttested),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            Err(IssueError::AlreadyAttested)
        }
        Err(error) => Err(IssueError::Database(error)),
    }
}

/// Decodes a 32-byte hash from its 64 hex characters.
fn decode_hash_hex(value: &str) -> Option<[u8; 32]> {
    let bytes = value.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut hash = [0_u8; 32];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, pair) in hash.iter_mut().zip(pairs) {
        let [high, low] = pair;
        *slot = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(hash)
}

/// Value of one hex character.
fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use sazn_core::num::CentiStars;
    use sazn_nexus::{NexusError, SealedReceipt};
    use sazn_receipt::kinds::ReceiptKind;

    use super::{
        decode_hash_hex, rating_of, sealer_from_config, IssueError, ReceiptSealer, SealFuture,
        SessionFacts,
    };
    use crate::config::{AppConfig, Redacted};

    /// Sealer that records what it was asked to seal and replays a canned
    /// receipt, or a failure.
    struct FakeSealer {
        received: Mutex<Vec<(ReceiptKind, serde_json::Value)>>,
        fails: bool,
    }

    impl ReceiptSealer for FakeSealer {
        fn seal<'a>(&'a self, kind: ReceiptKind, payload: &'a serde_json::Value) -> SealFuture<'a> {
            if let Ok(mut guard) = self.received.lock() {
                guard.push((kind, payload.clone()));
            }
            let fails = self.fails;
            Box::pin(async move {
                if fails {
                    return Err(NexusError::Upstream { status: 503 });
                }
                Ok(SealedReceipt {
                    receipt_id: [7; 32],
                    leaf_index: 0,
                    tree_size: 1,
                    signature: vec![9; 64],
                    prev_hash: [8; 32],
                })
            })
        }
    }

    fn sealer() -> FakeSealer {
        FakeSealer {
            received: Mutex::new(Vec::new()),
            fails: false,
        }
    }

    fn session(feedback_present: bool, rating: Option<i16>) -> SessionFacts {
        SessionFacts {
            completed_at_epoch_s: 1_700_000_000,
            feedback_present,
            feedback_rating_centi: rating,
        }
    }

    #[test]
    fn error_codes_are_stable_and_distinct() {
        let codes = [
            IssueError::NotCompleted.code(),
            IssueError::NotAllSafe.code(),
            IssueError::MembershipChanged.code(),
            IssueError::ConstraintsChanged.code(),
            IssueError::NoFeedback.code(),
            IssueError::AlreadyAttested.code(),
            IssueError::NotAMember.code(),
            IssueError::NotSealed(NexusError::Timeout).code(),
            IssueError::NotAttestable.code(),
        ];
        let unique: std::collections::BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len());
        assert_eq!(IssueError::AlreadyAttested.code(), "COOK_ALREADY_ATTESTED");
    }

    #[test]
    fn hash_hex_needs_exactly_32_bytes_of_hex() {
        let hash = decode_hash_hex(&"ab".repeat(32));
        assert_eq!(hash, Some([0xab; 32]));
        // Either case is accepted; the stored value is not re-encoded.
        assert_eq!(decode_hash_hex(&"AB".repeat(32)), Some([0xab; 32]));
        assert_eq!(decode_hash_hex(&"ab".repeat(31)), None);
        assert_eq!(decode_hash_hex(&"ab".repeat(33)), None);
        assert_eq!(decode_hash_hex(&format!("{}zz", "ab".repeat(31))), None);
    }

    #[test]
    fn rating_requires_presence_and_the_documented_range() {
        assert!(matches!(
            rating_of(&session(false, Some(420))),
            Err(IssueError::NoFeedback)
        ));
        assert!(matches!(
            rating_of(&session(true, None)),
            Err(IssueError::NoFeedback)
        ));
        assert!(matches!(
            rating_of(&session(true, Some(-1))),
            Err(IssueError::NoFeedback)
        ));
        assert!(matches!(
            rating_of(&session(true, Some(501))),
            Err(IssueError::NoFeedback)
        ));
        assert_eq!(
            rating_of(&session(true, Some(0)))
                .ok()
                .map(CentiStars::value),
            Some(0)
        );
        assert_eq!(
            rating_of(&session(true, Some(500)))
                .ok()
                .map(CentiStars::value),
            Some(500)
        );
    }

    #[test]
    fn the_sealer_exists_only_with_a_configured_token() {
        assert!(matches!(
            sealer_from_config(&AppConfig::default()),
            Ok(None)
        ));
        let configured = AppConfig {
            nexus_token: Some(Redacted::new("nxs-super-secret".to_owned())),
            ..AppConfig::default()
        };
        assert!(matches!(sealer_from_config(&configured), Ok(Some(_))));
    }

    #[tokio::test]
    async fn the_trait_seals_the_verified_cook_kind() {
        let fake = sealer();
        let payload = serde_json::json!({"rating_centi": 420});
        let sealed = fake.seal(ReceiptKind::VerifiedCook, &payload).await.ok();
        assert_eq!(sealed.map(|receipt| receipt.tree_size), Some(1));
        let received = match fake.received.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        assert_eq!(received.len(), 1);
        let Some((kind, sent)) = received.first() else {
            return;
        };
        assert_eq!(*kind, ReceiptKind::VerifiedCook);
        assert_eq!(sent, &payload);
    }
}
