//! Canonicalization of titles and ingredients for comparison only.

use std::collections::BTreeSet;

use corpus_extract::core_bridge::normalize_text;

/// Culinary stopwords that carry no identity signal.
pub const CULINARY_STOPWORDS: &[&str] = &[
    "receta",
    "de",
    "del",
    "la",
    "el",
    "los",
    "las",
    "con",
    "y",
    "en",
    "para",
    "por",
    "un",
    "una",
    "al",
    "se",
    "que",
    "casero",
    "casera",
    "facil",
    "fácil",
    "tradicional",
    "autentico",
    "auténtico",
    "rapido",
    "rápido",
    "bueno",
    "buena",
    "mejor",
    "original",
    "clasico",
    "clásico",
    "recipe",
    "for",
    "with",
    "and",
    "the",
    "a",
    "an",
    "of",
    "in",
    "on",
    "to",
    "easy",
    "homestyle",
    "traditional",
    "authentic",
    "classic",
    "best",
    "original",
    "grandma",
    "grandmas",
    "quick",
    "simple",
    "delicious",
    "tasty",
    "yummy",
    "homemade",
];

/// Normalizes a text for comparison (not for storage): shared engine
/// normalization, then culinary stopword removal.
#[must_use]
pub fn canonicalize_for_compare(text: &str) -> String {
    let normalized = normalize_text(text);
    let tokens: Vec<&str> = normalized
        .split_whitespace()
        .filter(|token| token.chars().count() > 1 && !CULINARY_STOPWORDS.contains(token))
        .collect();
    tokens.join(" ")
}

/// Canonical form of an ingredient name (drops leading quantities/units).
#[must_use]
pub fn canonicalize_ingredient(raw: &str) -> String {
    let parsed = corpus_extract::core_bridge::parse_ingredient_line(raw);
    canonicalize_for_compare(&parsed.nombre)
}

/// Word shingles of a canonical text.
#[must_use]
pub fn shingles(text: &str, size: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < size {
        return if text.is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        };
    }
    words.windows(size).map(|window| window.join(" ")).collect()
}

/// Hashed shingle set (stable across runs: FNV-1a + mix64).
#[must_use]
pub fn shingle_set(text: &str, size: usize) -> BTreeSet<u64> {
    shingles(text, size)
        .iter()
        .map(|shingle| crate::simhash::mix64(fnv1a(shingle)))
        .collect()
}

/// FNV-1a 64-bit hash.
#[must_use]
pub fn fnv1a(input: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::{canonicalize_for_compare, shingles};

    #[test]
    fn drops_stopwords_and_accents() {
        assert_eq!(
            canonicalize_for_compare("Receta Tradicional de Mole Poblano Fácil"),
            "mole poblano"
        );
    }

    #[test]
    fn shingles_are_word_windows() {
        assert_eq!(
            shingles("mole poblano con pollo", 2),
            vec!["mole poblano", "poblano con", "con pollo"]
        );
    }
}
