//! Full screens (DESIGN.md §5.2).

pub mod cook;
pub mod detail;
pub mod library;
pub mod plans;
pub mod review;

pub use cook::CookModeScreen;
pub use detail::RecipeDetailScreen;
pub use library::{matches_query, LibraryScreen};
pub use plans::PlansScreen;
pub use review::ReviewScreen;
