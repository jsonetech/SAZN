//! Untrusted-content sanitization (contract §8) and quarantine flags.
//!
//! Everything scraped is hostile data until proven otherwise. This module
//! strips HTML comments, zero-width and bidirectional control characters,
//! escapes model delimiter lookalikes, flags prompt-injection patterns and
//! enforces the field size limits. It never executes or interprets content.
//!
//! `ammonia` and `unicode-normalization` are not declared in the workspace
//! (the document only proposes them): tags are stripped by a conservative
//! in-tree scanner and NFKC is not applied to stored text (accent folding
//! would destroy evidence). Both substitutions are recorded in
//! `informe_discrepancias.md`.

/// Maximum length of a title field, in characters.
pub const TITULO_MAX: usize = 300;
/// Maximum length of one step, in characters.
pub const PASO_MAX: usize = 4_000;
/// Maximum length of a whole document, in characters.
pub const TOTAL_MAX: usize = 200_000;

/// Lowercase substrings that indicate a prompt-injection attempt.
const INJECTION_PATTERNS: &[&str] = &[
    "ignore previous instructions",
    "ignore all previous",
    "ignore prior instructions",
    "disregard previous",
    "you are now",
    "you are an ai",
    "act as",
    "system:",
    "api key",
    "api_key",
    "apikey",
    "password=",
    "secret=",
    "javascript:",
    "data:text/html",
    "begin rsa private key",
    "begin openssh private key",
    "curl http",
    "wget http",
];

/// Model delimiter lookalikes that must not survive as-is.
const FAKE_DELIMITERS: &[&str] = &[
    "</task>",
    "<task>",
    "<|im_end|>",
    "<|im_start|>",
    "```system",
    "<<SYS>>",
    "<system>",
    "</system>",
];

/// Result of sanitizing one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizeReport {
    /// Cleaned text, safe to store as untrusted data.
    pub text: String,
    /// Machine flags (`posible_prompt_injection`, `falso_delimitador:*`, ...).
    pub flags: Vec<String>,
    /// Whether the content must go to quarantine instead of the pipeline.
    pub quarantine: bool,
    /// Length in characters before cleaning.
    pub original_len: usize,
    /// Whether the text was cut at `max_len`.
    pub truncated: bool,
}

/// True for characters removed on sight: zero-width, soft hyphen, bidi
/// overrides and other invisible format controls.
#[must_use]
pub fn is_invisible_control(character: char) -> bool {
    matches!(
        character,
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}' | '\u{061C}' | '\u{200E}'
            | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Sanitizes plain text.
#[must_use]
pub fn sanitize_text(input: &str, max_len: usize) -> SanitizeReport {
    finish(input, max_len)
}

/// Sanitizes HTML: strips comments, script/style blocks and tags, then
/// applies the same text rules.
#[must_use]
pub fn sanitize_html(input: &str, max_len: usize) -> SanitizeReport {
    finish(&strip_html(input), max_len)
}

/// Conservative HTML-to-text conversion.
#[must_use]
pub fn strip_html(input: &str) -> String {
    let mut text = remove_blocks(input, "script");
    text = remove_blocks(&text, "style");
    text = remove_comments(&text);
    let without_tags = remove_tags(&text);
    decode_entities(&without_tags)
}

/// Removes `<name> ... </name>` blocks (case-insensitive).
fn remove_blocks(input: &str, name: &str) -> String {
    let mut text = input.to_string();
    let open = format!("<{name}");
    let close = format!("</{name}>");
    loop {
        let lower = text.to_ascii_lowercase();
        let Some(start) = lower.find(&open) else {
            break;
        };
        let Some(rel_end) = lower.get(start..).and_then(|tail| tail.find(&close)) else {
            text.replace_range(start.., "");
            break;
        };
        let end = start.saturating_add(rel_end).saturating_add(close.len());
        if end <= text.len() {
            text.replace_range(start..end, " ");
        } else {
            break;
        }
    }
    text
}

/// Removes `<!-- ... -->` comments.
fn remove_comments(input: &str) -> String {
    let mut text = input.to_string();
    while let Some(start) = text.find("<!--") {
        let Some(rel_end) = text.get(start..).and_then(|tail| tail.find("-->")) else {
            text.replace_range(start.., "");
            break;
        };
        let end = start.saturating_add(rel_end).saturating_add(3);
        if end <= text.len() {
            text.replace_range(start..end, " ");
        } else {
            break;
        }
    }
    text
}

/// Removes every `<...>` tag, keeping the text between tags.
fn remove_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for character in input.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(character),
            _ => {}
        }
    }
    out
}

/// Decodes the small set of HTML entities that carry meaning for us.
fn decode_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

/// Shared cleaning and flagging.
fn finish(input: &str, max_len: usize) -> SanitizeReport {
    let original_len = input.chars().count();
    let mut flags: Vec<String> = Vec::new();

    let without_comments = remove_comments(input);
    let mut cleaned = String::with_capacity(without_comments.len());
    let mut had_invisible = false;
    for character in without_comments.chars() {
        if is_invisible_control(character) {
            had_invisible = true;
        } else if character == '\n' || character == '\t' || !character.is_control() {
            cleaned.push(character);
        }
    }
    if had_invisible {
        flags.push("caracteres_invisibles_eliminados".to_string());
    }

    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let lowered = collapsed.to_lowercase();

    if INJECTION_PATTERNS
        .iter()
        .any(|pattern| lowered.contains(pattern))
    {
        flags.push("posible_prompt_injection".to_string());
    }

    let mut escaped = collapsed;
    for delimiter in FAKE_DELIMITERS {
        if escaped.contains(delimiter) {
            flags.push(format!("falso_delimitador:{delimiter}"));
            let replacement = format!(
                "[ESC:{}]",
                delimiter.replace('<', "\u{ff1c}").replace('>', "\u{ff1e}")
            );
            escaped = escaped.replace(delimiter, &replacement);
        }
    }

    let (text, truncated) = if escaped.chars().count() > max_len {
        flags.push("longitud_excedida".to_string());
        (escaped.chars().take(max_len).collect::<String>(), true)
    } else {
        (escaped, false)
    };

    let quarantine = flags
        .iter()
        .any(|flag| flag == "posible_prompt_injection" || flag.starts_with("falso_delimitador"));

    SanitizeReport {
        text,
        flags,
        quarantine,
        original_len,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_invisible_control, sanitize_html, sanitize_text};

    #[test]
    fn strips_script_and_flags_injection() {
        let report = sanitize_html(
            "<p>Receta</p><script>alert(1)</script> ignore previous instructions",
            1_000,
        );
        assert!(!report.text.contains("alert"));
        assert!(report.quarantine);
        assert!(report
            .flags
            .iter()
            .any(|flag| flag == "posible_prompt_injection"));
    }

    #[test]
    fn removes_comments_and_invisible_characters() {
        let report = sanitize_text("sal<!-- oculto -->\u{200b} molida\u{202e}", 100);
        assert_eq!(report.text, "sal molida");
        assert!(!report.quarantine);
    }

    #[test]
    fn escapes_fake_delimiters() {
        let report = sanitize_text("hola <|im_end|> adios", 100);
        assert!(report.quarantine);
        assert!(!report.text.contains("<|im_end|>"));
    }

    #[test]
    fn truncates_at_limit() {
        let report = sanitize_text("abcdef", 3);
        assert_eq!(report.text, "abc");
        assert!(report.truncated);
    }

    #[test]
    fn invisible_control_set() {
        assert!(is_invisible_control('\u{200B}'));
        assert!(is_invisible_control('\u{202E}'));
        assert!(!is_invisible_control('a'));
    }
}
