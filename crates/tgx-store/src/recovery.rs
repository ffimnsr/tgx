//! Cache corruption detection and recovery without deleting the session.
//!
//! The store database is an app-owned cache/mirror. If SQLite reports
//! corruption, the corrupt database (and WAL/SHM siblings) is moved aside to a
//! timestamped backup and a fresh schema is created. Callers receive
//! `needs_rebuild_from_server = true` so the runtime can re-sync dialogs,
//! messages, and media from Telegram. The Telegram session file is never
//! touched.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{StoreError, StoreResult};
use crate::store::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryState {
    Healthy,
    Recovered {
        backup_path: PathBuf,
        needs_rebuild_from_server: bool,
        session_preserved: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub state: RecoveryState,
    pub user_message: String,
}

/// Inspect the database for corruption. Returns `Ok(None)` when healthy,
/// `Ok(Some(detail))` when SQLite reports corruption, and `Err` for I/O errors.
pub fn detect_corruption(db_path: &Path) -> StoreResult<Option<String>> {
    if !db_path.exists() {
        return Ok(None);
    }
    let conn = match rusqlite::Connection::open(db_path) {
        Ok(conn) => conn,
        Err(rusqlite::Error::SqliteFailure(_, ref msg))
            if msg.as_deref().unwrap_or("").contains("not a database") =>
        {
            return Ok(Some("file is not a valid SQLite database".into()));
        }
        Err(e) => return Err(StoreError::Sqlite(e)),
    };
    let check = conn.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0));
    match check {
        Ok(value) if value == "ok" => Ok(None),
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::SqliteFailure(_, ref msg))
            if msg.as_deref().unwrap_or("").contains("malformed")
                || msg.as_deref().unwrap_or("").contains("corrupt") =>
        {
            Ok(Some(
                msg.clone()
                    .unwrap_or_else(|| "database is malformed".into()),
            ))
        }
        Err(e) => Ok(Some(e.to_string())),
    }
}

/// Open the store, recovering from a corrupt cache database by backing it up
/// and recreating an empty schema. The session file at `session_path` is
/// checked for preservation but never modified.
pub fn open_or_recover(
    db_path: &Path,
    session_path: Option<&Path>,
) -> StoreResult<(Store, RecoveryReport)> {
    if detect_corruption(db_path)?.is_none() {
        let store = Store::open(db_path)?;
        return Ok((
            store,
            RecoveryReport {
                state: RecoveryState::Healthy,
                user_message: "store cache is healthy".into(),
            },
        ));
    }

    tracing::warn!(path = %db_path.display(), "corrupt store cache detected; rebuilding");
    let backup_path = backup_corrupt_db(db_path)?;
    let store = Store::open(db_path)?;
    let session_preserved = session_path.is_none_or(|path| path.exists());
    Ok((
        store,
        RecoveryReport {
            state: RecoveryState::Recovered {
                backup_path: backup_path.clone(),
                needs_rebuild_from_server: true,
                session_preserved,
            },
            user_message: format!(
                "Local cache database was corrupt and has been reset. \
                 A backup was saved at '{}'. Your Telegram session was kept; \
                 chats and messages will be re-synced from the server.",
                backup_path.display()
            ),
        },
    ))
}

fn backup_corrupt_db(db_path: &Path) -> StoreResult<PathBuf> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let backup_path = db_path.with_extension(format!(
        "corrupt-{}-{}-{}",
        elapsed.as_secs(),
        elapsed.subsec_nanos(),
        std::process::id()
    ));
    if db_path.exists() {
        fs::rename(db_path, &backup_path).map_err(|e| StoreError::io(db_path, e))?;
    }
    for suffix in ["-wal", "-shm"] {
        let mut name = db_path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(suffix);
        let sibling = db_path.with_file_name(name);
        if sibling.exists() {
            let mut backup_name = backup_path
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_default();
            backup_name.push(suffix);
            let backup_sibling = backup_path.with_file_name(backup_name);
            let _ = fs::rename(&sibling, &backup_sibling);
        }
    }
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_healthy_database_reports_healthy() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("store.db");
        drop(Store::open(&db).unwrap());
        let (store, report) = open_or_recover(&db, None).unwrap();
        assert_eq!(report.state, RecoveryState::Healthy);
        assert_eq!(store.quick_check().unwrap(), None);
    }

    #[test]
    fn test_corrupt_database_is_backed_up_and_session_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("store.db");
        let session = dir.path().join("session");
        fs::write(&db, b"this is not a sqlite database at all").unwrap();
        fs::write(&session, b"session-bytes").unwrap();

        assert!(detect_corruption(&db).unwrap().is_some());
        let (store, report) = open_or_recover(&db, Some(&session)).unwrap();
        match report.state {
            RecoveryState::Recovered {
                backup_path,
                needs_rebuild_from_server,
                session_preserved,
            } => {
                assert!(backup_path.exists());
                assert!(needs_rebuild_from_server);
                assert!(session_preserved);
            }
            RecoveryState::Healthy => panic!("expected recovery"),
        }
        assert!(report.user_message.contains("re-synced from the server"));
        assert_eq!(store.quick_check().unwrap(), None);
        // Session file untouched.
        assert_eq!(fs::read(&session).unwrap(), b"session-bytes");
    }
}
