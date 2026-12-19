//! Ingredient records, name resolution and allergen lookup.
//!
//! Resolution follows SAFETY.md §4.3: exact alias match, then singular/plural
//! variants, then a conservative approximate match. Below the threshold the
//! answer is `None`; the safety engine turns that into `Unknown`, never `Safe`.

use alloc::string::String;
use alloc::vec::Vec;

use sazn_core::normalize::normalize;

pub use sazn_core::ids::CanonicalId;
pub use sazn_core::quantity::Quantity;

use crate::allergen::Allergen;
use crate::data;

/// Semantic version of the shipped ontology.
///
/// Every evaluation stores `engine_version` plus this `knowledge_version`, so a
/// cached verdict can be invalidated when the vocabulary changes.
pub const KNOWLEDGE_VERSION: &str = "kkg-1.0.0";

/// Minimum query length (in characters) accepted by the approximate matcher.
///
/// Short words are one edit away from too many things (`sal`/`sala`); guessing
/// there would be worse than answering `None`.
const APPROX_MIN_LEN: usize = 6;

/// One ingredient in the kitchen knowledge graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ingredient {
    /// Stable canonical id. Never reused and never renumbered.
    pub canonical_id: CanonicalId,
    /// Stable ASCII machine key (i18n key suffix, logs). Never localized.
    pub slug: &'static str,
    /// Normalized names (es/ca/en): lowercase ASCII with accents folded.
    /// The first name is the Spanish display name; the rest are synonyms and
    /// translations.
    pub names: &'static [&'static str],
    /// EU allergens the ingredient carries. Empty when it carries none.
    pub allergens: &'static [Allergen],
    /// Culinary density in thousandths of g/ml (RS-04: integers only), when a
    /// standard reference value exists.
    ///
    /// `None` means not established: volume↔mass conversion must then be
    /// refused (`ConversionUnavailable`), never guessed.
    pub density_milli_g_per_ml: Option<u32>,
}

impl Ingredient {
    /// The reference density as an exact rational in g/ml, when known.
    #[must_use]
    pub fn density(self) -> Option<Quantity> {
        self.density_milli_g_per_ml
            .and_then(|milli| Quantity::new(i64::from(milli), 1000).ok())
    }
}

/// Iterates every ingredient in the ontology.
pub fn all() -> impl Iterator<Item = &'static Ingredient> {
    data::CATEGORIES.iter().flat_map(|category| category.iter())
}

/// Returns the ingredient with `id`, or `None` when the id is unknown.
#[must_use]
pub fn ingredient(id: CanonicalId) -> Option<&'static Ingredient> {
    all().find(|ingredient| ingredient.canonical_id == id)
}

/// Returns the allergens carried by the ingredient `id`.
///
/// `Some(&[])` means "known ingredient, no EU allergen". `None` means the id is
/// not in the ontology and the verdict for it must be `Unknown`.
#[must_use]
pub fn allergens_of(id: CanonicalId) -> Option<&'static [Allergen]> {
    ingredient(id).map(|ingredient| ingredient.allergens)
}

/// Resolves free-text ingredient names to their canonical id.
///
/// The text is normalized first (case, accents, width), so `Gambas`, `gambas`
/// and `GAMBÁS` are the same query. The pipeline is the one in SAFETY.md §4.3:
/// exact alias match (synonyms across es/ca/en live in the same index), then
/// singular/plural variants, then an approximate match with a hard threshold
/// (one edit, query of at least [`APPROX_MIN_LEN`] characters, and a single
/// candidate). Anything below the threshold is `None`: an unknown ingredient
/// must surface as `Unknown` downstream, never as `Safe`.
#[must_use]
pub fn resolve(text: &str) -> Option<CanonicalId> {
    let normalized = normalize(text);
    if normalized.is_empty() {
        return None;
    }
    if let Some(id) = exact(&normalized) {
        return Some(id);
    }
    for variant in singular_plural_variants(&normalized) {
        if let Some(id) = exact(&variant) {
            return Some(id);
        }
    }
    approximate(&normalized)
}

/// Exact alias lookup. Aliases are stored normalized, so this is a plain
/// string comparison.
fn exact(name: &str) -> Option<CanonicalId> {
    all()
        .find(|ingredient| ingredient.names.contains(&name))
        .map(|ingredient| ingredient.canonical_id)
}

/// Minimum length of a singular candidate.
const MIN_PLURAL_STEM_LEN: usize = 4;

