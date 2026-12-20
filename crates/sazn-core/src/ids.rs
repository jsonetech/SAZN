//! Stable numeric identifiers for the domain entities.

use serde::{Deserialize, Serialize};

/// Defines an opaque numeric id newtype.
macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);
    };
}

id_newtype!(
    /// Identifier of a recipe.
    RecipeId
);
id_newtype!(
    /// Identifier of a household.
    HouseholdId
);
id_newtype!(
    /// Identifier of a household member.
    MemberId
);

/// Canonical ontology id of an ingredient.
///
/// A missing id (`None` where this type is optional) means the ingredient is
/// unknown to the safety engine, so the verdict must be `Unknown`, never
/// `Safe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CanonicalId(pub u32);
