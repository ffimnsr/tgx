//! Shared core for the `tgx` CLI and desktop application.
//!
//! Module ownership:
//!
//! | Module | Responsibility |
//! |--------|---------------|
//! | [`config`] | `config.toml` model, parsing, rendering, writing |
//! | [`session`] | Session/config paths, session lock, cleanup |
//! | [`link`] | Telegram message link parsing |
//! | [`auth`] | Client construction, reconnect, stale DC key cleanup |
//! | [`client`] | Resilient client lifecycle, cancellation, pacing |
//! | [`error`] | Typed core errors and stable user-facing categories |
//! | [`filename`] | Shared filename sanitization, collision, and `.part` rules |
//! | [`retry`] | Retry classification, flood-wait parsing, retry config |
//! | [`timeout`] | Request timeout helpers and timeout config |
//! | [`pacing`] | Adaptive flood-wait pacing state |
//! | [`thumbnail`] | Cached thumbnail JPEG dimension and staleness checks |
//! | [`model`] | Protocol-independent peer/dialog/message/media/folder types |
//! | [`api`] | Command/event contract and raw TL adapter boundary |

pub mod api;
pub mod auth;
pub mod call_crypto;
pub mod client;
pub mod config;
pub mod error;
pub mod filename;
pub mod link;
pub mod model;
pub mod pacing;
pub mod retry;
pub mod session;
mod session_store;
pub mod thumbnail;
pub mod timeout;

pub use session_store::PersistentSession;