/// Candidate singular forms of a possibly plural query.
///
/// Covers the regular plurals of the three supported languages: Spanish and
/// Catalan `-s`/`-es`, English `-s`/`-es`/`-ies`, and the Catalan/Spanish
/// feminine `-es` → `-a` (`gambes` → `gamba`, `cebes` → `ceba`). Irregular
/// plurals (`nueces`, `pinyons`, ...) are listed explicitly as aliases in the
/// data.
fn singular_plural_variants(name: &str) -> Vec<String> {
    let mut variants = Vec::new();
    if let Some(stem) = name.strip_suffix("es") {
        variants.push(String::from(stem));
    }
    if let Some(stem) = name.strip_suffix('s') {
        variants.push(String::from(stem));
        if let Some(feminine) = stem.strip_suffix('e') {
            let mut candidate = String::from(feminine);
            candidate.push('a');
            variants.push(candidate);
        }
    }
    if let Some(stem) = name.strip_suffix("ies") {
        let mut candidate = String::from(stem);
        candidate.push('y');
        variants.push(candidate);
    }
    variants.retain(|variant| variant.chars().count() >= MIN_PLURAL_STEM_LEN);
    variants
}

/// Conservative approximate match: one edit away, long enough, unambiguous.
fn approximate(query: &str) -> Option<CanonicalId> {
    if query.chars().count() < APPROX_MIN_LEN {
        return None;
    }
    let mut best: Option<CanonicalId> = None;
    let mut ambiguous = false;
    for candidate in all() {
        if candidate
            .names
            .iter()
            .any(|alias| within_one_edit(query, alias))
        {
            match best {
                Some(id) if id != candidate.canonical_id => ambiguous = true,
                Some(_) => {}
                None => best = Some(candidate.canonical_id),
            }
        }
    }
    if ambiguous {
        None
    } else {
        best
    }
}

/// `true` when `a` and `b` differ by at most one insertion, deletion or
/// substitution. Integer-only and allocation-light: no floats, no indexing.
fn within_one_edit(a: &str, b: &str) -> bool {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    match a_chars.len().abs_diff(b_chars.len()) {
        0 => at_most_one_substitution(&a_chars, &b_chars),
        1 => {
            if a_chars.len() < b_chars.len() {
                is_one_insertion(&a_chars, &b_chars)
            } else {
                is_one_insertion(&b_chars, &a_chars)
            }
        }
        _ => false,
    }
}

/// `true` when equal-length sequences differ in at most one position.
fn at_most_one_substitution(a: &[char], b: &[char]) -> bool {
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count() <= 1
}

