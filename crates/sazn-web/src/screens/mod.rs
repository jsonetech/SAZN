//! Full screens (DESIGN.md §5.2).

pub mod cook_stub;
pub mod detail;
pub mod library;
pub mod review;

pub use cook_stub::CookModeStub;
pub use detail::RecipeDetailScreen;
pub use library::{matches_query, LibraryScreen};
pub use review::ReviewScreen;
