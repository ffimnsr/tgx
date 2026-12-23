//! Local message search with FTS5 when the SQLite build provides it and a
//! documented `LIKE` fallback otherwise.

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::StoreResult;

pub const FTS_TABLE: &str = "messages_fts";
const FTS_ROWID_VERSION_KEY: &str = "fts_rowid_version";
const FTS_ROWID_VERSION: &str = "2";

/// Whether the current SQLite build can create FTS5 virtual tables.
pub fn fts5_available(conn: &Connection) -> bool {
    let probe = conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS temp.tgx_fts_probe USING fts5(x);
         DROP TABLE IF EXISTS temp.tgx_fts_probe;",
    );
    probe.is_ok()
}

/// Create the FTS5 index when available and backfill only when missing or
/// out of sync. Startup must stay read-only once the index is healthy so
/// large WAL files are not checkpointed just from opening the store.
/// The selected backend is recorded in `meta.search_backend` (`fts5` or `like`).
pub fn ensure_index(conn: &Connection) -> StoreResult<SearchBackend> {
    if backend(conn)? == SearchBackend::Fts5 {
        if !fts_rowid_aligned(conn)? || fts_needs_backfill(conn)? {
            backfill(conn)?;
        }
        return Ok(SearchBackend::Fts5);
    }
    if fts5_available(conn) {
        let existed = fts_table_exists(conn)?;
        conn.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                text,
                peer_id UNINDEXED,
                message_id UNINDEXED
            );",
        )?;
        let backend = SearchBackend::Fts5;
        record_backend(conn, backend)?;
        if !existed || !fts_rowid_aligned(conn)? || fts_needs_backfill(conn)? {
            backfill(conn)?;
        }
        Ok(backend)
    } else {
        let backend = SearchBackend::Like;
        record_backend(conn, backend)?;
        Ok(backend)
    }
}

/// Backend selected for the current database.
pub fn backend(conn: &Connection) -> StoreResult<SearchBackend> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'search_backend'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match value.as_deref() {
        Some("fts5") if fts_table_exists(conn)? => SearchBackend::Fts5,
        _ => SearchBackend::Like,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchBackend {
    Fts5,
    Like,
}

fn fts_table_exists(conn: &Connection) -> StoreResult<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![FTS_TABLE],
            |row| row.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

fn record_backend(conn: &Connection, backend: SearchBackend) -> StoreResult<()> {
    let label = match backend {
        SearchBackend::Fts5 => "fts5",
        SearchBackend::Like => "like",
    };
    let current: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'search_backend'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if current.as_deref() == Some(label) {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('search_backend', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![label],
    )?;
    Ok(())
}

fn fts_rowid_aligned(conn: &Connection) -> StoreResult<bool> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![FTS_ROWID_VERSION_KEY],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value.as_deref() == Some(FTS_ROWID_VERSION))
}

fn fts_needs_backfill(conn: &Connection) -> StoreResult<bool> {
    let fts_rows: i64 =
        conn.query_row("SELECT COUNT(*) FROM messages_fts", [], |row| row.get(0))?;
    let live_messages: i64 = conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE deleted = 0",
        [],
        |row| row.get(0),
    )?;
    Ok(fts_rows != live_messages)
}

