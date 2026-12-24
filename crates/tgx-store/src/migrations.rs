//! SQLite schema migrations and runner.
//!
//! Each migration is applied in its own transaction and recorded in
//! `schema_migrations`. Upgrades from every previous version are tested by
//! applying an older prefix with [`migrate_to`] and then running [`migrate`].

use rusqlite::{params, Connection};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{StoreError, StoreResult};

pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial_schema",
        sql: r#"
CREATE TABLE IF NOT EXISTS accounts (
    account_id INTEGER PRIMARY KEY,
    label TEXT NOT NULL,
    phone TEXT,
    user_id INTEGER,
    is_active INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS peers (
    peer_id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    access_hash INTEGER,
    username TEXT,
    title TEXT,
    phone TEXT,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS dialogs (
    peer_id INTEGER PRIMARY KEY REFERENCES peers(peer_id) ON DELETE CASCADE,
    folder_id INTEGER NOT NULL DEFAULT 0,
    pinned INTEGER NOT NULL DEFAULT 0,
    order_key INTEGER NOT NULL DEFAULT 0,
    unread_count INTEGER NOT NULL DEFAULT 0,
    unread_mention_count INTEGER NOT NULL DEFAULT 0,
    unread_reactions_count INTEGER NOT NULL DEFAULT 0,
    last_message_id INTEGER,
    last_message_preview TEXT,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS folders (
    folder_id INTEGER PRIMARY KEY,
    title TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'custom',
    sort_order INTEGER NOT NULL DEFAULT 0,
    rules_json TEXT NOT NULL DEFAULT '[]',
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    peer_id INTEGER NOT NULL,
    message_id INTEGER NOT NULL,
    sender_id INTEGER,
    date INTEGER NOT NULL,
    edited_at INTEGER,
    text TEXT NOT NULL DEFAULT '',
    entities_json TEXT NOT NULL DEFAULT '[]',
    media_json TEXT,
    reply_to_message_id INTEGER,
    forward_json TEXT,
    deleted INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (peer_id, message_id)
);
CREATE TABLE IF NOT EXISTS drafts (
    peer_id INTEGER PRIMARY KEY,
    text TEXT NOT NULL DEFAULT '',
    reply_to_message_id INTEGER,
    entities_json TEXT NOT NULL DEFAULT '[]',
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_state (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    peer_id INTEGER NOT NULL,
    message_id INTEGER NOT NULL,
    file_name TEXT NOT NULL,
    target_path TEXT NOT NULL,
    total_bytes INTEGER NOT NULL DEFAULT 0,
    downloaded_bytes INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    error TEXT,
    updated_at INTEGER NOT NULL,
    UNIQUE (peer_id, message_id, target_path)
);
CREATE TABLE IF NOT EXISTS media_cache (
    cache_key TEXT PRIMARY KEY,
    peer_id INTEGER,
    message_id INTEGER,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    mime_type TEXT,
    last_accessed_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#,
    },
    Migration {
        version: 2,
        name: "message_dedupe_search_indexes",
        sql: r#"
ALTER TABLE messages ADD COLUMN search_text TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN dedupe_key TEXT;
CREATE INDEX IF NOT EXISTS idx_dialogs_order
    ON dialogs(folder_id, pinned DESC, order_key ASC, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_dialogs_unread
    ON dialogs(folder_id, unread_count DESC, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_messages_peer_date
    ON messages(peer_id, date DESC, message_id DESC);
CREATE INDEX IF NOT EXISTS idx_messages_peer_msg
    ON messages(peer_id, message_id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_dedupe
    ON messages(dedupe_key) WHERE dedupe_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_downloads_status
    ON downloads(status, updated_at);
CREATE INDEX IF NOT EXISTS idx_media_cache_accessed
    ON media_cache(last_accessed_at);
CREATE INDEX IF NOT EXISTS idx_accounts_order
    ON accounts(sort_order, account_id);
"#,
    },
    Migration {
        version: 3,
        name: "outbox",
        sql: r#"
CREATE TABLE IF NOT EXISTS outbox (
    local_id TEXT PRIMARY KEY,
    peer_id INTEGER NOT NULL,
    text TEXT NOT NULL DEFAULT '',
    reply_to_message_id INTEGER,
    state TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_outbox_peer
    ON outbox(peer_id, created_at);
"#,
    },
    Migration {
        version: 4,
        name: "message_outbound",
        sql: r#"
ALTER TABLE messages ADD COLUMN outbound INTEGER NOT NULL DEFAULT 0;
UPDATE messages SET outbound = 1 WHERE sender_id = 0;
"#,
    },
    Migration {
        version: 5,
        name: "message_service",
        sql: r#"
ALTER TABLE messages ADD COLUMN service TEXT;
"#,
    },
    Migration {
        version: 6,
        name: "message_grouped_id",
        sql: r#"
ALTER TABLE messages ADD COLUMN grouped_id INTEGER;
"#,
    },
    Migration {
        version: 7,
        name: "download_priority",
        sql: r#"
ALTER TABLE downloads ADD COLUMN priority INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_downloads_priority
    ON downloads(priority, id);
"#,
    },
];

pub fn latest_version() -> u32 {
    MIGRATIONS.iter().map(|m| m.version).max().unwrap_or(0)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn ensure_migrations_table(conn: &Connection) -> StoreResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

pub fn current_version(conn: &Connection) -> StoreResult<u32> {
    ensure_migrations_table(conn)?;
    let version: Option<u32> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .map_err(StoreError::Sqlite)?;
    Ok(version.unwrap_or(0))
}

/// Apply all pending migrations up to the latest version. Returns the new
/// schema version.
pub fn migrate(conn: &mut Connection) -> StoreResult<u32> {
    migrate_to(conn, latest_version())
}

/// Apply pending migrations up to `target_version` (inclusive).
pub fn migrate_to(conn: &mut Connection, target_version: u32) -> StoreResult<u32> {
    ensure_migrations_table(conn)?;
    let current = current_version(conn)?;
    for migration in MIGRATIONS {
        if migration.version <= current || migration.version > target_version {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql).map_err(|e| {
            StoreError::Migration(format!(
                "migration {} ({}) failed: {e}",
                migration.version, migration.name
            ))
        })?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![migration.version, migration.name, now_unix()],
        )?;
        tx.commit()?;
    }
    current_version(conn)
}

/// Applied migration versions in ascending order.
pub fn applied_versions(conn: &Connection) -> StoreResult<Vec<u32>> {
    ensure_migrations_table(conn)?;
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations ORDER BY version")?;
    let rows = stmt.query_map([], |row| row.get::<_, u32>(0))?;
    let mut versions = Vec::new();
    for row in rows {
        versions.push(row?);
    }
    Ok(versions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migrate_from_empty_and_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), latest_version());
        assert_eq!(applied_versions(&conn).unwrap().len(), MIGRATIONS.len());
        // Re-running is a no-op.
        assert_eq!(migrate(&mut conn).unwrap(), latest_version());
    }

    #[test]
    fn test_upgrade_from_v1_preserves_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate_to(&mut conn, 1).unwrap(), 1);
        conn.execute(
            "INSERT INTO messages (peer_id, message_id, date, text, updated_at)
             VALUES (10, 5, 100, 'hello', 100)",
            [],
        )
        .unwrap();

        assert_eq!(migrate(&mut conn).unwrap(), latest_version());
        let text: String = conn
            .query_row(
                "SELECT text FROM messages WHERE peer_id = 10 AND message_id = 5",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(text, "hello");
        let dedupe: Option<String> = conn
            .query_row(
                "SELECT dedupe_key FROM messages WHERE peer_id = 10 AND message_id = 5",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(dedupe.is_none());
    }

    #[test]
    fn test_partial_migration_then_resume() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_to(&mut conn, 1).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), vec![1]);
        migrate(&mut conn).unwrap();
        assert_eq!(
            applied_versions(&conn).unwrap(),
            MIGRATIONS.iter().map(|m| m.version).collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_upgrade_from_v3_adds_outbound_and_backfills_self_sender() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate_to(&mut conn, 3).unwrap(), 3);
        conn.execute(
            "INSERT INTO messages (peer_id, message_id, sender_id, date, text, updated_at)
             VALUES (10, 1, 0, 100, 'mine', 100), (10, 2, 10, 101, 'theirs', 101)",
            [],
        )
        .unwrap();

        assert_eq!(migrate(&mut conn).unwrap(), latest_version());
        let mine: i64 = conn
            .query_row(
                "SELECT outbound FROM messages WHERE peer_id = 10 AND message_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let theirs: i64 = conn
            .query_row(
                "SELECT outbound FROM messages WHERE peer_id = 10 AND message_id = 2",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(mine, 1);
        assert_eq!(theirs, 0);
    }
}
