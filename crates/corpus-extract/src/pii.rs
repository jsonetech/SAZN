//! PII scrubbing (contract F2.5) with count-only reporting.
//!
//! Deterministic, no LLM. Authors are replaced by a salted irreversible hash;
//! emails, phones and addresses become typed placeholders. The detected value
//! is never written to logs, reports or the scan document.

use serde::Serialize;

use crate::canonical::sha256_hex;

/// Categories tracked by the scan report.
pub const PII_CATEGORIES: &[&str] = &["autor", "email", "telefono", "direccion"];

/// Street words that, after a number, make an address (heuristic, per contract
/// "falsos positivos a revisión humana").
const STREET_WORDS: &[&str] = &[
    "calle",
    "avenida",
    "av.",
    "carrera",
    "cra.",
    "camino",
    "plaza",
    "paseo",
    "ruta",
    "via",
    "vía",
    "street",
    "st.",
    "road",
    "rd.",
    "avenue",
    "ave.",
    "lane",
    "ln.",
    "drive",
    "dr.",
    "boulevard",
    "blvd.",
    "court",
    "ct.",
    "way",
];

/// Prefixes that introduce an author line.
const AUTHOR_PREFIXES: &[&str] = &["by ", "por ", "autor:", "author:", "autora:"];

/// Per-category counts. Never the detected values.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PiiCounts {
    /// Author names detected and hashed.
    pub autor: usize,
    /// Email addresses detected.
    pub email: usize,
    /// Phone numbers detected.
    pub telefono: usize,
    /// Postal addresses detected.
    pub direccion: usize,
}

impl PiiCounts {
    /// Total entities detected.
    #[must_use]
    pub const fn total(self) -> usize {
        self.autor + self.email + self.telefono + self.direccion
    }

    /// Adds another count set into this one.
    pub fn add(&mut self, other: Self) {
        self.autor += other.autor;
        self.email += other.email;
        self.telefono += other.telefono;
        self.direccion += other.direccion;
    }
}

/// Report emitted per ingested source (format of the contract).
#[derive(Debug, Clone, Serialize)]
pub struct PiiScanReport {
    /// Stable source id.
    pub fuente_id: String,
    /// Records scanned.
    pub scanned_records: usize,
    /// Entities detected by category.
    pub categories: PiiCounts,
    /// Records where at least one entity was anonymized.
    pub anonymized: usize,
    /// Documented exceptions (for example, legally required attribution).
    pub exceptions: Vec<String>,
}

/// Scrubs one record.
///
/// Returns the scrubbed text and the per-category counts. The author value is
/// replaced by `autor_hash:<hex>` derived with the project salt.
#[must_use]
pub fn scrub_record(input: &str, salt: &str) -> (String, PiiCounts) {
    let mut counts = PiiCounts::default();
    let mut out: Vec<String> = Vec::new();

    for line in input.lines() {
        let trimmed = line.trim_start();
        let lowered = trimmed.to_lowercase();
        if let Some(prefix) = AUTHOR_PREFIXES.iter().find(|p| lowered.starts_with(*p)) {
            let value = trimmed.get(prefix.len()..).unwrap_or("").trim();
            if !value.is_empty() {
                counts.autor += 1;
                out.push(format!("autor_hash:{}", author_hash(value, salt)));
                continue;
            }
        }
        out.push(scrub_line(line, &mut counts));
    }

    (out.join("\n"), counts)
}

/// Irreversible salted hash of an author name (k-anonymity is applied when
/// aggregating, not per record).
#[must_use]
pub fn author_hash(author: &str, salt: &str) -> String {
    let digest = sha256_hex(format!("{salt}|{author}").as_bytes());
    digest.chars().take(16).collect()
}

