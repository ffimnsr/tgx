//! Typed store errors and result alias.

use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("io error at '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("migration error: {0}")]
    Migration(String),

    #[error("database is corrupt: {0}")]
    Corrupt(String),

    #[error("store actor closed")]
    ActorClosed,

    #[error("store request failed: {0}")]
    Request(String),

    #[error("invalid store data: {0}")]
    InvalidData(String),

    #[error("store lock conflict at '{path}': {message}")]
    LockConflict { path: PathBuf, message: String },

    #[error("encryption hook error: {0}")]
    Encryption(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

impl StoreError {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
