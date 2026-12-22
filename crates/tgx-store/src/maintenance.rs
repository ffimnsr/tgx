//! Database maintenance: WAL checkpoint, vacuum policy, and size reporting.

use rusqlite::Connection;
use std::fs;
use std::path::Path;

use crate::error::{StoreError, StoreResult};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MaintenanceReport {
    pub wal_checkpoint_busy: bool,
    pub wal_checkpoint_log_frames: i64,
    pub wal_checkpoint_checkpointed_frames: i64,
    pub vacuumed: bool,
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
}

/// Database/cache size summary for settings UI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreSize {
    pub db_bytes: u64,
    pub wal_bytes: u64,
    pub shm_bytes: u64,
}

pub fn store_size(db_path: &Path) -> StoreResult<StoreSize> {
    let wal = sibling(db_path, "-wal");
    let shm = sibling(db_path, "-shm");
    Ok(StoreSize {
        db_bytes: file_size(db_path)?,
        wal_bytes: file_size(&wal)?,
        shm_bytes: file_size(&shm)?,
    })
}

fn sibling(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

fn file_size(path: &Path) -> StoreResult<u64> {
    match fs::metadata(path) {
        Ok(meta) => Ok(meta.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(StoreError::io(path, e)),
    }
}

/// Total size of files under a cache directory (used by settings UI).
pub fn cache_size_bytes(cache_root: &Path) -> StoreResult<u64> {
    if !cache_root.exists() {
        return Ok(0);
    }
    let mut total = 0u64;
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
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Ok(total)
}

/// Run a WAL checkpoint (TRUNCATE) and optionally `VACUUM` when the freelist
/// ratio exceeds `vacuum_threshold` (0 disables vacuuming). Intended to be
/// invoked through the `StoreActor` so it never blocks the UI thread.
pub fn run_maintenance(conn: &Connection) -> StoreResult<MaintenanceReport> {
    run_maintenance_with_policy(conn, 0.25)
}

pub fn run_maintenance_with_policy(
    conn: &Connection,
    vacuum_threshold: f64,
) -> StoreResult<MaintenanceReport> {
    let mut report = MaintenanceReport::default();

    let (busy, log, checkpointed): (i64, i64, i64) =
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    report.wal_checkpoint_busy = busy != 0;
    report.wal_checkpoint_log_frames = log;
    report.wal_checkpoint_checkpointed_frames = checkpointed;

    if vacuum_threshold > 0.0 {
        let page_count: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
        let freelist: i64 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
        let page_size: i64 = conn.query_row("PRAGMA page_size", [], |row| row.get(0))?;
        if page_count > 0 {
            let ratio = freelist as f64 / page_count as f64;
            if ratio >= vacuum_threshold {
                conn.execute_batch("VACUUM")?;
                report.vacuumed = true;
            }
        }
        report.db_size_bytes = (page_count.max(0) as u64).saturating_mul(page_size.max(0) as u64);
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn test_maintenance_checkpoint_and_vacuum_policy() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("store.db");
        let store = Store::open(&db_path).unwrap();
        let conn = store.connection();
        for i in 0..200 {
            conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)",
                rusqlite::params![format!("k{i}"), "x".repeat(100)],
            )
            .unwrap();
        }
        conn.execute("DELETE FROM meta WHERE key != 'k0'", [])
            .unwrap();

        let report = run_maintenance_with_policy(conn, 0.0).unwrap();
        assert!(!report.wal_checkpoint_busy);
        assert!(!report.vacuumed);

        let report = run_maintenance_with_policy(conn, 0.01).unwrap();
        assert!(report.vacuumed);

        let size = store_size(&db_path).unwrap();
        assert!(size.db_bytes > 0);
    }
}
