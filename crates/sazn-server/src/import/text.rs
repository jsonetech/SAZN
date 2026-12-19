//! Text cleaning shared by the JSON-LD and microdata extractors.

use scraper::{ElementRef, Html};

/// Longest title kept, in characters.
pub(crate) const MAX_TITLE_CHARS: usize = 300;
/// Longest ingredient line kept, in characters.
pub(crate) const MAX_INGREDIENT_CHARS: usize = 500;
/// Longest step kept, in characters.
pub(crate) const MAX_STEP_CHARS: usize = 4_000;
/// Longest descriptive field kept (description, author, cuisine, category).
pub(crate) const MAX_METADATA_CHARS: usize = 2_000;
/// Longest image URL kept.
pub(crate) const MAX_URL_CHARS: usize = 2_048;
/// Largest serving count accepted from `recipeYield`.
pub(crate) const MAX_SERVINGS: u32 = 1_000;

/// One raw value after cleaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cleaned {
    /// Text with markup removed, whitespace collapsed and length capped.
    pub text: String,
    /// Active content was present or the value was truncated.
    pub suspicious: bool,
}

/// Strips markup and entities from `raw`, collapses whitespace, caps length.
pub(crate) fn clean(raw: &str, max_chars: usize) -> Cleaned {
    let flattened = collapse(&html_to_text(raw));
    let (text, truncated) = truncate(&flattened, max_chars);
    Cleaned {
        text,
        suspicious: looks_suspicious(raw) || truncated,
    }
}

/// Renders `raw` as text: markup is parsed and only text nodes survive.
///
/// Parsing even plain text is intentional: it decodes entities and drops any
/// tag, so a value can never smuggle markup into the imported recipe. Text
/// inside active elements (`script`, `style`, ...) is discarded.
fn html_to_text(raw: &str) -> String {
    let fragment = Html::parse_fragment(raw);
    let mut parts: Vec<String> = Vec::new();
    for element in fragment
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        if is_active_element(element) {
            continue;
        }
        for child in element.children() {
            if let Some(text) = child.value().as_text() {
                parts.push(text.text.to_string());
            }
        }
    }
    parts.join(" ")
}

/// Elements whose text content is code, never display text.
fn is_active_element(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "script" | "style" | "noscript" | "iframe" | "object" | "template"
    )
}

/// Collapses every whitespace run into one space and trims the ends.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Keeps at most `max_chars` characters; reports whether it cut anything.
fn truncate(text: &str, max_chars: usize) -> (String, bool) {
    let mut kept = String::new();
    let mut truncated = false;
    for (index, character) in text.chars().enumerate() {
        if index >= max_chars {
            truncated = true;
            break;
        }
        kept.push(character);
    }
    if truncated {
        while kept.ends_with(' ') {
            kept.pop();
        }
        kept.push_str("...");
    }
    (kept, truncated)
}

/// Active content or control characters that make a raw value untrustworthy.
fn looks_suspicious(raw: &str) -> bool {
    let lowered = raw.to_ascii_lowercase();
    lowered.contains("<script")
        || lowered.contains("javascript:")
        || lowered.contains("data:text/html")
        || raw
            .chars()
            .any(|character| character.is_control() && !character.is_whitespace())
}

/// Parses an ISO 8601 duration (`PT1H30M`) into whole seconds.
///
/// Only day and time components are supported; years and months return
/// `None` because a recipe time must be exact.
pub(crate) fn parse_iso_duration(raw: &str) -> Option<u32> {
    let mut characters = raw.trim().chars();
    if !characters.next()?.eq_ignore_ascii_case(&'P') {
        return None;
    }
    let mut seconds: u64 = 0;
    let mut number: u64 = 0;
    let mut digits_pending = false;
    let mut in_time = false;
    for character in characters {
        match character {
            't' | 'T' => in_time = true,
            '0'..='9' => {
                let digit = u64::from(character.to_digit(10)?);
                number = number.checked_mul(10)?.checked_add(digit)?;
                digits_pending = true;
            }
            'd' | 'D' => {
                seconds = seconds.checked_add(number.checked_mul(86_400)?)?;
                number = 0;
                digits_pending = false;
            }
            'h' | 'H' if in_time => {
                seconds = seconds.checked_add(number.checked_mul(3_600)?)?;
                number = 0;
                digits_pending = false;
            }
            'm' | 'M' if in_time => {
                seconds = seconds.checked_add(number.checked_mul(60)?)?;
                number = 0;
                digits_pending = false;
            }
            's' | 'S' if in_time => {
                seconds = seconds.checked_add(number)?;
                number = 0;
                digits_pending = false;
            }
            _ => return None,
        }
    }
    if digits_pending {
        return None;
    }
    u32::try_from(seconds).ok()
}

