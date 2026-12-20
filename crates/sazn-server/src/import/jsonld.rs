//! schema.org JSON-LD extraction from HTML scripts or a raw JSON document.
//!
//! The walker is defensive on purpose: pages embed arbitrary objects, arrays,
//! `@graph` wrappers and `@value` indirections, so every accessor ignores what
//! it does not understand instead of failing the whole document.

use scraper::{Html, Selector};
use serde_json::{Map, Value};

use super::{ImportWarning, RawRecipe};

/// Maximum nesting depth walked inside one JSON-LD value.
const MAX_DEPTH: u8 = 16;

/// Maximum raw instruction strings collected before cleaning caps them.
const MAX_RAW_STEPS: usize = 500;

/// Extracts the first schema.org Recipe from an HTML document's JSON-LD.
pub(crate) fn extract_from_html(
    html: &str,
    warnings: &mut Vec<ImportWarning>,
) -> Option<RawRecipe> {
    let document = Html::parse_document(html);
    let scripts = Selector::parse("script").ok()?;
    for script in document.select(&scripts) {
        if !is_json_ld(script.value().attr("type")) {
            continue;
        }
        let text: String = script.text().collect();
        match serde_json::from_str::<Value>(&text) {
            Ok(value) => {
                if let Some(recipe) = extract_from_value(&value) {
                    return Some(recipe);
                }
            }
            Err(_) => push_once(warnings, ImportWarning::InvalidJsonLd),
        }
    }
    None
}

/// Extracts the first schema.org Recipe from a raw JSON-LD document.
pub(crate) fn extract_from_json_text(
    text: &str,
    warnings: &mut Vec<ImportWarning>,
) -> Option<RawRecipe> {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        extract_from_value(&value)
    } else {
        push_once(warnings, ImportWarning::InvalidJsonLd);
        None
    }
}

/// Extracts the first schema.org Recipe object from a parsed value.
fn extract_from_value(value: &Value) -> Option<RawRecipe> {
    find_recipe_object(value, 0).map(build)
}

/// Appends `warning` once.
fn push_once(warnings: &mut Vec<ImportWarning>, warning: ImportWarning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

/// Whether a `type` attribute value is JSON-LD.
fn is_json_ld(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/ld+json"))
    })
}

/// Whether a `@type` value names schema.org's Recipe.
fn is_recipe_type(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(raw)) => type_matches(raw),
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).any(type_matches),
        _ => false,
    }
}

/// Matches `Recipe` with or without a `schema.org` URL prefix.
fn type_matches(raw: &str) -> bool {
    raw.rsplit('/')
        .next()
        .is_some_and(|last| last.eq_ignore_ascii_case("Recipe"))
}

/// Depth-bounded search for the first object whose `@type` is Recipe.
fn find_recipe_object(value: &Value, depth: u8) -> Option<&Map<String, Value>> {
    if depth > MAX_DEPTH {
        return None;
    }
    match value {
        Value::Object(map) => {
            if is_recipe_type(map.get("@type")) {
                return Some(map);
            }
            if let Some(graph) = map.get("@graph") {
                if let Some(found) = find_recipe_object(graph, depth + 1) {
                    return Some(found);
                }
            }
            map.values()
                .find_map(|child| find_recipe_object(child, depth + 1))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| find_recipe_object(item, depth + 1)),
        _ => None,
    }
}

/// Fills the raw recipe from a Recipe object.
fn build(recipe: &Map<String, Value>) -> RawRecipe {
    RawRecipe {
        title: recipe.get("name").and_then(first_text),
        description: recipe.get("description").and_then(first_text),
        author: recipe.get("author").and_then(author_name),
        servings: recipe.get("recipeYield").and_then(yield_text),
        prep_time: recipe.get("prepTime").and_then(first_text),
        cook_time: recipe.get("cookTime").and_then(first_text),
        total_time: recipe.get("totalTime").and_then(first_text),
        ingredients: recipe
            .get("recipeIngredient")
            .or_else(|| recipe.get("ingredients"))
            .map(all_texts)
            .unwrap_or_default(),
        steps: recipe
            .get("recipeInstructions")
            .map(collect_steps)
            .unwrap_or_default(),
        cuisine: recipe.get("recipeCuisine").and_then(first_text),
        category: recipe.get("recipeCategory").and_then(first_text),
        keywords: recipe.get("keywords").map(all_texts).unwrap_or_default(),
        image: recipe.get("image").and_then(image_url),
    }
}

/// First string in a value, following arrays, `@value` objects and nesting.
fn first_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(map) => map.get("@value").and_then(first_text),
        Value::Array(items) => items.iter().find_map(first_text),
        _ => None,
    }
}

/// Every string in a value, in document order.
fn all_texts(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_texts(value, &mut out);
    out
}

fn collect_texts(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Object(map) => {
            if let Some(inner) = map.get("@value") {
                collect_texts(inner, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_texts(item, out);
            }
        }
        _ => {}
    }
}

/// `recipeYield` may be a string or a bare number.
fn yield_text(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        other => first_text(other),
    }
}

/// Author may be a string, a Person object or an array of either.
fn author_name(value: &Value) -> Option<String> {
    match value {
        Value::String(name) => Some(name.clone()),
        Value::Object(map) => map.get("name").and_then(first_text),
        Value::Array(items) => items.iter().find_map(author_name),
        _ => None,
    }
}

