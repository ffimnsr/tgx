//! Sync state, downloads, media cache, and key/value settings tables.

use rusqlite::{params, Connection, OptionalExtension};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::StoreResult;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

// ── sync state ───────────────────────────────────────────────────────────────

pub fn set_sync_state(conn: &Connection, key: &str, value_json: &str) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO sync_state (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
            updated_at = excluded.updated_at",
        params![key, value_json, now_unix()],
    )?;
    Ok(())
}

pub fn get_sync_state(conn: &Connection, key: &str) -> StoreResult<Option<String>> {
    conn.query_row(
        "SELECT value_json FROM sync_state WHERE key = ?1",
        params![key],
        |row| row.get(0),
    )
    .optional()
    .map_err(Into::into)
}

// ── key/value settings table ─────────────────────────────────────────────────

pub fn set_setting_json(conn: &Connection, key: &str, value_json: &str) -> StoreResult<u32> {
    let current: Option<u32> = conn
        .query_row(
            "SELECT version FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    let next = current.unwrap_or(0).saturating_add(1);
    conn.execute(
        "INSERT INTO settings (key, value_json, version, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
            version = excluded.version, updated_at = excluded.updated_at",
        params![key, value_json, next, now_unix()],
    )?;
    Ok(next)
}

pub fn get_setting_json(conn: &Connection, key: &str) -> StoreResult<Option<(String, u32)>> {
    conn.query_row(
        "SELECT value_json, version FROM settings WHERE key = ?1",
        params![key],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(Into::into)
}

// ── downloads ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRecord {
    pub id: Option<i64>,
    pub peer_id: i64,
    pub message_id: i64,
    pub file_name: String,
    pub target_path: String,
    pub total_bytes: i64,
    pub downloaded_bytes: i64,
    pub status: String,
    pub error: Option<String>,
    pub priority: i64,
}

pub fn upsert_download(conn: &Connection, record: &DownloadRecord) -> StoreResult<i64> {
    let now = now_unix();
    if let Some(id) = record.id {
        let updated = conn.execute(
            "UPDATE downloads SET
                peer_id = ?1, message_id = ?2, file_name = ?3, target_path = ?4,
                total_bytes = ?5, downloaded_bytes = ?6, status = ?7, error = ?8,
                priority = ?9, updated_at = ?10
             WHERE id = ?11",
            params![
                record.peer_id,
                record.message_id,
                record.file_name,
                record.target_path,
                record.total_bytes,
                record.downloaded_bytes,
                record.status,
                record.error,
                record.priority,
                now,
                id
            ],
        )?;
        if updated > 0 {
            return Ok(id);
        }
    }
    conn.execute(
        "INSERT INTO downloads
            (peer_id, message_id, file_name, target_path, total_bytes, downloaded_bytes,
             status, error, priority, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(peer_id, message_id, target_path) DO UPDATE SET
            file_name = excluded.file_name,
            total_bytes = excluded.total_bytes,
            downloaded_bytes = excluded.downloaded_bytes,
            status = excluded.status,
            error = excluded.error,
            priority = excluded.priority,
            updated_at = excluded.updated_at",
        params![
            record.peer_id,
            record.message_id,
            record.file_name,
            record.target_path,
            record.total_bytes,
            record.downloaded_bytes,
            record.status,
            record.error,
            record.priority,
            now
        ],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM downloads WHERE peer_id = ?1 AND message_id = ?2 AND target_path = ?3",
        params![record.peer_id, record.message_id, record.target_path],
        |row| row.get(0),
    )?;
    Ok(id)
}

pub fn get_download(conn: &Connection, id: i64) -> StoreResult<Option<DownloadRecord>> {
    conn.query_row(
        "SELECT id, peer_id, message_id, file_name, target_path, total_bytes,
                downloaded_bytes, status, error, priority
         FROM downloads WHERE id = ?1",
        params![id],
        |row| {
            Ok(DownloadRecord {
                id: Some(row.get(0)?),
                peer_id: row.get(1)?,
                message_id: row.get(2)?,
                file_name: row.get(3)?,
                target_path: row.get(4)?,
                total_bytes: row.get(5)?,
                downloaded_bytes: row.get(6)?,
                status: row.get(7)?,
                error: row.get(8)?,
                priority: row.get(9)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn list_downloads(conn: &Connection, status: Option<&str>) -> StoreResult<Vec<DownloadRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, peer_id, message_id, file_name, target_path, total_bytes,
                downloaded_bytes, status, error, priority
         FROM downloads
         WHERE (?1 IS NULL OR status = ?1)
         ORDER BY priority ASC, updated_at DESC, id ASC",
    )?;
    let rows = stmt.query_map(params![status], |row| {
        Ok(DownloadRecord {
            id: Some(row.get(0)?),
            peer_id: row.get(1)?,
            message_id: row.get(2)?,
            file_name: row.get(3)?,
            target_path: row.get(4)?,
            total_bytes: row.get(5)?,
            downloaded_bytes: row.get(6)?,
            status: row.get(7)?,
            error: row.get(8)?,
            priority: row.get(9)?,
        })
    })?;
    let mut records = Vec::new();
    for row in rows {
        records.push(row?);
    }
    Ok(records)
}

pub fn remove_download(conn: &Connection, id: i64) -> StoreResult<bool> {
    Ok(conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])? > 0)
}

// ── media cache ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCacheEntry {
    pub cache_key: String,
    pub peer_id: Option<i64>,
    pub message_id: Option<i64>,
    pub path: String,
    pub size_bytes: i64,
    pub mime_type: Option<String>,
}

pub fn upsert_media_cache(conn: &Connection, entry: &MediaCacheEntry) -> StoreResult<()> {
    let now = now_unix();
    conn.execute(
        "INSERT INTO media_cache
            (cache_key, peer_id, message_id, path, size_bytes, mime_type,
             last_accessed_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT(cache_key) DO UPDATE SET
            peer_id = excluded.peer_id,
            message_id = excluded.message_id,
            path = excluded.path,
            size_bytes = excluded.size_bytes,
            mime_type = excluded.mime_type,
            last_accessed_at = excluded.last_accessed_at",
        params![
            entry.cache_key,
            entry.peer_id,
            entry.message_id,
            entry.path,
            entry.size_bytes,
            entry.mime_type,
            now
        ],
    )?;
    Ok(())
}

pub fn get_media_cache(conn: &Connection, cache_key: &str) -> StoreResult<Option<MediaCacheEntry>> {
    conn.query_row(
        "SELECT cache_key, peer_id, message_id, path, size_bytes, mime_type
         FROM media_cache WHERE cache_key = ?1",
        params![cache_key],
        |row| {
            Ok(MediaCacheEntry {
                cache_key: row.get(0)?,
                peer_id: row.get(1)?,
                message_id: row.get(2)?,
                path: row.get(3)?,
                size_bytes: row.get(4)?,
                mime_type: row.get(5)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn remove_media_cache(conn: &Connection, cache_key: &str) -> StoreResult<bool> {
    Ok(conn.execute(
        "DELETE FROM media_cache WHERE cache_key = ?1",
        params![cache_key],
    )? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn test_sync_state_and_versioned_settings_rows() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        assert_eq!(get_sync_state(conn, "dialog").unwrap(), None);
        set_sync_state(conn, "dialog", r#"{"offset":12}"#).unwrap();
        assert_eq!(
            get_sync_state(conn, "dialog").unwrap().as_deref(),
            Some(r#"{"offset":12}"#)
        );

        assert_eq!(
            set_setting_json(conn, "ui", r#"{"theme":"dark"}"#).unwrap(),
            1
        );
        assert_eq!(
            set_setting_json(conn, "ui", r#"{"theme":"light"}"#).unwrap(),
            2
        );
        let (value, version) = get_setting_json(conn, "ui").unwrap().unwrap();
        assert_eq!(value, r#"{"theme":"light"}"#);
        assert_eq!(version, 2);
    }

    #[test]
    fn test_download_and_media_cache_repositories() {
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        let record = DownloadRecord {
            id: None,
            peer_id: 10,
            message_id: 5,
            file_name: "a.bin".into(),
            target_path: "/tmp/a.bin".into(),
            total_bytes: 100,
            downloaded_bytes: 10,
            status: "paused".into(),
            error: None,
            priority: 0,
        };
        let id = upsert_download(conn, &record).unwrap();
        let mut updated = record.clone();
        updated.downloaded_bytes = 100;
        updated.status = "done".into();
        assert_eq!(upsert_download(conn, &updated).unwrap(), id);
        assert_eq!(get_download(conn, id).unwrap().unwrap().status, "done");
        assert_eq!(list_downloads(conn, Some("done")).unwrap().len(), 1);
        assert!(remove_download(conn, id).unwrap());

        let entry = MediaCacheEntry {
            cache_key: "k".into(),
            peer_id: Some(10),
            message_id: Some(5),
            path: "/tmp/a.bin".into(),
            size_bytes: 100,
            mime_type: Some("application/octet-stream".into()),
        };
        upsert_media_cache(conn, &entry).unwrap();
        assert_eq!(get_media_cache(conn, "k").unwrap().unwrap(), entry);
        assert!(remove_media_cache(conn, "k").unwrap());
    }
}
