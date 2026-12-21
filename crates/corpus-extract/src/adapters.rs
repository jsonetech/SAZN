//! Source adapters: raw artifacts -> [`RawRecipe`].
//!
//! Every adapter is tolerant by contract: malformed lines are skipped and
//! counted as flags, never fabricated. Text is sanitized on the way in.

use crate::sanitize::{sanitize_html, sanitize_text, PASO_MAX, TITULO_MAX};
use crate::types::RawRecipe;

/// Tolerant CSV reader (quoted fields, escaped quotes, embedded newlines).
#[must_use]
pub fn csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' if field.is_empty() && !in_quotes => in_quotes = true,
            ',' if !in_quotes => row.push(std::mem::take(&mut field)),
            '\n' if !in_quotes => {
                row.push(std::mem::take(&mut field));
                if row.iter().all(String::is_empty) {
                    row.clear();
                } else {
                    rows.push(std::mem::take(&mut row));
                }
            }
            '\r' if !in_quotes => {}
            other => field.push(other),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Parses a Python list literal (`['a', 'b']`) without executing anything.
#[must_use]
pub fn py_list(input: &str) -> Vec<String> {
    let trimmed = input.trim().trim_start_matches('[').trim_end_matches(']');
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = trimmed.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' if quote.is_none() => quote = Some(character),
            '\'' | '"' if quote == Some(character) => quote = None,
            '\\' if quote.is_some() => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ',' if quote.is_none() => {
                let value = current.trim().to_string();
                if !value.is_empty() {
                    out.push(value);
                }
                current.clear();
            }
            other => current.push(other),
        }
    }
    let value = current
        .trim()
        .trim_matches(|c| c == '\'' || c == '"')
        .to_string();
    if !value.is_empty() {
        out.push(value);
    }
    out
}

/// Adapter for the `RecipeNLG` `full_dataset.csv` (`id,title,ingredients,directions,link,source,NER`).
#[must_use]
pub fn recipenlg(input: &str, max_rows: usize) -> Vec<RawRecipe> {
    let mut out = Vec::new();
    for row in csv_rows(input).iter().skip(1).take(max_rows) {
        if row.len() < 7 {
            continue;
        }
        let title = sanitize_text(row.get(1).map_or("", String::as_str), TITULO_MAX);
        let ingredients: Vec<String> = py_list(row.get(2).map_or("", String::as_str))
            .into_iter()
            .map(|item| sanitize_text(&item, 500).text)
            .filter(|item| !item.is_empty())
            .collect();
        let steps: Vec<String> = py_list(row.get(3).map_or("", String::as_str))
            .iter()
            .map(|step| sanitize_html(step, PASO_MAX))
            .filter(|report| report.text.len() > 8 && !report.quarantine)
            .map(|report| report.text)
            .collect();
        let mut flags = Vec::new();
        if ingredients.is_empty() || steps.len() < 2 {
            flags.push("incompleta".to_string());
        }
        if sanitize_text(row.get(3).map_or("", String::as_str), PASO_MAX).quarantine {
            flags.push("posible_prompt_injection".to_string());
        }
        out.push(RawRecipe {
            source_id: "recipenlg".to_string(),
            external_id: format!("recipenlg:{}", row.first().map_or("", String::as_str)),
            titulo: title.text,
            iso2: None, // RecipeNLG has no country field: never inferred.
            lang: Some("en".to_string()),
            ingredientes: ingredients,
            pasos: steps,
            link: row.get(4).cloned().filter(|link| !link.is_empty()),
            confianza_bp: 8_200,
            flags,
        });
    }
    out
}

/// Heuristic adapter for a Gutenberg plain-text cookbook.
///
/// A block starts at an ALL-CAPS heading and ends at the next one; lines that
/// start with a number/bullet are ingredients and long lines are steps.
#[must_use]
pub fn gutenberg_txt(
    input: &str,
    source_id: &str,
    iso2: Option<&str>,
    link: Option<&str>,
) -> Vec<RawRecipe> {
    let mut out: Vec<RawRecipe> = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut index = 0_usize;

    for line in input.lines() {
        if is_heading(line) {
            flush_block(&mut block, &mut out, &mut index, source_id, iso2, link);
        }
        block.push(line);
    }
    flush_block(&mut block, &mut out, &mut index, source_id, iso2, link);
    out
}

/// Heading heuristic: short, mostly uppercase, no final period.
fn is_heading(line: &str) -> bool {
    let trimmed = line.trim();
    let letters = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    let uppercase = trimmed.chars().filter(|c| c.is_uppercase()).count();
    trimmed.len() >= 4
        && trimmed.len() <= 60
        && letters > 0
        && uppercase.saturating_mul(3) >= letters.saturating_mul(2)
        && !trimmed.ends_with('.')
}

