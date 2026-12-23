//! SQLite store handle, pragmas, and search-index initialization.

use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{StoreError, StoreResult};
use crate::migrations;
use crate::paths;
use crate::search;

/// Thin owned wrapper around a SQLite connection with tgx pragmas applied.
pub struct Store {
    conn: Connection,
    db_path: Option<PathBuf>,
}

impl Store {
    /// Open (creating parent directories) the store at `db_path`, apply WAL
    /// pragmas, run migrations, and initialize the search index.
    pub fn open(db_path: impl AsRef<Path>) -> StoreResult<Self> {
        let db_path = db_path.as_ref();
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                paths::ensure_private_dir(parent)?;
            }
        }
        let mut conn = Connection::open(db_path)?;
        configure_connection(&conn)?;
        migrations::migrate(&mut conn)?;
        search::ensure_index(&conn)?;
        paths::ensure_private_db_files(db_path)?;
        Ok(Self {
            conn,
            db_path: Some(db_path.to_path_buf()),
        })
    }

    /// Open an in-memory database (tests and ephemeral caches).
    pub fn open_in_memory() -> StoreResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&conn)?;
        migrations::migrate(&mut conn)?;
        search::ensure_index(&conn)?;
        Ok(Self {
            conn,
            db_path: None,
        })
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Run `PRAGMA quick_check` and return the first failure message if any.
    pub fn quick_check(&self) -> StoreResult<Option<String>> {
        let mut stmt = self.conn.prepare("PRAGMA quick_check")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        for row in rows {
            let value = row?;
            if value != "ok" {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    pub fn close(self) -> StoreResult<()> {
        self.conn.close().map_err(|(_, e)| StoreError::Sqlite(e))
    }
}

/// Apply connection-level pragmas shared by all opens.
pub fn configure_connection(conn: &Connection) -> StoreResult<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // WAL is a no-op for in-memory databases but required for file stores.
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_file_store_uses_wal_and_is_healthy() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("nested").join("store.db");
        let store = Store::open(&db).unwrap();
        assert!(db.exists());
        let mode: String = store
            .connection()
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert_eq!(store.quick_check().unwrap(), None);
        assert_eq!(store.db_path(), Some(db.as_path()));
    }

    #[test]
    fn test_reopen_synced_store_performs_no_writes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("store.db");
        let store = Store::open(&db).unwrap();
        crate::messages::upsert_message(
            store.connection(),
            &crate::messages::NewMessage {
                peer_id: 10,
                message_id: 1,
                sender_id: Some(42),
                date: 10,
                edited_at: None,
                text: "hello".to_string(),
                service: None,
                grouped_id: None,
                entities_json: "[]".to_string(),
                media_json: None,
                reply_to_message_id: None,
                forward_json: None,
                dedupe_key: None,
                outbound: false,
            },
        )
        .unwrap();
        store.close().unwrap();

        let reopened = Store::open(&db).unwrap();
        let changes: i64 = reopened
            .connection()
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        assert_eq!(changes, 0, "reopening a synced store must stay read-only");
    }

    #[test]
    fn test_in_memory_store() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.db_path().is_none());
        assert_eq!(store.quick_check().unwrap(), None);
    }
}
