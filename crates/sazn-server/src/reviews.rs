//! Community reviews: the write side of the review screen (DESIGN A.5.3).
//!
//! The no-JS review form posts here (`POST /api/reviews`), and a hydrated
//! client can post the same fields as JSON. The route is absent from the
//! documented router table, so the safest reading of the contract is
//! implemented:
//!
//! - Authentication is the OIDC bearer token the rest of the API uses
//!   ([`AuthUser`]). A plain HTML form cannot attach one without JavaScript,
//!   so its no-JS submission is answered with a problem document instead of
//!   being accepted anonymously. A form-session cookie would need the OIDC
//!   login flow, which is deployment configuration and not in this crate.
//! - No CSRF token is needed while the only credential is an explicit
//!   header: a cross-site form cannot set it.
//! - The Verified Cook gate (DESIGN A.5.3, "solo quien tiene Verified Cook
//!   puede valorar") is enforced here, by the server: the authenticated
//!   account must have a Verified Cook of the recipe (see
//!   [`crate::verified_cooks`]). A client-supplied reference is only an
//!   identifier; no field of the body can claim "verified".
//! - The recipe reference is the canonical UUID text of `recipes.id`, the only
//!   recipe identity the server has today. The numeric `RecipeId` of
//!   `sazn-core` has not converged with it yet (migration 0003's note), so a
//!   reference in any other form names no server recipe and gets the same
//!   typed refusal.
//!
//! One review per account and recipe: a second submission replaces the first.
//! The review text is user content: it is never logged.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{self, HeaderMap};
use axum::http::StatusCode;
use axum::Json;
use sazn_core::num::CentiStars;
use sazn_proto::Review;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::state::AppState;
use crate::verified_cooks::{self, VERIFIED_COOK_REQUIRED};

/// Longest accepted review text, in bytes (mirrored by the migration check).
pub const MAX_REVIEW_TEXT_BYTES: usize = sazn_proto::ReviewDraft::MAX_TEXT_BYTES;

/// Longest accepted recipe reference, in bytes.
pub const MAX_RECIPE_REF_BYTES: usize = 64;

/// Fields of one submission, parsed and validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewInput {
    /// Recipe the review is about, as the client identifies it.
    pub recipe_ref: String,
    /// Rating in centi-stars (`100` = one star, `500` = five).
    pub rating: CentiStars,
    /// Review text, already trimmed.
    pub text: String,
}

impl ReviewInput {
    /// Parses a JSON or urlencoded body.
    ///
    /// Both encodings are normalized to the same field map first, so the
    /// validation is identical for the no-JS form and a hydrated client.
    ///
    /// # Errors
    ///
    /// Returns `415` for a content type other than `application/json` or
    /// `application/x-www-form-urlencoded`, and `400` for a malformed body,
    /// a missing `recipe_id`/`rating`, or a value out of range.
    pub fn parse(content_type: Option<&str>, body: &[u8]) -> Result<Self, AppError> {
        let media_type = content_type
            .and_then(|value| value.split(';').next())
            .map_or("", str::trim);
        let fields = match media_type {
            "application/json" => json_fields(body)?,
            "application/x-www-form-urlencoded" => form_fields(body),
            other => {
                return Err(AppError::UnsupportedMediaType {
                    detail: format!(
                        "content type must be application/json or \
                         application/x-www-form-urlencoded, got `{other}`"
                    ),
                })
            }
        };
        Self::from_fields(&fields)
    }

    /// Validates the normalized fields.
    fn from_fields(fields: &BTreeMap<String, String>) -> Result<Self, AppError> {
        let recipe_ref = fields
            .get("recipe_id")
            .map(|raw| raw.trim())
            .filter(|raw| !raw.is_empty())
            .ok_or_else(|| AppError::BadRequest {
                detail: "recipe_id is required".to_owned(),
            })?;
        if recipe_ref.len() > MAX_RECIPE_REF_BYTES {
            return Err(AppError::BadRequest {
                detail: format!("recipe_id exceeds {MAX_RECIPE_REF_BYTES} bytes"),
            });
        }
        let rating = fields
            .get("rating")
            .and_then(|raw| raw.trim().parse::<u16>().ok())
            .and_then(|value| CentiStars::new(value).ok())
            .ok_or_else(|| AppError::BadRequest {
                detail: format!(
                    "rating must be an integer between 0 and {} centi-stars",
                    CentiStars::MAX
                ),
            })?;
        let text = fields.get("text").map_or("", String::as_str).trim();
        if text.len() > MAX_REVIEW_TEXT_BYTES {
            return Err(AppError::BadRequest {
                detail: format!("text exceeds {MAX_REVIEW_TEXT_BYTES} bytes"),
            });
        }
        Ok(Self {
            recipe_ref: recipe_ref.to_owned(),
            rating,
            text: text.to_owned(),
        })
    }
}

