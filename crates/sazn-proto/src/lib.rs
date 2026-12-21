//! SAZN wire DTOs shared between client and server.
//!
//! Everything here is client-safe: it mirrors what the server sends for
//! display, never the allergen knowledge graph or the safety engine. Every
//! number is an integer type from [`sazn_core::num`]; floats never cross this
//! boundary (RS-04).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod billing;
pub mod cook;
pub mod recipe;
pub mod safety;
pub mod seal;
pub mod tts;
pub mod voice;

pub use billing::{CheckoutCreated, CheckoutRequest, PortalCreated};
pub use cook::{
    CookSessionFeedbackRequest, CookSessionProgressRequest, CookSessionStartRequest,
    CookSessionTimer, CookSessionView, TimerPhase,
};
pub use recipe::{
    Difficulty, HouseholdSafety, Ingredient, RecipeDetail, RecipeId, RecipeMetadata, RecipeSummary,
    Review, ReviewDraft, ReviewEligibility, ReviewSummary, ScalingHint, Step,
};
pub use safety::{
    MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode, SafetyStatus,
    VerdictFreshness,
};
pub use seal::SealView;
pub use tts::{TtsRequest, TtsSpeech};
pub use voice::{LiveVoiceToken, VoiceSessionRequest};
