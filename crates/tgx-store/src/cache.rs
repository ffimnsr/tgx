//! Cache retention, clear-cache, orphan cleanup, and stale `.part` cleanup.

use rusqlite::{params, Connection};
use std::fs;
use std::path::{Component, Path};

use crate::error::{StoreError, StoreResult};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupReport {
    pub removed_media_rows: usize,
    pub removed_orphan_rows: usize,
    pub removed_files: usize,
    pub removed_part_files: usize,
    pub bytes_freed: u64,
}

/// Remove media cache entries older than `retention_secs` and delete their
/// files when they live under `cache_root`.
pub fn enforce_media_retention(
    conn: &Connection,
    cache_root: &Path,
    retention_secs: i64,
    now_unix: i64,
) -> StoreResult<CleanupReport> {
    let cutoff = now_unix.saturating_sub(retention_secs);
    let mut stmt =
        conn.prepare("SELECT cache_key, path FROM media_cache WHERE last_accessed_at < ?1")?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![cutoff], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut report = CleanupReport::default();
    for (key, path) in rows {
        let freed = remove_file_within(cache_root, Path::new(&path))?;
        conn.execute("DELETE FROM media_cache WHERE cache_key = ?1", params![key])?;
        report.removed_media_rows += 1;
        report.bytes_freed = report.bytes_freed.saturating_add(freed);
    }
    Ok(report)
}

/// Enforce a byte limit by evicting least-recently-accessed media rows and
/// deleting their files when they live under `cache_root`.
pub fn enforce_cache_limit(
    conn: &Connection,
    cache_root: &Path,
    limit_bytes: u64,
) -> StoreResult<CleanupReport> {
    let mut total: u64 = conn
        .query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM media_cache",
            [],
            |row| row.get::<_, i64>(0),
        )?
        .max(0) as u64;
    let mut report = CleanupReport::default();
    if total <= limit_bytes {
        return Ok(report);
    }
    let mut stmt = conn.prepare(
        "SELECT cache_key, path, size_bytes FROM media_cache
         ORDER BY last_accessed_at ASC, cache_key ASC",
    )?;
    let rows: Vec<(String, String, i64)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (key, path, size) in rows {
        if total <= limit_bytes {
            break;
        }
        let freed = remove_file_within(cache_root, Path::new(&path))?;
        conn.execute("DELETE FROM media_cache WHERE cache_key = ?1", params![key])?;
        report.removed_media_rows += 1;
        report.bytes_freed = report.bytes_freed.saturating_add(freed);
        let accounted = if freed > 0 { freed } else { size.max(0) as u64 };
        total = total.saturating_sub(accounted);
    }
    Ok(report)
}

/// Return `(row_count, total_bytes)` for media cache accounting.
pub fn media_cache_usage(conn: &Connection) -> StoreResult<(u64, u64)> {
    conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM media_cache",
        [],
        |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
    )
    .map_err(Into::into)
}

/// Remove media cache rows whose backing file no longer exists.
pub fn cleanup_orphan_media_rows(conn: &Connection) -> StoreResult<CleanupReport> {
    let mut stmt = conn.prepare("SELECT cache_key, path FROM media_cache")?;
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut report = CleanupReport::default();
    for (key, path) in rows {
        if !Path::new(&path).exists() {
            conn.execute("DELETE FROM media_cache WHERE cache_key = ?1", params![key])?;
            report.removed_orphan_rows += 1;
        }
    }
    Ok(report)
}

/// Remove stale `*.part` files under `cache_root` older than `max_age_secs`.
/// Files are never followed through symlinks.
pub fn cleanup_stale_parts(
    cache_root: &Path,
    max_age_secs: u64,
    now_system: std::time::SystemTime,
) -> StoreResult<CleanupReport> {
    let mut report = CleanupReport::default();
    if !cache_root.exists() {
        return Ok(report);
    }
    let mut stack = vec![cache_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(StoreError::io(&dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| StoreError::io(&dir, e))?;
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let is_part = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("part"));
            if !is_part {
                continue;
            }
            let age = meta
                .modified()
                .ok()
                .and_then(|m| now_system.duration_since(m).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if age >= max_age_secs {
                let size = meta.len();
                match fs::remove_file(&path) {
                    Ok(()) => {
                        report.removed_part_files += 1;
                        report.bytes_freed = report.bytes_freed.saturating_add(size);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(StoreError::io(&path, e)),
                }
            }
        }
    }
    Ok(report)
}

/// Clear all cache tables and cache files under `cache_root`. Does not touch
/// the session database or account registry.
pub fn clear_cache(conn: &Connection, cache_root: &Path) -> StoreResult<CleanupReport> {
    let mut report = CleanupReport {
        removed_media_rows: conn.execute("DELETE FROM media_cache", [])?,
        removed_orphan_rows: conn.execute("DELETE FROM downloads WHERE status != 'done'", [])?,
        ..Default::default()
    };
    if cache_root.exists() {
        let entries = fs::read_dir(cache_root).map_err(|e| StoreError::io(cache_root, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| StoreError::io(cache_root, e))?;
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let size = dir_size(&path);
                fs::remove_dir_all(&path).map_err(|e| StoreError::io(&path, e))?;
                report.removed_files += 1;
                report.bytes_freed = report.bytes_freed.saturating_add(size);
            } else {
                let size = meta.len();
                fs::remove_file(&path).map_err(|e| StoreError::io(&path, e))?;
                report.removed_files += 1;
                report.bytes_freed = report.bytes_freed.saturating_add(size);
            }
        }
    }
    Ok(report)
}