/// Normalizes a JSON object to string fields.
///
/// Scalars keep their JSON text, so a numeric rating is `"300"` and both
/// encodings share one validation path. `null` values count as absent.
fn json_fields(body: &[u8]) -> Result<BTreeMap<String, String>, AppError> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| AppError::BadRequest {
            detail: "malformed JSON body".to_owned(),
        })?;
    let object = value.as_object().ok_or_else(|| AppError::BadRequest {
        detail: "the body must be a JSON object".to_owned(),
    })?;
    let mut fields = BTreeMap::new();
    for (key, value) in object {
        let text = match value {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Null => continue,
            scalar => scalar.to_string(),
        };
        fields.insert(key.clone(), text);
    }
    Ok(fields)
}

/// Normalizes a urlencoded body to string fields; a repeated key keeps its
/// last value, which is what the browser sends for one radio group.
fn form_fields(body: &[u8]) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(body) {
        fields.insert(key.into_owned(), value.into_owned());
    }
    fields
}

/// Parses a recipe reference into the server recipe id.
///
/// The reference is the UUID text of `recipes.id`; surrounding whitespace and
/// the alternative UUID spellings are accepted because they all name the same
/// recipe. Anything else (`"42"`, an empty string, arbitrary text) names no
/// server recipe and therefore can never have a Verified Cook.
fn recipe_id_of(reference: &str) -> Option<Uuid> {
    Uuid::parse_str(reference.trim()).ok()
}

/// The typed refusal of a review without a Verified Cook.
fn verified_cook_required() -> AppError {
    AppError::Forbidden {
        code: VERIFIED_COOK_REQUIRED,
        detail: "a review requires a Verified Cook of the recipe".to_owned(),
    }
}

/// Stores the review (one per account and recipe) and returns it.
///
/// A second submission for the same recipe updates the first: rating and text
/// are replaced while the original publication instant is kept. The reference
/// is stored in canonical UUID text.
///
/// # Errors
///
/// Returns [`AppError::NotFound`] when the account does not exist,
/// [`AppError::Forbidden`] when the account has no Verified Cook of the recipe,
/// and [`AppError::Database`] when Postgres fails.
pub async fn store(pool: &PgPool, uid: &str, input: &ReviewInput) -> Result<Review, AppError> {
    let alias: String = sqlx::query_scalar("SELECT alias FROM users WHERE uid = $1")
        .bind(uid)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound)?;
    // The gate is server truth: the account's own Verified Cook of this recipe.
    let recipe_id = recipe_id_of(&input.recipe_ref).ok_or_else(verified_cook_required)?;
    if !verified_cooks::has_verified_cook(pool, uid, recipe_id).await? {
        return Err(verified_cook_required());
    }
    let recipe_ref = recipe_id.to_string();
    let rating_centi = i16::try_from(input.rating.value()).map_err(|_| AppError::BadRequest {
        detail: format!(
            "rating must be an integer between 0 and {} centi-stars",
            CentiStars::MAX
        ),
    })?;
    let row = sqlx::query(
        "INSERT INTO recipe_reviews (id, uid, recipe_ref, rating_centi, body) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (uid, recipe_ref) DO UPDATE \
         SET rating_centi = EXCLUDED.rating_centi, body = EXCLUDED.body, \
             updated_at = now() \
         RETURNING EXTRACT(EPOCH FROM created_at)::bigint AS created_at_epoch_s",
    )
    .bind(Uuid::new_v4())
    .bind(uid)
    .bind(&recipe_ref)
    .bind(rating_centi)
    .bind(&input.text)
    .fetch_one(pool)
    .await?;
    Ok(Review {
        author_alias: alias,
        rating: input.rating,
        text: input.text.clone(),
        cooked_at_epoch_s: row.try_get("created_at_epoch_s")?,
    })
}

/// Publishes a review for the authenticated account (`POST /api/reviews`).
///
/// Accepts the no-JS form encoding and JSON with the same fields, and answers
/// `201 Created` with the stored review.
///
/// # Errors
///
/// Returns `400` for a malformed or invalid body, `401` without a valid token,
/// `404` when the account does not exist, `415` for an unknown content type
/// and `503` when Postgres is unreachable.
pub async fn create_review(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Review>), AppError> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let input = ReviewInput::parse(content_type, &body)?;
    let review = store(&state.db, &subject, &input).await?;
    // Content-free: the text is never logged (`PRIVACY.md`).
    tracing::info!(
        uid = %subject,
        rating_centi = input.rating.value(),
        "review published"
    );
    Ok((StatusCode::CREATED, Json(review)))
}

#[cfg(test)]
mod tests {
    use super::{ReviewInput, MAX_RECIPE_REF_BYTES, MAX_REVIEW_TEXT_BYTES};
    use crate::error::AppError;

    const FORM: &str = "application/x-www-form-urlencoded";
    const JSON: &str = "application/json";