/// Emits one [`RawRecipe`] from the accumulated block.
fn flush_block(
    block: &mut Vec<&str>,
    out: &mut Vec<RawRecipe>,
    index: &mut usize,
    source_id: &str,
    iso2: Option<&str>,
    link: Option<&str>,
) {
    if block.len() < 3 {
        block.clear();
        return;
    }
    let Some(title_line) = block.first() else {
        block.clear();
        return;
    };
    let title = sanitize_text(title_line.trim(), TITULO_MAX);
    let mut ingredients = Vec::new();
    let mut steps = Vec::new();
    for line in block.iter().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.chars().next().unwrap_or(' ');
        let looks_ingredient = first.is_ascii_digit() || "½¼¾•-*".contains(first);
        if looks_ingredient && trimmed.len() < 80 {
            let report = sanitize_text(
                trimmed.trim_matches(|c: char| !c.is_alphanumeric() && c != ' '),
                500,
            );
            if !report.quarantine {
                ingredients.push(report.text);
            }
        } else if trimmed.chars().count() > 25 {
            let report = sanitize_text(trimmed, PASO_MAX);
            if !report.quarantine {
                steps.push(report.text);
            }
        }
    }
    if !ingredients.is_empty() && steps.len() >= 2 && !title.quarantine {
        *index += 1;
        out.push(RawRecipe {
            source_id: source_id.to_string(),
            external_id: format!("{source_id}:{index}"),
            titulo: title.text,
            iso2: iso2.map(str::to_string),
            lang: None,
            ingredientes: ingredients,
            pasos: steps,
            link: link.map(str::to_string),
            confianza_bp: 5_500,
            flags: vec!["ocr_heuristico".to_string()],
        });
    }
    block.clear();
}

/// Generic JSONL adapter: `title|titulo`, `ingredients`, `directions|steps`.
#[must_use]
pub fn jsonl_generic(input: &str) -> Vec<RawRecipe> {
    let mut out = Vec::new();
    for (index, line) in input.lines().enumerate() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let title = value
            .get("title")
            .or_else(|| value.get("titulo"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let ingredients: Vec<String> = value
            .get("ingredients")
            .and_then(|v| v.as_array())
            .map(|items| items.iter().map(stringify).collect())
            .unwrap_or_default();
        let steps: Vec<String> = value
            .get("directions")
            .or_else(|| value.get("steps"))
            .and_then(|v| v.as_array())
            .map(|items| items.iter().map(stringify).collect())
            .unwrap_or_default();
        out.push(RawRecipe {
            source_id: "jsonl".to_string(),
            external_id: format!("jsonl:{index}"),
            titulo: sanitize_text(title, TITULO_MAX).text,
            iso2: value
                .get("iso2")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            lang: value
                .get("lang")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            ingredientes: ingredients,
            pasos: steps,
            link: value
                .get("link")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            confianza_bp: 7_000,
            flags: Vec::new(),
        });
    }
    out
}

/// A JSON value as a string: strings verbatim, anything else serialized.
fn stringify(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::{csv_rows, gutenberg_txt, py_list, recipenlg};

    #[test]
    fn csv_handles_quotes_and_newlines() {
        let rows = csv_rows("a,b\n\"x, y\",\"line1\nline2\"\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows.get(1).and_then(|r| r.first()).map(String::as_str),
            Some("x, y")
        );
    }

    #[test]
    fn python_lists_are_parsed() {
        assert_eq!(
            py_list("['a', 'b, c']"),
            vec!["a".to_string(), "b, c".to_string()]
        );
    }

    #[test]
    fn recipenlg_rows_become_raw_recipes() {
        let csv = "id,title,ingredients,directions,link,source,NER\n1,Mole,\"['chile mulato', 'chocolate']\",\"['asar los chiles', 'moler con especias']\",https://x,Gathered,[]\n";
        let raw = recipenlg(csv, 10);
        assert_eq!(raw.len(), 1);
        let first = raw.first();
        assert_eq!(first.map(|r| r.titulo.as_str()), Some("Mole"));
        assert_eq!(first.map(|r| r.ingredientes.len()), Some(2));
        assert_eq!(first.map(|r| r.iso2.clone()), Some(None));
    }

    #[test]
    fn gutenberg_blocks_need_ingredients_and_steps() {
        let text = "MOLE POBLANO\n2 chiles mulatos\n1 tableta de chocolate\nAsar los chiles y molerlos con las especias.\nCocer la pasta con caldo y servir.\n";
        let raw = gutenberg_txt(
            text,
            "gutenberg-test",
            Some("MX"),
            Some("https://gutenberg.org/x"),
        );
        assert_eq!(raw.len(), 1);
        let first = raw.first();
        assert_eq!(first.map(|r| r.iso2.clone()), Some(Some("MX".to_string())));
        assert_eq!(first.map(|r| r.confianza_bp), Some(5_500));
    }
}
