//! Structured recipe import: schema.org JSON-LD first, microdata fallback.
//!
//! No model runs here. The source is deterministic markup, so every imported
//! field carries an integer confidence derived from the source kind
//! (SAFETY.md §3.1: JSON-LD `9500`, microdata `8500`), capped at `4000` when
//! the raw value looks suspicious (active content, control characters or a
//! truncation). A recipe whose required fields are missing gets confidence
//! zero instead of a silently optimistic value.
//!
//! The URL path reuses the SSRF guard in [`crate::ssrf`] and honors
//! `robots.txt` before fetching a page (see [`robots`]). The parser itself is
//! pure: [`parse_recipe`] takes bytes plus a content type and never touches
//! the network, which is what makes the fixtures below deterministic.
//!
//! # Limits
//!
//! Bodies are capped at [`MAX_BODY_BYTES`] (the same 2 MiB the fetcher
//! enforces), lists at [`MAX_INGREDIENTS`]/[`MAX_STEPS`] entries and every
//! single field at the caps in [`text`]. Bodies are decoded with the charset
//! declared in `Content-Type` (UTF-8 when it is absent or unknown); bytes that
//! are not valid in that charset are rejected, never patched with replacement
//! characters.

#![allow(clippy::module_name_repetitions)]

mod jsonld;
mod microdata;
pub mod robots;
pub(crate) mod text;

#[cfg(test)]
mod test_support;

use encoding_rs::{Encoding, UTF_8};
use sazn_core::normalize::normalize;
use sazn_core::num::ConfidenceBp;
use serde::Serialize;

use crate::ssrf::MAX_BODY_BYTES;

pub use robots::{ensure_robots_allowed, RobotsRules, SAZN_PRODUCT_TOKEN};

/// Confidence of a clean JSON-LD value (SAFETY.md §3.1: 0.95).
pub const JSON_LD_CONFIDENCE_BP: u16 = 9_500;

/// Confidence of a clean microdata value (SAFETY.md §3.1: 0.85).
pub const MICRODATA_CONFIDENCE_BP: u16 = 8_500;

/// Ceiling for a suspicious value: the band of unverifiable data (0.40).
pub const SUSPICIOUS_CONFIDENCE_BP: u16 = 4_000;

/// Maximum ingredient lines kept from one document.
pub const MAX_INGREDIENTS: usize = 200;

/// Maximum instruction steps kept from one document.
pub const MAX_STEPS: usize = 200;

/// Where the structured data was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportSource {
    /// schema.org JSON-LD (`application/ld+json`).
    JsonLd,
    /// schema.org microdata attributes.
    Microdata,
    /// AI extraction (server-side only). Its fields never go through
    /// [`finalize`]: `sazn-safety` computes each confidence from verified
    /// evidence.
    Ai,
}

impl ImportSource {
    /// Base confidence for a clean field from this source, in basis points.
    ///
    /// For [`Self::Ai`] this is only the documented ceiling: AI fields are
    /// assigned per-field confidence from verified evidence, never this base.
    #[must_use]
    pub const fn base_confidence_bp(self) -> u16 {
        match self {
            Self::JsonLd => JSON_LD_CONFIDENCE_BP,
            Self::Microdata => MICRODATA_CONFIDENCE_BP,
            Self::Ai => 8_500,
        }
    }
}

/// A value extracted from the document, with the confidence it deserves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedField<T> {
    /// Cleaned value.
    pub value: T,
    /// Confidence in basis points (`0..=10000`).
    pub confidence: ConfidenceBp,
}

/// One ingredient line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedIngredient {
    /// Cleaned display text.
    pub text: String,
    /// `sazn-core` normalization of `text`, for matching against the KKG.
    pub normalized: String,
    /// Confidence in basis points.
    pub confidence: ConfidenceBp,
}

/// A recipe extracted from structured data. Every number is an integer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedRecipe {
    /// Source the fields came from.
    pub source: ImportSource,
    /// Recipe name. Empty with zero confidence when the page has none.
    pub title: ImportedField<String>,
    /// Short description.
    pub description: Option<ImportedField<String>>,
    /// Author, as written.
    pub author: Option<ImportedField<String>>,
    /// Serving count parsed from `recipeYield`.
    pub servings: Option<ImportedField<u32>>,
    /// Preparation time in whole seconds.
    pub prep_seconds: Option<ImportedField<u32>>,
    /// Cooking time in whole seconds.
    pub cook_seconds: Option<ImportedField<u32>>,
    /// Total time: declared, or the sum of prep and cook when both exist.
    pub total_seconds: Option<ImportedField<u32>>,
    /// Ingredient lines, in document order.
    pub ingredients: Vec<ImportedIngredient>,
    /// Instruction steps, in document order.
    pub steps: Vec<ImportedField<String>>,
    /// Cuisine, as written.
    pub cuisine: Option<ImportedField<String>>,
    /// Category (course or dish type), as written.
    pub category: Option<ImportedField<String>>,
    /// Keyword list, split and deduplicated.
    pub keywords: Vec<String>,
    /// Image URL, only when it is `http(s)`.
    pub image_url: Option<ImportedField<String>>,
    /// Overall confidence: the weakest required field, zero when any is absent.
    pub confidence: ConfidenceBp,
    /// What was missing, suspicious or dropped.
    pub warnings: Vec<ImportWarning>,
}