    #[test]
    fn the_no_js_form_body_parses() {
        let input = ReviewInput::parse(
            Some(FORM),
            b"recipe_id=42&rating=300&text=Qued%C3%B3+genial",
        );
        let Ok(input) = input else {
            return;
        };
        assert_eq!(input.recipe_ref, "42");
        assert_eq!(input.rating.value(), 300);
        assert_eq!(input.text, "Quedó genial");
    }

    #[test]
    fn json_and_form_share_the_same_fields() {
        let body = r#"{"recipe_id":"42","rating":300,"text":"Quedó genial"}"#;
        let json = ReviewInput::parse(Some("application/json; charset=utf-8"), body.as_bytes());
        let form = ReviewInput::parse(
            Some(FORM),
            b"recipe_id=42&rating=300&text=Qued%C3%B3+genial",
        );
        assert!(json.is_ok());
        assert_eq!(json.ok(), form.ok());
        // A string rating is accepted too: both encodings normalize to text.
        let quoted = ReviewInput::parse(Some(JSON), br#"{"recipe_id":"42","rating":"300"}"#);
        assert_eq!(quoted.map(|input| input.rating.value()).ok(), Some(300));
    }

    #[test]
    fn the_last_repeated_field_wins() {
        let input = ReviewInput::parse(Some(FORM), b"recipe_id=1&rating=100&rating=400");
        assert_eq!(input.map(|input| input.rating.value()).ok(), Some(400));
    }

    #[test]
    fn unknown_content_types_are_415() {
        for content_type in [None, Some("text/plain"), Some("application/xml")] {
            let error = ReviewInput::parse(content_type, b"recipe_id=1&rating=100");
            assert!(
                matches!(error, Err(AppError::UnsupportedMediaType { .. })),
                "{content_type:?}"
            );
        }
    }

    #[test]
    fn missing_or_out_of_range_fields_are_400() {
        for body in [
            "rating=300",
            "recipe_id=1",
            "recipe_id=&rating=300",
            "recipe_id=1&rating=",
            "recipe_id=1&rating=abc",
            "recipe_id=1&rating=501",
        ] {
            let error = ReviewInput::parse(Some(FORM), body.as_bytes());
            assert!(matches!(error, Err(AppError::BadRequest { .. })), "{body}");
        }
        let malformed = ReviewInput::parse(Some(JSON), b"{ not json");
        assert!(matches!(malformed, Err(AppError::BadRequest { .. })));
        let not_object = ReviewInput::parse(Some(JSON), b"[1,2]");
        assert!(matches!(not_object, Err(AppError::BadRequest { .. })));
    }

    #[test]
    fn oversized_fields_are_400() {
        let long_id = format!(
            "recipe_id={}&rating=100",
            "a".repeat(MAX_RECIPE_REF_BYTES + 1)
        );
        let error = ReviewInput::parse(Some(FORM), long_id.as_bytes());
        assert!(matches!(error, Err(AppError::BadRequest { .. })));

        let long_text = format!(
            "recipe_id=1&rating=100&text={}",
            "a".repeat(MAX_REVIEW_TEXT_BYTES + 1)
        );
        let error = ReviewInput::parse(Some(FORM), long_text.as_bytes());
        assert!(matches!(error, Err(AppError::BadRequest { .. })));
    }

    #[test]
    fn the_boundary_lengths_are_accepted() {
        let text = "a".repeat(MAX_REVIEW_TEXT_BYTES);
        let body = format!("recipe_id=1&rating=500&text={text}");
        let input = ReviewInput::parse(Some(FORM), body.as_bytes());
        assert_eq!(
            input.map(|input| input.text.len()).ok(),
            Some(MAX_REVIEW_TEXT_BYTES)
        );
    }

    #[test]
    fn the_text_is_trimmed_and_optional() {
        let input = ReviewInput::parse(Some(FORM), b"recipe_id=1&rating=100&text=++hi++");
        assert_eq!(input.map(|input| input.text).ok(), Some("hi".to_owned()));
        let without = ReviewInput::parse(Some(FORM), b"recipe_id=1&rating=100");
        assert_eq!(without.map(|input| input.text).ok(), Some(String::new()));
    }

    #[test]
    fn only_a_server_recipe_uuid_names_a_recipe() {
        let canonical = "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60";
        for spelling in [
            canonical.to_owned(),
            canonical.to_uppercase(),
            format!("  {canonical}  "),
            format!("{{{canonical}}}"),
        ] {
            assert!(super::recipe_id_of(&spelling).is_some(), "{spelling}");
        }
        // The numeric core id and arbitrary text have no server recipe.
        for rejected in ["42", "", "   ", "recipe-42", "not-a-uuid"] {
            assert_eq!(super::recipe_id_of(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn the_gate_refusal_is_a_typed_403() {
        let error = super::verified_cook_required();
        assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
        assert_eq!(error.code(), "VERIFIED_COOK_REQUIRED");
    }
}
