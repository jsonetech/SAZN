//! The ingredient table, split by culinary category.
//!
//! Authoring rules:
//!
//! - Ids are append-only: never renumber, never reuse. A retired ingredient
//!   keeps its id forever.
//! - Names are stored already normalized (`sazn_core::normalize`): lowercase
//!   ASCII with accents folded. No name may appear twice in the whole table.
//! - Allergens follow Regulation (EU) No 1169/2011, Annex II, and err on the
//!   conservative side: when a usual preparation of the ingredient can carry an
//!   allergen, it is mapped. A false warning never blocks cooking; a false
//!   `Safe` can hurt someone.
//! - `density_g_per_ml` is filled only from standard culinary references;
//!   everything else stays `None` and is refused by the converter.

use crate::ontology::Ingredient;

/// Builds one [`Ingredient`] entry.
///
/// `ing!(id, "slug", [Allergens], ["name", ...])` and, when a reference density
/// exists, `ing!(id, "slug", [Allergens], ["name", ...], num, den)` with the
/// density in g/ml as an exact rational.
macro_rules! ing {
    ($id:expr, $slug:literal, [$($allergen:ident),* $(,)?], [$($name:literal),* $(,)?]) => {
        $crate::ontology::Ingredient {
            canonical_id: $crate::ontology::CanonicalId($id),
            slug: $slug,
            names: &[$($name),*],
            allergens: &[$($crate::allergen::Allergen::$allergen),*],
            density_milli_g_per_ml: None,
        }
    };
    // With a reference density in milli g/ml: `ing!(id, "slug", [], ["name"], 915)`.
    ($id:expr, $slug:literal, [$($allergen:ident),* $(,)?], [$($name:literal),* $(,)?], $milli:expr $(,)?) => {
        $crate::ontology::Ingredient {
            canonical_id: $crate::ontology::CanonicalId($id),
            slug: $slug,
            names: &[$($name),*],
            allergens: &[$($crate::allergen::Allergen::$allergen),*],
            density_milli_g_per_ml: Some($milli),
        }
    };
}

pub(crate) mod dairy_eggs;
pub(crate) mod fish_seafood;
pub(crate) mod fruits;
pub(crate) mod grains;
pub(crate) mod legumes_nuts;
pub(crate) mod meat;
pub(crate) mod pantry;
pub(crate) mod vegetables;

/// Every ingredient, grouped by culinary category.
pub static CATEGORIES: &[&[Ingredient]] = &[
    vegetables::INGREDIENTS,
    fruits::INGREDIENTS,
    grains::INGREDIENTS,
    legumes_nuts::INGREDIENTS,
    meat::INGREDIENTS,
    fish_seafood::INGREDIENTS,
    dairy_eggs::INGREDIENTS,
    pantry::INGREDIENTS,
];