/// A non-fatal observation made during import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportWarning {
    /// A JSON-LD script was not valid JSON and was skipped.
    InvalidJsonLd,
    /// No recipe name was found.
    MissingTitle,
    /// No ingredients were found.
    MissingIngredients,
    /// No instruction steps were found.
    MissingSteps,
    /// No serving count was found.
    MissingServings,
    /// No time field was found.
    MissingTimes,
    /// The title carried active content or was truncated.
    SuspiciousTitle,
    /// An ingredient carried active content or was truncated.
    SuspiciousIngredient,
    /// A step carried active content or was truncated.
    SuspiciousStep,
    /// A metadata field carried active content or was truncated.
    SuspiciousMetadata,
    /// The document listed more entries than the import keeps.
    TooManyItems,
    /// The image URL was not `http(s)` and was dropped.
    DroppedImageUrl,
    /// An AI field cited no evidence, so its confidence is capped at 0.40.
    AiWithoutEvidence,
    /// An AI field cited evidence that does not appear in the source.
    AiFabricatedEvidence,
    /// An AI field carried active content or was truncated.
    AiSuspiciousContent,
}

/// Why a document could not be imported.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// Neither JSON-LD nor microdata held a schema.org Recipe.
    #[error("document has no schema.org Recipe structured data")]
    NoStructuredData,
    /// The content type is outside the import allowlist.
    #[error("content type `{0}` cannot be imported")]
    UnsupportedContentType(String),
    /// The body exceeds the import size limit.
    #[error("document exceeds {limit} bytes")]
    TooLarge {
        /// Limit that was exceeded.
        limit: usize,
    },
    /// `robots.txt` refused the fetch or could not be read.
    #[error("robots.txt does not allow this fetch: {reason}")]
    RobotsDenied {
        /// Safe explanation (path, status or transport summary).
        reason: String,
    },
    /// The body is not valid text in its declared charset.
    #[error("document is not valid `{charset}` text")]
    UndecodableBody {
        /// Charset the body was decoded with.
        charset: String,
    },
}

impl ImportError {
    /// Stable machine-readable code for the API problem document.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoStructuredData => "IMPORT_NO_STRUCTURED_DATA",
            Self::UnsupportedContentType(_) => "IMPORT_UNSUPPORTED_CONTENT_TYPE",
            Self::TooLarge { .. } => "IMPORT_TOO_LARGE",
            Self::RobotsDenied { .. } => "IMPORT_ROBOTS_DENIED",
            Self::UndecodableBody { .. } => "IMPORT_UNDECODABLE_BODY",
        }
    }
}

/// MIME types the importer can read.
const IMPORTABLE_MIME_TYPES: &[&str] = &[
    "text/html",
    "application/xhtml+xml",
    "application/ld+json",
    "application/json",
    "text/plain",
];

/// Rejects content types outside the import allowlist.
///
/// The URL fetcher already enforces its own MIME allowlist; this one is the
/// parser's narrower view (no XML, no images) and also guards the text route.
///
/// # Errors
///
/// Returns [`ImportError::UnsupportedContentType`] for a MIME type the
/// importer cannot read.
pub fn check_content_type(content_type: &str) -> Result<(), ImportError> {
    let mime = normalized_mime(content_type);
    if IMPORTABLE_MIME_TYPES.contains(&mime.as_str()) {
        Ok(())
    } else {
        Err(ImportError::UnsupportedContentType(mime))
    }
}

