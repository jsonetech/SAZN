//! Design-system components (DESIGN.md §5).

pub mod content;
pub mod icon;
pub mod review;
pub mod safety;
pub mod states;

pub use content::{
    metadata_line, IngredientRow, RecipeCard, RecipeMetadataLine, SafetySnapshot, ServingsStepper,
    StepRow,
};
pub use icon::{Icon, IconName};
pub use review::{ReviewList, ReviewPane};
pub use safety::{ConfidenceField, RtsBadge, SafetyBadge, SafetySeal};
pub use states::{EmptyState, ErrorState, OfflineState, RestrictedState, Skeleton, SkeletonKind};