/// Image may be a URL string, an `ImageObject` or an array of either.
fn image_url(value: &Value) -> Option<String> {
    match value {
        Value::String(url) => Some(url.clone()),
        Value::Object(map) => map
            .get("url")
            .and_then(first_text)
            .or_else(|| map.get("contentUrl").and_then(first_text)),
        Value::Array(items) => items.iter().find_map(image_url),
        _ => None,
    }
}

/// Flattens instructions: strings, `HowToStep` objects and `HowToSection` lists.
fn collect_steps(value: &Value) -> Vec<String> {
    let mut steps = Vec::new();
    push_steps(value, 0, &mut steps);
    steps
}

fn push_steps(value: &Value, depth: u8, steps: &mut Vec<String>) {
    if depth > MAX_DEPTH || steps.len() >= MAX_RAW_STEPS {
        return;
    }
    match value {
        Value::String(text) => steps.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                push_steps(item, depth + 1, steps);
            }
        }
        Value::Object(map) => {
            if let Some(list) = map.get("itemListElement") {
                push_steps(list, depth + 1, steps);
            } else if let Some(text) = map
                .get("text")
                .and_then(first_text)
                .or_else(|| map.get("name").and_then(first_text))
            {
                steps.push(text);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{extract_from_html, extract_from_json_text, extract_from_value};
    use crate::import::ImportWarning;

    fn raw(html: &str) -> Option<super::RawRecipe> {
        let mut warnings = Vec::new();
        extract_from_html(html, &mut warnings)
    }

    #[test]
    fn finds_recipe_inside_graph_and_arrays() {
        let value = json!({
            "@context": "https://schema.org",
            "@graph": [
                {"@type": "Organization", "name": "Kitchen"},
                [{"@type": "Recipe", "name": "Sopa"}]
            ]
        });
        let recipe = extract_from_value(&value);
        assert_eq!(recipe.and_then(|r| r.title), Some("Sopa".to_owned()));
    }

    #[test]
    fn type_matching_accepts_plain_and_prefixed_names() {
        let plain = json!({"@type": "Recipe", "name": "A"});
        let prefixed = json!({"@type": "https://schema.org/Recipe", "name": "B"});
        let array = json!({"@type": ["Thing", "Recipe"], "name": "C"});
        assert_eq!(
            extract_from_value(&plain).and_then(|r| r.title),
            Some("A".to_owned())
        );
        assert_eq!(
            extract_from_value(&prefixed).and_then(|r| r.title),
            Some("B".to_owned())
        );
        assert_eq!(
            extract_from_value(&array).and_then(|r| r.title),
            Some("C".to_owned())
        );
    }

    #[test]
    fn non_recipe_documents_yield_nothing() {
        let value = json!({"@type": "WebSite", "name": "No recipe"});
        assert!(extract_from_value(&value).is_none());
    }

    #[test]
    fn instructions_flatten_sections_and_nested_lists() {
        let value = json!({
            "@type": "Recipe",
            "recipeInstructions": [
                {"@type": "HowToSection", "itemListElement": [
                    {"@type": "HowToStep", "text": "Paso uno"},
                    {"@type": "HowToStep", "text": "Paso dos"}
                ]},
                "Paso tres"
            ]
        });
        let recipe = extract_from_value(&value);
        assert_eq!(
            recipe.map(|r| r.steps),
            Some(vec![
                "Paso uno".to_owned(),
                "Paso dos".to_owned(),
                "Paso tres".to_owned()
            ])
        );
    }

    #[test]
    fn deep_nesting_is_bounded() {
        // 200 nested arrays: must not recurse unbounded nor panic.
        let mut value = json!({"@type": "Recipe", "name": "Profundo"});
        for _ in 0..200 {
            value = json!([value]);
        }
        assert!(extract_from_value(&value).is_none());
    }

    #[test]
    fn malformed_script_is_skipped_with_a_warning() {
        let html = r#"<script type="application/ld+json">{ nope </script>"#;
        let mut warnings = Vec::new();
        assert!(extract_from_html(html, &mut warnings).is_none());
        assert_eq!(warnings, vec![ImportWarning::InvalidJsonLd]);
    }

    #[test]
    fn script_type_must_be_json_ld() {
        let html = r#"<script type="text/javascript">{"@type": "Recipe", "name": "No"}</script>"#;
        assert!(raw(html).is_none());
    }

    #[test]
    fn image_objects_and_arrays_resolve_to_a_url() {
        let value = json!({
            "@type": "Recipe",
            "image": [{"@type": "ImageObject", "url": "https://example.com/a.jpg"}]
        });
        assert_eq!(
            extract_from_value(&value).and_then(|r| r.image),
            Some("https://example.com/a.jpg".to_owned())
        );
    }

    #[test]
    fn raw_json_text_is_parsed() {
        let mut warnings = Vec::new();
        let recipe =
            extract_from_json_text(r#"{"@type": "Recipe", "name": "Crudo"}"#, &mut warnings);
        assert_eq!(recipe.and_then(|r| r.title), Some("Crudo".to_owned()));
        assert_eq!(warnings, Vec::new());
    }
}
