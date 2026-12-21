//! Design-system components (DESIGN.md §5).

pub mod auth;
pub mod billing;
pub mod content;
pub mod cook;
pub mod icon;
pub mod review;
pub mod safety;
pub mod speak;
pub mod states;
pub mod verification_seal;
pub mod voice;

pub use auth::AuthGate;
pub use billing::{
    BillingClient, BillingError, BillingInterval, BillingOutcome, FakeBillingClient, PlusActions,
};
pub use content::{
    metadata_line, scaled_amount, IngredientRow, RecipeCard, RecipeMetadataLine, SafetySnapshot,
    ServingsStepper, StepRow,
};
pub use cook::{
    CookModeControls, CookModeExitButton, CookModeTextSizeSlider, CookServingsStepper,
    CookStepView, IngredientCheckbox, IngredientChecklist, SafetyPersistPill, StepAdvanceButton,
    StepDirection, TimerBar, TimerChip, WakeLockNote,
};
pub use icon::{Icon, IconName};
pub use review::{ReviewList, ReviewPane};
pub use safety::{ConfidenceField, RtsBadge, SafetyBadge, SafetySeal};
pub use speak::SpeakStepButton;
pub use states::{EmptyState, ErrorState, OfflineState, RestrictedState, Skeleton, SkeletonKind};
pub use verification_seal::VerificationSeal;
pub use voice::VoiceCommandBar;
