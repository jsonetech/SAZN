//! SAZN secret knowledge: ingredient ontology and the EU allergen table.
//!
//! Server-side only: `sazn-web` and `sazn-client` must never link this crate.
//! The `xtask arch` gate enforces that by transitive closure
//! (`assert_no_secret_in_client`), and the client never receives the ontology:
//! it receives signed evaluation results.
//!
//! # Modules
//!
//! - [`allergen`]: the closed [`Allergen`] enum with the 14 allergens of
//!   Regulation (EU) No 1169/2011, Annex II.
//! - [`ontology`]: ingredient records, name resolution and allergen lookup.
//! - [`data`]: the ingredient table, split by culinary category.
//!
//! The graph edges of the ontology (`derivedFrom`, `substituteOf`,
//! `requiresTechnique`, `conflictsWith`, `equivalentTo`) belong to the HCS
//! phase; this milestone ships the vocabulary and the allergen mapping.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod allergen;
pub mod data;
pub mod ontology;

pub use allergen::Allergen;
pub use ontology::{allergens_of, ingredient, resolve, Ingredient, KNOWLEDGE_VERSION};