fn backfill(conn: &Connection) -> StoreResult<()> {
    if !fts_table_exists(conn)? {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        tx.execute("DELETE FROM messages_fts", [])?;
        let mut stmt = tx.prepare(
            "SELECT rowid, peer_id, message_id, search_text FROM messages WHERE deleted = 0",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut insert = tx.prepare(
            "INSERT INTO messages_fts (rowid, text, peer_id, message_id) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for row in rows {
            let (rowid, peer_id, message_id, text) = row?;
            insert.execute(params![rowid, text, peer_id, message_id])?;
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![FTS_ROWID_VERSION_KEY, FTS_ROWID_VERSION],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Keep the FTS table in sync with one message row using O(log N) `rowid` lookup.
pub fn index_message_by_rowid(
    conn: &Connection,
    rowid: i64,
    peer_id: i64,
    message_id: i64,
    text: &str,
    deleted: bool,
) -> StoreResult<()> {
    if !fts_table_exists(conn)? {
        return Ok(());
    }
    conn.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![rowid])?;
    if !deleted {
        conn.execute(
            "INSERT INTO messages_fts (rowid, text, peer_id, message_id) VALUES (?1, ?2, ?3, ?4)",
            params![rowid, text, peer_id, message_id],
        )?;
    }
    Ok(())
}

/// Keep the FTS table in sync with one message row.
pub fn index_message(
    conn: &Connection,
    peer_id: i64,
    message_id: i64,
    text: &str,
    deleted: bool,
) -> StoreResult<()> {
    if !fts_table_exists(conn)? {
        return Ok(());
    }
    let rowid: Option<i64> = conn
        .query_row(
            "SELECT rowid FROM messages WHERE peer_id = ?1 AND message_id = ?2",
            params![peer_id, message_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(rowid) = rowid {
        index_message_by_rowid(conn, rowid, peer_id, message_id, text, deleted)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub peer_id: i64,
    pub message_id: i64,
    pub text: String,
}

/// Search messages by text. FTS5 results are ranked by BM25 relevance then
/// recency; the LIKE fallback is ordered newest first.
pub fn search_messages(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> StoreResult<Vec<SearchHit>> {
    search_messages_page(conn, query, 0, limit)
}

/// Paged search preserving deterministic ranking order.
pub fn search_messages_page(
    conn: &Connection,
    query: &str,
    offset: usize,
    limit: usize,
) -> StoreResult<Vec<SearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    match backend(conn)? {
        SearchBackend::Fts5 => search_fts(conn, trimmed, offset, limit),
        SearchBackend::Like => search_like(conn, trimmed, offset, limit),
    }
}

/// Count matches for a query using the active backend.
pub fn count_search_matches(conn: &Connection, query: &str) -> StoreResult<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(0);
    }
    let count: i64 = match backend(conn)? {
        SearchBackend::Fts5 => conn.query_row(
            "SELECT COUNT(*) FROM messages_fts
             JOIN messages m ON m.rowid = messages_fts.rowid
             WHERE messages_fts MATCH ?1 AND m.deleted = 0",
            params![fts_query(trimmed)],
            |row| row.get(0),
        )?,
        SearchBackend::Like => conn.query_row(
            "SELECT COUNT(*) FROM messages
             WHERE deleted = 0 AND lower(search_text) LIKE ?1 ESCAPE '\\'",
            params![like_pattern(trimmed)],
            |row| row.get(0),
        )?,
    };
    Ok(count.max(0) as usize)
}

fn search_fts(
    conn: &Connection,
    query: &str,
    offset: usize,
    limit: usize,
) -> StoreResult<Vec<SearchHit>> {
    let fts_query = fts_query(query);
    let mut stmt = conn.prepare(
        "SELECT messages_fts.peer_id, messages_fts.message_id, m.text
         FROM messages_fts
         JOIN messages m ON m.rowid = messages_fts.rowid
         WHERE messages_fts MATCH ?1 AND m.deleted = 0
         ORDER BY bm25(messages_fts) ASC, m.date DESC, m.message_id DESC
         LIMIT ?2 OFFSET ?3",
    )?;
    let rows = stmt.query_map(params![fts_query, limit as i64, offset as i64], |row| {
        Ok(SearchHit {
            peer_id: row.get(0)?,
            message_id: row.get(1)?,
            text: row.get(2)?,
        })
    })?;
    let mut hits = Vec::new();
    for row in rows {
        hits.push(row?);
    }
    Ok(hits)
}

/// Quote each whitespace-separated term for FTS5 so punctuation and operator
/// characters in user input are treated as literal text instead of query syntax.
fn fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn like_pattern(query: &str) -> String {
    let escaped = query
        .to_ascii_lowercase()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

fn search_like(
    conn: &Connection,
    query: &str,
    offset: usize,
    limit: usize,
) -> StoreResult<Vec<SearchHit>> {
    let pattern = like_pattern(query);
    let mut stmt = conn.prepare(
        "SELECT peer_id, message_id, text
         FROM messages
         WHERE deleted = 0 AND lower(search_text) LIKE ?1 ESCAPE '\\'
         ORDER BY date DESC, message_id DESC
         LIMIT ?2 OFFSET ?3",
    )?;
    let rows = stmt.query_map(params![pattern, limit as i64, offset as i64], |row| {
        Ok(SearchHit {
            peer_id: row.get(0)?,
            message_id: row.get(1)?,
            text: row.get(2)?,
        })
    })?;
    let mut hits = Vec::new();
    for row in rows {
        hits.push(row?);
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn test_search_finds_messages_and_ignores_deleted() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        crate::messages::upsert_message(conn, &sample(1, "hello world")).unwrap();
        crate::messages::upsert_message(conn, &sample(2, "another topic")).unwrap();
        crate::messages::upsert_message(conn, &sample(3, "hello again")).unwrap();
        crate::messages::delete_message(conn, 10, 3).unwrap();

        let hits = search_messages(conn, "hello", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].message_id, 1);
    }

    #[test]
    fn test_search_treats_query_operators_as_literal_text() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        crate::messages::upsert_message(conn, &sample(1, "hello-world 100% done")).unwrap();
        crate::messages::upsert_message(conn, &sample(2, "other")).unwrap();

        let hits = search_messages(conn, "hello-world", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].message_id, 1);
        let hits = search_messages(conn, "100%", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].message_id, 1);
        let hits = search_messages(conn, "\"unbalanced", 10).unwrap();
        assert!(hits.is_empty());
    }

    #[test]
    fn test_ensure_index_is_read_only_when_synced() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        crate::messages::upsert_message(conn, &sample(1, "hello world")).unwrap();
        let before: i64 = conn
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        ensure_index(conn).unwrap();
        let after: i64 = conn
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        assert_eq!(before, after, "healthy startup must not write the store");
    }

    #[test]
    fn test_ensure_index_reconciles_missing_rows_only_when_out_of_sync() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        crate::messages::upsert_message(conn, &sample(1, "hello world")).unwrap();
        conn.execute("DELETE FROM messages_fts", []).unwrap();
        ensure_index(conn).unwrap();
        assert_eq!(search_messages(conn, "hello", 10).unwrap().len(), 1);
    }

    #[test]
    fn test_ensure_index_migrates_legacy_unaligned_fts_rowids() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        crate::messages::upsert_message(conn, &sample(10, "alpha beta")).unwrap();
        // Simulate legacy FTS rows with mismatched rowids and no version marker.
        conn.execute("DELETE FROM messages_fts", []).unwrap();
        conn.execute(
            "INSERT INTO messages_fts (rowid, text, peer_id, message_id) VALUES (9999, 'alpha beta', 10, 10)",
            [],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM meta WHERE key = ?1",
            params![FTS_ROWID_VERSION_KEY],
        )
        .unwrap();

        ensure_index(conn).unwrap();
        let msg_rowid: i64 = conn
            .query_row(
                "SELECT rowid FROM messages WHERE peer_id = 10 AND message_id = 10",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let fts_rowid: i64 = conn
            .query_row(
                "SELECT rowid FROM messages_fts WHERE peer_id = 10 AND message_id = 10",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(msg_rowid, fts_rowid);
        assert_eq!(search_messages(conn, "alpha", 10).unwrap().len(), 1);
    }

    #[test]
    fn test_reupserting_unchanged_message_skips_fts_write() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let msg = sample(1, "steady text");
        crate::messages::upsert_message(conn, &msg).unwrap();
        let before: i64 = conn
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        crate::messages::upsert_message(conn, &msg).unwrap();
        let after: i64 = conn
            .query_row("SELECT total_changes()", [], |row| row.get(0))
            .unwrap();
        // Only the messages table upsert runs (1 change); FTS delete+insert is skipped.
        assert_eq!(after - before, 1);
        assert_eq!(search_messages(conn, "steady", 10).unwrap().len(), 1);
    }

    fn sample(message_id: i64, text: &str) -> crate::messages::NewMessage {
        crate::messages::NewMessage {
            peer_id: 10,
            message_id,
            sender_id: Some(42),
            date: message_id * 10,
            edited_at: None,
            text: text.to_string(),
            service: None,
            grouped_id: None,
            entities_json: "[]".to_string(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        }
    }
}