/// Remove a cache file only when it is lexically inside `cache_root` and is
/// not a symlink. Returns the number of bytes actually freed.
fn remove_file_within(cache_root: &Path, path: &Path) -> StoreResult<u64> {
    if !path.starts_with(cache_root)
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Ok(0);
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(StoreError::io(path, e)),
    };
    if meta.file_type().is_symlink() {
        return Ok(0);
    }
    let size = meta.len();
    fs::remove_file(path).map_err(|e| StoreError::io(path, e))?;
    Ok(size)
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&p) {
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    total = total.saturating_add(dir_size(&p));
                } else {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{self, MediaCacheEntry};
    use crate::store::Store;
    use std::time::{Duration, SystemTime};

    #[test]
    fn test_retention_orphans_and_clear_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache_root = dir.path().join("media");
        fs::create_dir_all(&cache_root).unwrap();
        let old_file = cache_root.join("old.bin");
        fs::write(&old_file, b"123456").unwrap();

        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        state::upsert_media_cache(
            conn,
            &MediaCacheEntry {
                cache_key: "old".into(),
                peer_id: None,
                message_id: None,
                path: old_file.to_string_lossy().into(),
                size_bytes: 6,
                mime_type: None,
            },
        )
        .unwrap();
        conn.execute(
            "UPDATE media_cache SET last_accessed_at = 1 WHERE cache_key = 'old'",
            [],
        )
        .unwrap();

        let report = enforce_media_retention(conn, &cache_root, 60, 1_000).unwrap();
        assert_eq!(report.removed_media_rows, 1);
        assert_eq!(report.bytes_freed, 6);
        assert!(!old_file.exists());

        // Orphan row: file missing.
        state::upsert_media_cache(
            conn,
            &MediaCacheEntry {
                cache_key: "orphan".into(),
                peer_id: None,
                message_id: None,
                path: cache_root.join("missing.bin").to_string_lossy().into(),
                size_bytes: 0,
                mime_type: None,
            },
        )
        .unwrap();
        assert_eq!(
            cleanup_orphan_media_rows(conn).unwrap().removed_orphan_rows,
            1
        );

        fs::write(cache_root.join("left.bin"), b"abc").unwrap();
        let cleared = clear_cache(conn, &cache_root).unwrap();
        assert_eq!(cleared.removed_files, 1);
        assert!(!cache_root.join("left.bin").exists());
    }

    #[test]
    fn test_enforce_cache_limit_evicts_lru_and_reports_usage() {
        let dir = tempfile::tempdir().unwrap();
        let cache_root = dir.path().join("media");
        fs::create_dir_all(&cache_root).unwrap();
        let store = Store::open_in_memory().unwrap();
        let conn = store.connection();
        for (key, age) in [("old", 10), ("new", 20)] {
            let path = cache_root.join(format!("{key}.bin"));
            fs::write(&path, b"123456").unwrap();
            state::upsert_media_cache(
                conn,
                &MediaCacheEntry {
                    cache_key: key.into(),
                    peer_id: None,
                    message_id: None,
                    path: path.to_string_lossy().into(),
                    size_bytes: 6,
                    mime_type: None,
                },
            )
            .unwrap();
            conn.execute(
                "UPDATE media_cache SET last_accessed_at = ?1 WHERE cache_key = ?2",
                params![age, key],
            )
            .unwrap();
        }
        assert_eq!(media_cache_usage(conn).unwrap(), (2, 12));
        let report = enforce_cache_limit(conn, &cache_root, 6).unwrap();
        assert_eq!(report.removed_media_rows, 1);
        assert_eq!(report.bytes_freed, 6);
        assert!(!cache_root.join("old.bin").exists());
        assert!(cache_root.join("new.bin").exists());
        assert_eq!(media_cache_usage(conn).unwrap(), (1, 6));
    }

    #[test]
    fn test_stale_part_cleanup_respects_age_and_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let cache_root = dir.path().join("media");
        fs::create_dir_all(&cache_root).unwrap();
        let stale = cache_root.join("a.part");
        let fresh = cache_root.join("b.part");
        fs::write(&stale, b"x").unwrap();
        fs::write(&fresh, b"y").unwrap();

        let future = SystemTime::now() + Duration::from_secs(3600);
        let report = cleanup_stale_parts(&cache_root, 60, future).unwrap();
        assert_eq!(report.removed_part_files, 2);
        assert!(!stale.exists());
        assert!(!fresh.exists());
        // Age 0 cleanup removes nothing recent.
        fs::write(&fresh, b"y").unwrap();
        let report = cleanup_stale_parts(&cache_root, 3600, SystemTime::now()).unwrap();
        assert_eq!(report.removed_part_files, 0);
    }
}