/// Extracts the serving count from `recipeYield`-style text.
///
/// Takes the first integer run and accepts it only within `1..=MAX_SERVINGS`.
pub(crate) fn parse_servings(raw: &str) -> Option<u32> {
    let mut digits = String::new();
    for character in raw.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
        } else if !digits.is_empty() {
            break;
        }
    }
    let value = digits.parse::<u32>().ok()?;
    (1..=MAX_SERVINGS).contains(&value).then_some(value)
}

/// Splits a keyword list on commas and semicolons, dropping empties.
pub(crate) fn split_keywords(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        clean, parse_iso_duration, parse_servings, split_keywords, MAX_INGREDIENT_CHARS,
        MAX_SERVINGS,
    };

    #[test]
    fn markup_is_stripped_and_entities_decoded() {
        let cleaned = clean("<p>200&nbsp;g de <b>harina</b></p>", MAX_INGREDIENT_CHARS);
        assert_eq!(cleaned.text, "200 g de harina");
        assert!(!cleaned.suspicious);
    }

    #[test]
    fn active_content_is_flagged_and_dropped() {
        let cleaned = clean("<script>alert(1)</script>sal", MAX_INGREDIENT_CHARS);
        assert_eq!(cleaned.text, "sal");
        assert!(cleaned.suspicious);
        let cleaned = clean("javascript:alert(1)", MAX_INGREDIENT_CHARS);
        assert!(cleaned.suspicious);
    }

    #[test]
    fn control_characters_are_flagged() {
        let cleaned = clean("sal\u{0000} molida", MAX_INGREDIENT_CHARS);
        assert!(cleaned.suspicious);
    }

    #[test]
    fn long_values_are_truncated_and_flagged() {
        let raw = "a".repeat(MAX_INGREDIENT_CHARS + 10);
        let cleaned = clean(&raw, MAX_INGREDIENT_CHARS);
        assert_eq!(cleaned.text.chars().count(), MAX_INGREDIENT_CHARS + 3);
        assert!(cleaned.text.ends_with("..."));
        assert!(cleaned.suspicious);
    }

    #[test]
    fn whitespace_is_collapsed() {
        let cleaned = clean("  1   huevo \n\n batido ", MAX_INGREDIENT_CHARS);
        assert_eq!(cleaned.text, "1 huevo batido");
    }

    #[test]
    fn iso_durations_parse_to_seconds() {
        let cases: &[(&str, Option<u32>)] = &[
            ("PT1H30M", Some(5_400)),
            ("PT15M", Some(900)),
            ("PT45S", Some(45)),
            ("P1DT2H", Some(93_600)),
            ("P2D", Some(172_800)),
            ("PT0S", Some(0)),
            ("", None),
            ("30 min", None),
            ("PT1H30", None),
            ("P1Y", None),
            ("PT1M30", None),
            ("1H", None),
        ];
        for (raw, expected) in cases {
            assert_eq!(parse_iso_duration(raw), *expected, "{raw}");
        }
    }

    #[test]
    fn servings_take_the_first_integer() {
        let cases: &[(&str, Option<u32>)] = &[
            ("4 raciones", Some(4)),
            ("4", Some(4)),
            ("Para 8 personas", Some(8)),
            ("4-6 raciones", Some(4)),
            ("0 raciones", None),
            ("sin raciones", None),
            ("1001 raciones", None),
        ];
        for (raw, expected) in cases {
            assert_eq!(parse_servings(raw), *expected, "{raw}");
        }
        assert_eq!(
            parse_servings(&MAX_SERVINGS.to_string()),
            Some(MAX_SERVINGS)
        );
    }

    #[test]
    fn keywords_split_on_commas_and_semicolons() {
        let keywords = split_keywords("tortilla, huevos; patatas ,,");
        assert_eq!(keywords, ["tortilla", "huevos", "patatas"]);
    }
}
