//! Text normalization shared by client and server.

use alloc::string::String;

/// Applies culinary text normalization.
///
/// Compatibility characters become ASCII (fraction glyphs expand to `n/d`,
/// superscript digits flatten, ligatures split), zero-width characters are
/// dropped, Latin accents fold to their base letter and whitespace collapses
/// to single spaces. The result is lowercase.
#[must_use]
pub fn normalize(input: &str) -> String {
    let mut folded = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            // Zero-width characters, soft hyphen and the Catalan middle dot.
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}' | '\u{00B7}' => {}
            // Space-like characters collapse into an ASCII space later.
            '\u{00A0}' | '\u{2007}' | '\u{2009}' | '\u{202F}' => folded.push(' '),
            // Compatibility fractions.
            '½' => folded.push_str("1/2"),
            '⅓' => folded.push_str("1/3"),
            '⅔' => folded.push_str("2/3"),
            '¼' => folded.push_str("1/4"),
            '¾' => folded.push_str("3/4"),
            '⅛' => folded.push_str("1/8"),
            // Superscript digits.
            '¹' => folded.push('1'),
            '²' => folded.push('2'),
            '³' => folded.push('3'),
            // Ligatures.
            'ﬀ' => folded.push_str("ff"),
            'ﬁ' => folded.push_str("fi"),
            'ﬂ' => folded.push_str("fl"),
            other => {
                for lower in fold_accent(other).to_lowercase() {
                    folded.push(lower);
                }
            }
        }
    }
    let mut out = String::with_capacity(folded.len());
    for word in folded.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Folds common Latin accents to their base letter.
fn fold_accent(character: char) -> char {
    match character {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'a',
        'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercase_and_collapses_whitespace() {
        assert_eq!(normalize("  Pimiento   Verde "), "pimiento verde");
    }

    #[test]
    fn expands_fraction_glyphs() {
        assert_eq!(normalize("½ taza"), "1/2 taza");
        assert_eq!(normalize("1½ cda"), "11/2 cda");
    }

    #[test]
    fn folds_spanish_accents() {
        assert_eq!(normalize("Café con leche"), "cafe con leche");
        assert_eq!(normalize("AÑO"), "ano");
    }

    #[test]
    fn folds_catalan_diacritics() {
        assert_eq!(normalize("Col·lecció d'ous"), "colleccio d'ous");
        assert_eq!(normalize("Ceba tendra"), "ceba tendra");
    }

    #[test]
    fn keeps_non_accented_words_intact() {
        assert_eq!(normalize("Una pizca de sal"), "una pizca de sal");
    }

    #[test]
    fn drops_zero_width_characters() {
        assert_eq!(normalize("sal\u{200B} molida"), "sal molida");
    }

    #[test]
    fn collapses_non_breaking_spaces() {
        assert_eq!(normalize("200\u{00A0}g"), "200 g");
    }

    #[test]
    fn flattens_superscripts_and_ligatures() {
        assert_eq!(normalize("m² ﬁno"), "m2 fino");
    }
}