/// `true` when `longer` is `shorter` with exactly one extra character.
fn is_one_insertion(shorter: &[char], longer: &[char]) -> bool {
    let mut short = shorter.iter();
    let mut long = longer.iter();
    loop {
        match (short.next(), long.next()) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(_)) => {
                // The consumed char of `longer` was the insertion: the rest must
                // match, starting with the char already taken from `shorter`.
                return core::iter::once(*x).chain(short.copied()).eq(long.copied());
            }
            (None, Some(_)) => return true,
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// Sum of every category slice.
    fn count_all() -> usize {
        all().count()
    }

    /// Asserts that `name` resolves and that the ingredient carries `allergen`.
    fn assert_allergen(name: &str, allergen: Allergen) {
        let resolved = resolve(name);
        assert!(resolved.is_some(), "{name} should resolve");
        let carried = resolved
            .and_then(allergens_of)
            .is_some_and(|list| list.contains(&allergen));
        assert!(carried, "{name} should carry {allergen:?}");
    }

    #[test]
    fn ontology_has_at_least_600_ingredients() {
        assert!(count_all() >= 600, "only {} entries", count_all());
    }

    #[test]
    fn canonical_ids_are_unique() {
        let mut ids: Vec<u32> = all().map(|entry| entry.canonical_id.0).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "duplicate canonical id");
    }

    #[test]
    fn slugs_are_unique() {
        let mut slugs: Vec<&str> = all().map(|entry| entry.slug).collect();
        let total = slugs.len();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), total, "duplicate slug");
    }

    #[test]
    fn names_are_normalized_ascii_and_unique() {
        let mut names: Vec<&str> = Vec::new();
        for entry in all() {
            assert!(!entry.names.is_empty(), "{} has no names", entry.slug);
            for &name in entry.names {
                assert!(!name.is_empty(), "{} has an empty name", entry.slug);
                assert!(
                    name.is_ascii(),
                    "{} has a non-ASCII name: {name}",
                    entry.slug
                );
                assert_eq!(
                    normalize(name),
                    name,
                    "{} has a non-normalized name: {name}",
                    entry.slug
                );
                names.push(name);
            }
        }
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total, "a name is shared by two entries");
    }

    #[test]
    fn all_fourteen_allergens_are_represented() {
        for allergen in Allergen::ALL {
            let found = all().any(|entry| entry.allergens.contains(&allergen));
            assert!(found, "no ingredient carries {allergen:?}");
        }
    }

    #[test]
    fn densities_are_positive_rationals() {
        for entry in all() {
            if let Some(density) = entry.density() {
                assert!(
                    density.num() > 0,
                    "{} has a non-positive density",
                    entry.slug
                );
                assert!(density.den() > 0, "{} has a zero denominator", entry.slug);
            }
        }
    }

    #[test]
    fn unknown_text_resolves_to_none() {
        assert_eq!(resolve(""), None);
        assert_eq!(resolve("   "), None);
        assert_eq!(resolve("xyzzy"), None);
        assert_eq!(resolve("salsa secreta del abuelo"), None);
    }

    #[test]
    fn resolves_across_es_ca_en() {
        let gambas = resolve("gambas");
        assert!(gambas.is_some(), "gambas should resolve");
        assert_eq!(gambas, resolve("shrimp"));
        assert_eq!(gambas, resolve("llagostins"));

        let tomate = resolve("tomate");
        assert!(tomate.is_some(), "tomate should resolve");
        assert_eq!(tomate, resolve("tomaquet"));
        assert_eq!(tomate, resolve("tomato"));

        let leche = resolve("leche");
        assert!(leche.is_some(), "leche should resolve");
        assert_eq!(leche, resolve("llet"));
        assert_eq!(leche, resolve("milk"));
    }

    #[test]
    fn case_and_accents_are_ignored() {
        assert_eq!(resolve("JAMÓN"), resolve("jamon"));
        assert_eq!(resolve("Pimiento Verde"), resolve("pimiento verde"));
        assert_eq!(resolve("PLÀTAN"), resolve("platano"));
    }

    #[test]
    fn plural_forms_resolve_to_the_singular_entry() {
        assert_eq!(resolve("tomates"), resolve("tomate"));
        assert_eq!(resolve("huevos"), resolve("huevo"));
        assert_eq!(resolve("cebollas"), resolve("cebolla"));
    }

    #[test]
    fn approximate_match_is_guarded() {
        // One edit, long enough, unique: accepted.
        assert_eq!(resolve("ceboll"), resolve("cebolla"));
        // Too short to guess.
        assert_eq!(resolve("aj"), None);
        // One edit from both `pimienta` and `pimiento`: ambiguous, so None.
        assert_eq!(resolve("pimient"), None);
    }

    #[test]
    fn allergen_lookup_by_canonical_id() {
        assert_allergen("huevo", Allergen::Eggs);
        assert_allergen("gambas", Allergen::Crustaceans);
        assert_allergen("harina de trigo", Allergen::Gluten);
        assert_allergen("queso manchego", Allergen::Milk);
        assert_allergen("salsa de soja", Allergen::Soy);
        assert_allergen("salsa de soja", Allergen::Gluten);
        assert_allergen("vino tinto", Allergen::Sulphites);
        assert_allergen("tahini", Allergen::Sesame);
        assert_allergen("mostaza", Allergen::Mustard);
        assert_allergen("apio", Allergen::Celery);
        assert_allergen("altramuces", Allergen::Lupin);
        assert_allergen("mejillones", Allergen::Molluscs);
        assert_allergen("cacahuete", Allergen::Peanuts);
        assert_allergen("salmón", Allergen::Fish);
        assert_allergen("almendra", Allergen::Nuts);
    }

    #[test]
    fn coconut_milk_is_not_dairy() {
        let resolved = resolve("leche de coco");
        assert!(resolved.is_some(), "leche de coco should resolve");
        let has_milk = resolved
            .and_then(allergens_of)
            .is_some_and(|list| list.contains(&Allergen::Milk));
        assert!(!has_milk, "coconut milk must not carry the milk allergen");
    }

    #[test]
    fn unknown_canonical_id_has_no_allergens() {
        assert_eq!(ingredient(CanonicalId(u32::MAX)), None);
        assert_eq!(allergens_of(CanonicalId(u32::MAX)), None);
    }
}
