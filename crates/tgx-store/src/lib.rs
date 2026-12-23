//! SQLite persistence layer for `tgx` CLI and desktop.
//!
//! Module map:
//!
//! | Module | Responsibility |
//! |--------|---------------|
//! | [`store`] | Connection pragmas (WAL), migrations, health check |
//! | [`migrations`] | Versioned schema migrations and upgrade runner |
//! | [`accounts`] | Account registry (add/order/activate/remove) |
//! | [`chats`] | Peers, dialogs, folders and ordering/unread indexes |
//! | [`messages`] | Message upsert/edit/delete, dedupe keys, pagination |
//! | [`drafts`] | Per-peer drafts |
//! | [`search`] | FTS5 search with documented indexed `LIKE` fallback |
//! | [`state`] | Sync state, settings rows, downloads, media cache |
//! | [`settings`] | Atomic versioned settings file with defaults |
//! | [`actor`] | Single-writer `StoreActor` with bounded backpressure |
//! | [`cache`] | Retention, clear-cache, orphan and stale `.part` cleanup |
//! | [`maintenance`] | WAL checkpoint, vacuum policy, size reporting |
//! | [`compat`] | CLI session/config detection and lock conflicts |
//! | [`recovery`] | Corruption detection and cache rebuild without session loss |
//! | [`crypto`] | Passcode-encryption hooks for app-owned payloads |
//! | [`paths`] | Platform paths and POSIX `0700`/`0600` permissions |

pub mod accounts;
pub mod actor;
mod actor_reader;
pub mod avatars;
pub mod cache;
pub mod chats;
pub mod compat;
pub mod crypto;
pub mod drafts;
pub mod error;
pub mod maintenance;
pub mod messages;
pub mod migrations;
pub mod outbox;
pub mod paths;
pub mod recovery;
pub mod search;
pub mod settings;
pub mod state;
pub mod store;

pub use actor::{spawn_store_actor, StoreHandle, DEFAULT_CAPACITY};
pub use error::{StoreError, StoreResult};
pub use settings::{AppSettings, SettingsStore, SETTINGS_VERSION};
pub use store::Store;