/// Parses a fetched (or pasted) document into a recipe.
///
/// JSON-LD is tried first; when an HTML document holds no valid JSON-LD
/// Recipe, microdata is the fallback.
///
/// # Errors
///
/// Returns [`ImportError::TooLarge`] over [`MAX_BODY_BYTES`],
/// [`ImportError::UnsupportedContentType`] for a MIME type outside the
/// allowlist, [`ImportError::UndecodableBody`] when the body is not valid in
/// its declared charset, and [`ImportError::NoStructuredData`] when no
/// schema.org Recipe is present.
pub fn parse_recipe(body: &[u8], content_type: &str) -> Result<ImportedRecipe, ImportError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(ImportError::TooLarge {
            limit: MAX_BODY_BYTES,
        });
    }
    check_content_type(content_type)?;
    let mime = normalized_mime(content_type);
    let document = decode_body(body, content_type)?;
    let mut warnings = Vec::new();
    let found = match mime.as_str() {
        "application/ld+json" | "application/json" | "text/plain" => {
            jsonld::extract_from_json_text(&document, &mut warnings)
                .map(|raw| (ImportSource::JsonLd, raw))
        }
        _ => parse_markup(&document, &mut warnings),
    };
    let (source, raw) = found.ok_or(ImportError::NoStructuredData)?;
    Ok(finalize(source, &raw, warnings))
}

/// Tries JSON-LD and then microdata inside an HTML document.
fn parse_markup(
    html: &str,
    warnings: &mut Vec<ImportWarning>,
) -> Option<(ImportSource, RawRecipe)> {
    if let Some(raw) = jsonld::extract_from_html(html, warnings) {
        return Some((ImportSource::JsonLd, raw));
    }
    microdata::extract_from_html(html).map(|raw| (ImportSource::Microdata, raw))
}

/// Strips parameters (`; charset=...`) and lowercases the MIME type.
fn normalized_mime(raw: &str) -> String {
    raw.split(';')
        .next()
        .map_or_else(String::new, |mime| mime.trim().to_ascii_lowercase())
}

/// The content type with its charset forced to UTF-8.
///
/// For text that is already decoded (a JSON string): its bytes are UTF-8 by
/// contract, so a charset copied from the original page must never
/// reinterpret them.
#[must_use]
pub fn with_utf8_charset(content_type: &str) -> String {
    format!("{}; charset=utf-8", normalized_mime(content_type))
}

/// Charset declared in a `Content-Type` header, when it names a known one.
///
/// The parameter name is case-insensitive and the value may be quoted. An
/// unknown label is `None`: a typo in the header falls back to UTF-8 instead
/// of failing the import.
fn charset_of(content_type: &str) -> Option<&'static Encoding> {
    content_type
        .split(';')
        .skip(1)
        .filter_map(|parameter| parameter.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
        .and_then(|(_, value)| Encoding::for_label(value.trim().trim_matches('"').as_bytes()))
}

/// Decodes a fetched body with its declared charset (UTF-8 when absent or
/// unknown).
///
/// Strict on purpose: bytes that are not valid in the declared charset are
/// rejected with [`ImportError::UndecodableBody`] instead of being patched
/// with U+FFFD, so a mis-declared page is reported rather than silently
/// imported with mangled ingredient names.
fn decode_body(body: &[u8], content_type: &str) -> Result<String, ImportError> {
    let encoding = charset_of(content_type).unwrap_or(UTF_8);
    let decoded = encoding
        .decode_without_bom_handling_and_without_replacement(body)
        .ok_or_else(|| ImportError::UndecodableBody {
            charset: encoding.name().to_owned(),
        })?
        .into_owned();
    // A byte-order mark is not content: a leading U+FEFF breaks JSON-LD and
    // carries no meaning inside the document.
    Ok(match decoded.strip_prefix('\u{feff}') {
        Some(stripped) => stripped.to_owned(),
        None => decoded,
    })
}

/// Fields as found in the markup, before cleaning and confidence assignment.
#[derive(Debug, Default)]
pub(crate) struct RawRecipe {
    pub(crate) title: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) servings: Option<String>,
    pub(crate) prep_time: Option<String>,
    pub(crate) cook_time: Option<String>,
    pub(crate) total_time: Option<String>,
    pub(crate) ingredients: Vec<String>,
    pub(crate) steps: Vec<String>,
    pub(crate) cuisine: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) keywords: Vec<String>,
    pub(crate) image: Option<String>,
}

/// Builds a valid `ConfidenceBp`, clamping into `0..=10000`.
fn bp(value: u16) -> ConfidenceBp {
    ConfidenceBp::new(value.min(ConfidenceBp::MAX)).unwrap_or(ConfidenceBp::ZERO)
}

/// Confidence for a field: the source base, capped when suspicious.
fn confidence_for(base: ConfidenceBp, suspicious: bool) -> ConfidenceBp {
    if suspicious {
        base.min(bp(SUSPICIOUS_CONFIDENCE_BP))
    } else {
        base
    }
}

