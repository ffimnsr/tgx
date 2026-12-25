//! Runtime and Telegram service layer for `tgx`.
//!
//! The runtime is split into three seams:
//!
//! - [`backend`]: async transport boundary implemented by [`grammers_backend`]
//!   and the deterministic [`fake`] test backend.
//! - [`actor`]: one actor per account that owns auth state, normalized model
//!   state, request cancellation, update ingestion, and store persistence.
//! - [`accounts`]: account add/switch/logout lifecycle with per-account store,
//!   event channel, and session-lock isolation.

pub mod accounts;
pub mod actor;
mod avatars;
pub mod backend;
pub mod channel;
mod convert;
mod download_engine;
pub mod fake;
pub mod grammers_backend;
mod service_text;
mod state;
mod thumbnail_cache;

pub use accounts::{AccountEntryInfo, AccountManager};
pub use actor::{spawn_runtime, RuntimeConfig};
pub use backend::{
    BackendUpdate, BoxFuture, DialogPage, EmailCodeInfo, HistoryPage, PasswordOutcome,
    QrLoginOutcome, RuntimeBackend, SessionInfo, SignInOutcome, UpdateCursor, UpdateEnvelope,
};
pub use channel::RuntimeHandle;
pub use fake::{FakeBackend, FakeCall};
pub use grammers_backend::GrammersBackend;

/// Public runtime handle name used by the desktop/service layer.
pub type TelegramRuntime = RuntimeHandle;
