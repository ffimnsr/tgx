//! `tgx` CLI and compatibility library surface.
//!
//! Shared logic lives in the workspace crates: `tgx-core` (config, session,
//! links, auth/client lifecycle, retry/pacing/timeouts, model, API boundary)
//! and `tgx-store` (SQLite persistence). The CLI crate modules below are thin
//! wrappers and re-exports so existing `tgx::*` imports keep working.

pub use tgx_core::{api, error, model, pacing, retry, timeout};

pub mod auth;
pub mod config;
pub mod doctor;
pub mod download;
pub mod link;
pub mod manifest;
pub mod output;
pub mod session;