/// Appends `warning` once.
fn push_warning(warnings: &mut Vec<ImportWarning>, warning: ImportWarning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

/// Cleans one optional text field.
fn text_field(
    raw: Option<&str>,
    max_chars: usize,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
    suspicious_warning: ImportWarning,
) -> Option<ImportedField<String>> {
    let raw = raw?;
    let cleaned = text::clean(raw, max_chars);
    if cleaned.text.is_empty() {
        return None;
    }
    if cleaned.suspicious {
        push_warning(warnings, suspicious_warning);
    }
    Some(ImportedField {
        value: cleaned.text,
        confidence: confidence_for(base, cleaned.suspicious),
    })
}

/// Cleans a raw list into capped fields, warning about drops and degradation.
fn text_list(
    raw_items: &[String],
    max_items: usize,
    max_chars: usize,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
    suspicious_warning: ImportWarning,
) -> Vec<ImportedField<String>> {
    if raw_items.len() > max_items {
        push_warning(warnings, ImportWarning::TooManyItems);
    }
    raw_items
        .iter()
        .take(max_items)
        .filter_map(|raw| text_field(Some(raw), max_chars, base, warnings, suspicious_warning))
        .collect()
}

/// Parses a time value: ISO 8601 duration first, then the `sazn-core` detector.
fn time_field(raw: Option<&str>, base: ConfidenceBp) -> Option<ImportedField<u32>> {
    let raw = raw?;
    let seconds = text::parse_iso_duration(raw).or_else(|| {
        sazn_core::detectors::detect_times(raw)
            .first()
            .map(|detection| detection.value.value())
    })?;
    if seconds == 0 {
        return None;
    }
    Some(ImportedField {
        value: seconds,
        confidence: base,
    })
}

/// Keeps an image URL only when it is `http(s)` and bounded.
fn image_field(
    raw: Option<&str>,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
) -> Option<ImportedField<String>> {
    let cleaned = text::clean(raw?, text::MAX_URL_CHARS);
    let lowered = cleaned.text.to_ascii_lowercase();
    if cleaned.text.is_empty()
        || !(lowered.starts_with("https://") || lowered.starts_with("http://"))
    {
        push_warning(warnings, ImportWarning::DroppedImageUrl);
        return None;
    }
    Some(ImportedField {
        value: cleaned.text,
        confidence: confidence_for(base, cleaned.suspicious),
    })
}

/// Overall confidence: the weakest required field, zero when any is absent.
fn overall_confidence(
    title: &ImportedField<String>,
    ingredients: &[ImportedIngredient],
    steps: &[ImportedField<String>],
    servings: Option<&ImportedField<u32>>,
    total: Option<&ImportedField<u32>>,
) -> ConfidenceBp {
    if title.value.is_empty() || ingredients.is_empty() || steps.is_empty() {
        return ConfidenceBp::ZERO;
    }
    let mut weakest = title.confidence;
    for ingredient in ingredients {
        weakest = weakest.min(ingredient.confidence);
    }
    for step in steps {
        weakest = weakest.min(step.confidence);
    }
    if let Some(servings) = servings {
        weakest = weakest.min(servings.confidence);
    }
    if let Some(total) = total {
        weakest = weakest.min(total.confidence);
    }
    weakest
}

/// Parsed time fields.
#[derive(Debug, Clone)]
struct Times {
    prep: Option<ImportedField<u32>>,
    cook: Option<ImportedField<u32>>,
    total: Option<ImportedField<u32>>,
}

/// Applies cleaning, caps, normalization and confidence to raw fields.
fn finalize(
    source: ImportSource,
    raw: &RawRecipe,
    mut warnings: Vec<ImportWarning>,
) -> ImportedRecipe {
    let base = bp(source.base_confidence_bp());
    let title = finalize_title(raw, base, &mut warnings);
    let steps = finalize_steps(raw, base, &mut warnings);
    let ingredients = finalize_ingredients(raw, base, &mut warnings);
    let servings = finalize_servings(raw, base, &mut warnings);
    let times = finalize_times(raw, base, &mut warnings);
    let keywords = finalize_keywords(raw);
    let description = text_field(
        raw.description.as_deref(),
        text::MAX_METADATA_CHARS,
        base,
        &mut warnings,
        ImportWarning::SuspiciousMetadata,
    );
    let author = text_field(
        raw.author.as_deref(),
        text::MAX_METADATA_CHARS,
        base,
        &mut warnings,
        ImportWarning::SuspiciousMetadata,
    );
    let cuisine = text_field(
        raw.cuisine.as_deref(),
        text::MAX_METADATA_CHARS,
        base,
        &mut warnings,
        ImportWarning::SuspiciousMetadata,
    );
    let category = text_field(
        raw.category.as_deref(),
        text::MAX_METADATA_CHARS,
        base,
        &mut warnings,
        ImportWarning::SuspiciousMetadata,
    );
    let image_url = image_field(raw.image.as_deref(), base, &mut warnings);
    let confidence = overall_confidence(
        &title,
        &ingredients,
        &steps,
        servings.as_ref(),
        times.total.as_ref(),
    );
    ImportedRecipe {
        source,
        title,
        description,
        author,
        servings,
        prep_seconds: times.prep,
        cook_seconds: times.cook,
        total_seconds: times.total,
        ingredients,
        steps,
        cuisine,
        category,
        keywords,
        image_url,
        confidence,
        warnings,
    }
}

/// Title: required, so its absence is a zero-confidence empty value.
fn finalize_title(
    raw: &RawRecipe,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
) -> ImportedField<String> {
    text_field(
        raw.title.as_deref(),
        text::MAX_TITLE_CHARS,
        base,
        warnings,
        ImportWarning::SuspiciousTitle,
    )
    .unwrap_or_else(|| {
        push_warning(warnings, ImportWarning::MissingTitle);
        ImportedField {
            value: String::new(),
            confidence: ConfidenceBp::ZERO,
        }
    })
}

/// Steps, capped and cleaned.
fn finalize_steps(
    raw: &RawRecipe,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
) -> Vec<ImportedField<String>> {
    let steps = text_list(
        &raw.steps,
        MAX_STEPS,
        text::MAX_STEP_CHARS,
        base,
        warnings,
        ImportWarning::SuspiciousStep,
    );
    if steps.is_empty() {
        push_warning(warnings, ImportWarning::MissingSteps);
    }
    steps
}

/// Ingredients, capped, cleaned and normalized for matching.
fn finalize_ingredients(
    raw: &RawRecipe,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
) -> Vec<ImportedIngredient> {
    if raw.ingredients.len() > MAX_INGREDIENTS {
        push_warning(warnings, ImportWarning::TooManyItems);
    }
    let mut ingredients: Vec<ImportedIngredient> = Vec::new();
    for raw_line in raw.ingredients.iter().take(MAX_INGREDIENTS) {
        let cleaned = text::clean(raw_line, text::MAX_INGREDIENT_CHARS);
        if cleaned.text.is_empty() {
            continue;
        }
        if cleaned.suspicious {
            push_warning(warnings, ImportWarning::SuspiciousIngredient);
        }
        ingredients.push(ImportedIngredient {
            normalized: normalize(&cleaned.text),
            text: cleaned.text,
            confidence: confidence_for(base, cleaned.suspicious),
        });
    }
    if ingredients.is_empty() {
        push_warning(warnings, ImportWarning::MissingIngredients);
    }
    ingredients
}

/// Serving count, when the page states a plausible one.
fn finalize_servings(
    raw: &RawRecipe,
    base: ConfidenceBp,
    warnings: &mut Vec<ImportWarning>,
) -> Option<ImportedField<u32>> {
    let servings = raw
        .servings
        .as_deref()
        .and_then(text::parse_servings)
        .map(|value| ImportedField {
            value,
            confidence: base,
        });
    if servings.is_none() {
        push_warning(warnings, ImportWarning::MissingServings);
    }
    servings
}

/// Times: declared values, total derived from prep + cook when absent.
fn finalize_times(raw: &RawRecipe, base: ConfidenceBp, warnings: &mut Vec<ImportWarning>) -> Times {
    let prep = time_field(raw.prep_time.as_deref(), base);
    let cook = time_field(raw.cook_time.as_deref(), base);
    let mut total = time_field(raw.total_time.as_deref(), base);
    if total.is_none() {
        if let (Some(prep), Some(cook)) = (&prep, &cook) {
            total = Some(ImportedField {
                value: prep.value.saturating_add(cook.value),
                confidence: prep.confidence.min(cook.confidence),
            });
        }
    }
    if prep.is_none() && cook.is_none() && total.is_none() {
        push_warning(warnings, ImportWarning::MissingTimes);
    }
    Times { prep, cook, total }
}

/// Keyword list: split, cleaned and deduplicated.
fn finalize_keywords(raw: &RawRecipe) -> Vec<String> {
    let mut keywords: Vec<String> = Vec::new();
    for raw_keyword in &raw.keywords {
        for keyword in text::split_keywords(raw_keyword) {
            let cleaned = text::clean(&keyword, text::MAX_METADATA_CHARS);
            if !cleaned.text.is_empty() && !keywords.contains(&cleaned.text) {
                keywords.push(cleaned.text);
            }
        }
    }
    keywords
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::robots::ensure_robots_allowed;
    use super::{
        check_content_type, parse_recipe, with_utf8_charset, ImportError, ImportSource,
        ImportWarning, JSON_LD_CONFIDENCE_BP, MICRODATA_CONFIDENCE_BP, SUSPICIOUS_CONFIDENCE_BP,
    };
    use crate::import::test_support::{fetcher, response, url};

    const JSON_LD_HTML: &str = r#"<!doctype html>
<html><head>
<script type="application/ld+json">
{
  "@context": "https://schema.org",
  "@graph": [
    {"@type": "WebSite", "name": "Example Kitchen"},
    {"@type": "Recipe",
     "name": "Tortilla de patatas",
     "description": "La clasica.",
     "author": {"@type": "Person", "name": "Ana"},
     "recipeYield": "4 raciones",
     "prepTime": "PT15M",
     "cookTime": "PT30M",
     "recipeIngredient": ["4 huevos", "2 patatas medianas", "1 cebolla"],
     "recipeInstructions": [
       {"@type": "HowToStep", "text": "Pelar y cortar las patatas."},
       {"@type": "HowToSection", "name": "Montaje", "itemListElement": [
         {"@type": "HowToStep", "text": "Batir los huevos y mezclar."}
       ]}
     ],
     "recipeCuisine": "Espanola",
     "recipeCategory": "Plato principal",
     "keywords": "tortilla, huevos",
     "image": "https://example.com/tortilla.jpg"
    }
  ]
}
</script>
</head><body></body></html>"#;

    #[test]
    fn parses_json_ld_with_graph() -> Result<(), Box<dyn Error>> {
        let recipe = parse_recipe(JSON_LD_HTML.as_bytes(), "text/html; charset=utf-8")?;
        assert_eq!(recipe.source, ImportSource::JsonLd);
        assert_eq!(recipe.title.value, "Tortilla de patatas");
        assert_eq!(recipe.title.confidence.value(), JSON_LD_CONFIDENCE_BP);
        assert_eq!(recipe.servings.as_ref().map(|s| s.value), Some(4));
        assert_eq!(recipe.prep_seconds.as_ref().map(|s| s.value), Some(900));
        assert_eq!(recipe.cook_seconds.as_ref().map(|s| s.value), Some(1_800));
        // Total is derived from prep + cook when the page does not declare it.
        assert_eq!(recipe.total_seconds.as_ref().map(|s| s.value), Some(2_700));
        assert_eq!(recipe.ingredients.len(), 3);
        assert_eq!(
            recipe.ingredients.first().map(|i| i.text.as_str()),
            Some("4 huevos")
        );
        assert_eq!(
            recipe.ingredients.first().map(|i| i.normalized.as_str()),
            Some("4 huevos")
        );
        assert_eq!(recipe.steps.len(), 2);
        assert_eq!(
            recipe.steps.get(1).map(|s| s.value.as_str()),
            Some("Batir los huevos y mezclar.")
        );
        assert_eq!(
            recipe.author.as_ref().map(|a| a.value.as_str()),
            Some("Ana")
        );
        assert_eq!(recipe.keywords, ["tortilla", "huevos"]);
        assert_eq!(recipe.confidence.value(), JSON_LD_CONFIDENCE_BP);
        assert_eq!(recipe.warnings, Vec::new());
        Ok(())
    }

    #[test]
    fn missing_fields_degrade_to_zero_confidence() -> Result<(), Box<dyn Error>> {
        let html = r#"<script type="application/ld+json">
            {"@type": "Recipe", "name": "Solo nombre y un ingrediente",
             "recipeIngredient": ["1 huevo"]}
        </script>"#;
        let recipe = parse_recipe(html.as_bytes(), "text/html")?;
        assert_eq!(recipe.steps, Vec::new());
        assert_eq!(recipe.confidence.value(), 0);
        assert!(recipe.warnings.contains(&ImportWarning::MissingSteps));
        assert!(recipe.warnings.contains(&ImportWarning::MissingServings));
        assert!(recipe.warnings.contains(&ImportWarning::MissingTimes));
        Ok(())
    }

    #[test]
    fn without_a_title_the_recipe_cannot_be_trusted() -> Result<(), Box<dyn Error>> {
        let html = r#"<script type="application/ld+json">
            {"@type": "Recipe", "recipeIngredient": ["1 huevo"],
             "recipeInstructions": ["Cocer."]}
        </script>"#;
        let recipe = parse_recipe(html.as_bytes(), "text/html")?;
        assert_eq!(recipe.title.value, "");
        assert_eq!(recipe.title.confidence.value(), 0);
        assert_eq!(recipe.confidence.value(), 0);
        assert!(recipe.warnings.contains(&ImportWarning::MissingTitle));
        Ok(())
    }

    #[test]
    fn suspicious_json_ld_is_capped() -> Result<(), Box<dyn Error>> {
        // `\u003c` keeps the closing tag escaped, as real pages do, so the
        // HTML parser does not terminate the script early.
        let html = r#"<script type="application/ld+json">
            {"@type": "Recipe",
             "name": "\u003cscript\u003ealert(1)\u003c/script\u003eTarta",
             "image": "javascript:alert(1)",
             "recipeIngredient": ["200 g harina"],
             "recipeInstructions": ["Mezclar."]}
        </script>"#;
        let recipe = parse_recipe(html.as_bytes(), "text/html")?;
        assert_eq!(recipe.title.value, "Tarta");
        assert_eq!(recipe.title.confidence.value(), SUSPICIOUS_CONFIDENCE_BP);
        assert!(recipe.warnings.contains(&ImportWarning::SuspiciousTitle));
        assert!(recipe.image_url.is_none());
        assert!(recipe.warnings.contains(&ImportWarning::DroppedImageUrl));
        assert_eq!(recipe.confidence.value(), SUSPICIOUS_CONFIDENCE_BP);
        Ok(())
    }

    #[test]
    fn malformed_json_ld_falls_back_to_microdata() -> Result<(), Box<dyn Error>> {
        let html = r#"<html><head>
            <script type="application/ld+json">{ not json </script>
            </head><body>
            <div itemscope itemtype="https://schema.org/Recipe">
              <h1 itemprop="name">Pa amb tomaquet</h1>
              <meta itemprop="recipeYield" content="2">
              <ul>
                <li itemprop="recipeIngredient">2 rebanadas de pan</li>
                <li itemprop="recipeIngredient">1 tomate maduro</li>
              </ul>
              <div itemprop="recipeInstructions" itemscope itemtype="https://schema.org/HowToStep">
                <span itemprop="text">Untar el tomate en el pan.</span>
              </div>
            </div></body></html>"#;
        let recipe = parse_recipe(html.as_bytes(), "text/html")?;
        assert_eq!(recipe.source, ImportSource::Microdata);
        assert_eq!(recipe.title.value, "Pa amb tomaquet");
        assert_eq!(recipe.title.confidence.value(), MICRODATA_CONFIDENCE_BP);
        assert_eq!(recipe.servings.as_ref().map(|s| s.value), Some(2));
        assert_eq!(recipe.ingredients.len(), 2);
        assert_eq!(recipe.steps.len(), 1);
        assert!(recipe.warnings.contains(&ImportWarning::InvalidJsonLd));
        Ok(())
    }

    #[test]
    fn json_ld_wins_over_microdata_when_both_exist() -> Result<(), Box<dyn Error>> {
        let html = r#"<html><body>
            <script type="application/ld+json">
              {"@type": "Recipe", "name": "JSON-LD gana",
               "recipeIngredient": ["1 huevo"], "recipeInstructions": ["Cocer."]}
            </script>
            <div itemscope itemtype="https://schema.org/Recipe">
              <h1 itemprop="name">Microdata pierde</h1>
            </div></body></html>"#;
        let recipe = parse_recipe(html.as_bytes(), "text/html")?;
        assert_eq!(recipe.source, ImportSource::JsonLd);
        assert_eq!(recipe.title.value, "JSON-LD gana");
        Ok(())
    }

    #[test]
    fn raw_json_ld_document_is_accepted() -> Result<(), Box<dyn Error>> {
        let body = r#"{"@context": "https://schema.org", "@type": "Recipe",
            "name": "Solo JSON", "recipeIngredient": ["1 huevo"],
            "recipeInstructions": ["Cocer."]}"#;
        let recipe = parse_recipe(body.as_bytes(), "application/ld+json")?;
        assert_eq!(recipe.source, ImportSource::JsonLd);
        assert_eq!(recipe.title.value, "Solo JSON");
        Ok(())
    }

    #[test]
    fn html_without_structured_data_is_an_error() {
        let result = parse_recipe(b"<html><body><p>Hola</p></body></html>", "text/html");
        assert_eq!(result, Err(ImportError::NoStructuredData));
    }

    #[test]
    fn non_html_content_type_is_rejected() {
        assert_eq!(
            parse_recipe(b"binary", "image/png"),
            Err(ImportError::UnsupportedContentType("image/png".to_owned()))
        );
        assert!(check_content_type("application/xml").is_err());
        assert!(check_content_type("text/html; charset=utf-8").is_ok());
    }

    /// Encodes `text` as Windows-1252 bytes (the wire form of ISO-8859-1).
    fn latin1(text: &str) -> Vec<u8> {
        let (bytes, _, unmappable) = encoding_rs::WINDOWS_1252.encode(text);
        assert!(!unmappable, "fixture is Latin-1 encodable");
        bytes.into_owned()
    }

    #[test]
    fn latin1_body_is_decoded_by_the_declared_charset() -> Result<(), Box<dyn Error>> {
        let html = r#"<script type="application/ld+json">
            {"@type": "Recipe", "name": "Tortilla de patatas",
             "description": "La clásica", "recipeIngredient": ["2 patatas"],
             "recipeInstructions": ["Pelar y cortar."]}
        </script>"#;
        // Quoted charset parameter: both forms occur in the wild.
        let recipe = parse_recipe(&latin1(html), "text/html; charset=\"iso-8859-1\"")?;
        assert_eq!(recipe.title.value, "Tortilla de patatas");
        assert_eq!(
            recipe
                .description
                .as_ref()
                .map(|field| field.value.as_str()),
            Some("La clásica")
        );
        Ok(())
    }

    #[test]
    fn unknown_charset_falls_back_to_utf8() -> Result<(), Box<dyn Error>> {
        let html = r#"<script type="application/ld+json">
            {"@type": "Recipe", "name": "Tortilla clásica",
             "recipeIngredient": ["2 patatas"], "recipeInstructions": ["Pelar."]}
        </script>"#;
        // A typo in the header must not mangle a UTF-8 page: "clásica" keeps
        // its accent instead of being read as windows-1252 ("clÃ¡sica").
        let recipe = parse_recipe(html.as_bytes(), "text/html; charset=bogus")?;
        assert_eq!(recipe.title.value, "Tortilla clásica");
        Ok(())
    }

    #[test]
    fn undecodable_body_is_rejected() {
        // A lone Latin-1 byte is not valid UTF-8: rejected, never patched
        // with a replacement character.
        let body = b"<script type=\"application/ld+json\">{\"name\": \"Caf\xe9\"}</script>";
        assert!(matches!(
            parse_recipe(body, "text/html; charset=utf-8"),
            Err(ImportError::UndecodableBody { .. })
        ));
    }

    #[test]
    fn already_decoded_text_is_parsed_as_utf8() {
        // A charset copied from the original page never reinterprets a JSON
        // string, whose bytes are UTF-8 by contract.
        assert_eq!(
            with_utf8_charset("TEXT/HTML; charset=iso-8859-1"),
            "text/html; charset=utf-8"
        );
    }

    #[test]
    fn oversized_body_is_rejected() {
        let body = vec![b'a'; crate::ssrf::MAX_BODY_BYTES + 1];
        assert!(matches!(
            parse_recipe(&body, "text/html"),
            Err(ImportError::TooLarge { .. })
        ));
    }

    #[test]
    fn source_confidences_match_the_documented_table() {
        assert_eq!(ImportSource::JsonLd.base_confidence_bp(), 9_500);
        assert_eq!(ImportSource::Microdata.base_confidence_bp(), 8_500);
        assert!(
            ImportSource::JsonLd.base_confidence_bp()
                > ImportSource::Microdata.base_confidence_bp()
        );
    }

    #[tokio::test]
    async fn e2e_fetch_robots_then_parse_json_ld() -> Result<(), Box<dyn Error>> {
        let (fetcher, transport) = fetcher(vec![
            response(200, "text/plain", b"User-agent: *\nDisallow: /admin\n"),
            response(200, "text/html; charset=utf-8", JSON_LD_HTML.as_bytes()),
        ]);
        let target = url("https://example.com/recipes/tortilla")?;
        ensure_robots_allowed(&fetcher, &target).await?;
        let document = fetcher.fetch(&target).await?;
        let recipe = parse_recipe(&document.body, &document.content_type)?;
        assert_eq!(recipe.source, ImportSource::JsonLd);
        assert_eq!(recipe.title.value, "Tortilla de patatas");
        assert_eq!(recipe.ingredients.len(), 3);
        assert_eq!(
            transport.requested(),
            [
                "https://example.com/robots.txt".to_owned(),
                "https://example.com/recipes/tortilla".to_owned()
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn e2e_robots_disallow_stops_before_the_page_fetch() -> Result<(), Box<dyn Error>> {
        let (fetcher, transport) = fetcher(vec![response(
            200,
            "text/plain",
            b"User-agent: *\nDisallow: /recipes\n",
        )]);
        let target = url("https://example.com/recipes/tortilla")?;
        assert!(ensure_robots_allowed(&fetcher, &target).await.is_err());
        // The recipe page was never requested.
        assert_eq!(
            transport.requested(),
            ["https://example.com/robots.txt".to_owned()]
        );
        Ok(())
    }
}