/// Scrubs a single line, preserving whitespace-separated structure.
fn scrub_line(line: &str, counts: &mut PiiCounts) -> String {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut index = 0_usize;

    while let Some(token) = tokens.get(index) {
        if is_email(token) {
            counts.email += 1;
            out.push("[PII_EMAIL]".to_string());
            index += 1;
        } else if is_phone_piece(token) {
            // A phone may be split over several whitespace tokens:
            // "+34 600 123 456". Greedily consume phone-ish tokens.
            let mut digits = count_digits(token);
            let mut end = index + 1;
            while digits < 7 {
                match tokens.get(end) {
                    Some(next) if is_phone_piece(next) => {
                        digits += count_digits(next);
                        end += 1;
                    }
                    _ => break,
                }
            }
            if digits >= 7 {
                counts.telefono += 1;
                out.push("[PII_TELEFONO]".to_string());
                index = end;
            } else {
                for piece in tokens.iter().take(end).skip(index) {
                    out.push((*piece).to_string());
                }
                index = end;
            }
        } else if is_street_word(token) {
            // "Calle Mayor 12": consume the street word and the following
            // tokens up to the first one carrying a digit (max 3).
            let mut end = index + 1;
            let mut found_number = false;
            while end < tokens.len() && end <= index + 3 {
                if tokens
                    .get(end)
                    .is_some_and(|t| t.chars().any(|c| c.is_ascii_digit()))
                {
                    found_number = true;
                    end += 1;
                    break;
                }
                end += 1;
            }
            if found_number {
                counts.direccion += 1;
                out.push("[PII_DIRECCION]".to_string());
                index = end;
            } else {
                out.push((*token).to_string());
                index += 1;
            }
        } else if is_number_token(token)
            && tokens
                .get(index + 1)
                .is_some_and(|next| is_street_word(next))
        {
            // "12 Calle Mayor": number before the street word.
            counts.direccion += 1;
            out.push("[PII_DIRECCION]".to_string());
            index += 2;
        } else {
            out.push((*token).to_string());
            index += 1;
        }
    }
    out.join(" ")
}

/// A token that looks like an email.
fn is_email(token: &str) -> bool {
    let Some((local, domain)) = token.split_once('@') else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.ends_with('.') && !token.contains(',')
}

/// Digits in a token.
fn count_digits(token: &str) -> usize {
    token.chars().filter(char::is_ascii_digit).count()
}

/// A token made only of phone punctuation with at least one digit.
fn is_phone_piece(token: &str) -> bool {
    let has_digit = token.chars().any(|c| c.is_ascii_digit());
    let allowed = token
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '(' | ')' | '.'));
    has_digit && allowed
}

/// A token that is a street word.
fn is_street_word(token: &str) -> bool {
    STREET_WORDS.contains(&token.trim_matches(',').to_lowercase().as_str())
}

/// A token made of a house number.
fn is_number_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '#' | 'º' | 'n' | 'N'))
}

#[cfg(test)]
mod tests {
    use super::{scrub_record, PiiCounts};

    const SALT: &str = "test-salt";

    #[test]
    fn replaces_email_phone_and_address() {
        let input =
            "Contacto: maria.perez@example.com\nTel +34 600 123 456\nCalle Mayor 12, Madrid";
        let (out, counts) = scrub_record(input, SALT);
        assert_eq!(counts.email, 1);
        assert_eq!(counts.telefono, 1);
        assert_eq!(counts.direccion, 1);
        assert!(!out.contains("maria.perez@example.com"));
        assert!(!out.contains("600 123 456"));
        assert!(out.contains("[PII_EMAIL]"));
        assert!(out.contains("[PII_TELEFONO]"));
        assert!(out.contains("[PII_DIRECCION]"));
    }

    #[test]
    fn hashes_author_lines() {
        let (out, counts) = scrub_record("By Juana la Larga\n2 tazas de harina", SALT);
        assert_eq!(counts.autor, 1);
        assert!(out.starts_with("autor_hash:"));
        assert!(!out.contains("Juana"));
        // The hash is stable for the same salt.
        let (out2, _) = scrub_record("By Juana la Larga", SALT);
        assert_eq!(out.lines().next(), out2.lines().next());
    }

    #[test]
    fn counts_are_serialized_without_values() {
        let counts = PiiCounts {
            autor: 2,
            email: 0,
            telefono: 0,
            direccion: 1,
        };
        let json = serde_json::to_string(&counts).unwrap_or_default();
        assert!(!json.contains('@'));
        assert!(json.contains("\"autor\":2"));
        assert_eq!(counts.total(), 3);
    }
}
