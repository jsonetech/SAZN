//! Cook Mode: timers, resumable session, local persistence and wake lock.
//!
//! Everything here is client-local and integer-only. The module never reaches
//! the network, a paywall or a notification: Cook Mode cannot be interrupted
//! (RS-08, RS-24).

pub mod clock;
pub mod live_voice;
pub mod safety;
pub mod session;
pub mod speak;
pub mod store;
pub mod timer;
pub mod voice;
pub mod wake_lock;

pub use live_voice::{
    FakeLiveTokenClient, LiveTokenClient, LiveVoiceError, LiveVoiceSession, LiveVoiceState,
    TokenOutcome,
};
pub use safety::{CookSafety, OfflineSafety};
pub use session::{
    CookSession, TEXT_SIZE_DEFAULT_PX, TEXT_SIZE_MAX_PX, TEXT_SIZE_MIN_PX, TEXT_SIZE_STEP_PX,
};
pub use speak::{
    play_speech, speak, speak_step, stop_speaking, FakeSpeechClient, SpeakRoute, SpeakState,
    SpeechClient, SpeechError, SpeechOutcome,
};
pub use store::{CookSessionStore, CookSync, CookSyncEvent, MemoryCookStore, RemoteCookStore};
pub use timer::{CookTimer, TimerState};
pub use voice::{
    apply_command, parse_command, start_recognition, stop_recognition, VoiceBarState, VoiceCommand,
    VoiceEnd, VoiceFeedback,
};
pub use wake_lock::WakeLockStatus;
