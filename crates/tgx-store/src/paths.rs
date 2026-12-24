//! Platform paths and POSIX permission enforcement for store files.
//!
//! Desktop cache/config paths follow platform conventions via `dirs`. The CLI
//! session/config compatibility paths live under `~/.config/tgx/` and are
//! resolved by the CLI/core; store paths are separate (`data_dir` for the
//! SQLite database, `cache_dir` for media and `.part` files).

use std::fs::{self, Permissions};
use std::path::{Path, PathBuf};

use crate::error::{StoreError, StoreResult};

const APP_DIR: &str = "tgx";

/// Application data directory (database, settings): `~/.local/share/tgx` on
/// Linux, `~/Library/Application Support/tgx` on macOS, `%APPDATA%\\tgx` on
/// Windows.
pub fn data_dir() -> StoreResult<PathBuf> {
    dirs::data_dir()
        .map(|dir| dir.join(APP_DIR))
        .ok_or_else(|| StoreError::InvalidData("could not determine user data directory".into()))
}

/// Application cache directory (media cache, partial downloads).
pub fn cache_dir() -> StoreResult<PathBuf> {
    dirs::cache_dir()
        .map(|dir| dir.join(APP_DIR))
        .ok_or_else(|| StoreError::InvalidData("could not determine user cache directory".into()))
}

/// Default SQLite database path.
pub fn database_path() -> StoreResult<PathBuf> {
    Ok(data_dir()?.join("store.db"))
}

/// Default settings file path (atomic versioned JSON file).
pub fn settings_path() -> StoreResult<PathBuf> {
    Ok(data_dir()?.join("settings.json"))
}

/// Default media cache directory.
pub fn media_cache_dir() -> StoreResult<PathBuf> {
    Ok(cache_dir()?.join("media"))
}

/// User-facing downloads directory. Falls back to `<data_dir>/downloads` when
/// the platform has no configured downloads folder.
pub fn downloads_dir() -> StoreResult<PathBuf> {
    if let Some(dir) = dirs::download_dir() {
        return Ok(dir);
    }
    Ok(data_dir()?.join("downloads"))
}

/// Create `path` (and parents) and enforce `0700` on POSIX.
pub fn ensure_private_dir(path: &Path) -> StoreResult<()> {
    fs::create_dir_all(path).map_err(|e| StoreError::io(path, e))?;
    set_private_permissions(path, true)?;
    Ok(())
}

/// Enforce `0600` on an existing file (no-op on non-POSIX platforms).
pub fn ensure_private_file(path: &Path) -> StoreResult<()> {
    if path.exists() {
        set_private_permissions(path, false)?;
    }
    Ok(())
}

/// Enforce `0600` on the database and its WAL/SHM siblings when present.
pub fn ensure_private_db_files(db_path: &Path) -> StoreResult<()> {
    ensure_private_file(db_path)?;
    for suffix in ["-wal", "-shm"] {
        let mut name = db_path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(suffix);
        ensure_private_file(&db_path.with_file_name(name))?;
    }
    Ok(())
}

/// Create a new owner-only file (`0600` on POSIX, `create_new` to refuse
/// overwriting or following an existing path/symlink).
pub fn create_private_file(path: &Path) -> StoreResult<std::fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|e| StoreError::io(path, e))
}

/// Enforce `0700` for directories or `0600` for files on POSIX.
///
/// Windows ACLs are inherited from the parent profile directory; this crate
/// does not attempt to replace them, and the limitation is documented.
pub fn set_private_permissions(path: &Path, is_dir: bool) -> StoreResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if is_dir { 0o700 } else { 0o600 };
        let perms = Permissions::from_mode(mode);
        fs::set_permissions(path, perms).map_err(|e| StoreError::io(path, e))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, is_dir);
    }
    Ok(())
}

/// Best-effort check that the process umask/OS will not widen a file beyond
/// owner-only. Returns the observed mode on POSIX, `None` elsewhere.
pub fn mode_bits(path: &Path) -> StoreResult<Option<u32>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::metadata(path).map_err(|e| StoreError::io(path, e))?;
        Ok(Some(meta.permissions().mode() & 0o777))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ensure_private_dir_and_file_modes() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a").join("b");
        ensure_private_dir(&nested).unwrap();
        let file = nested.join("store.db");
        fs::write(&file, b"x").unwrap();
        ensure_private_file(&file).unwrap();

        #[cfg(unix)]
        {
            assert_eq!(mode_bits(&nested).unwrap(), Some(0o700));
            assert_eq!(mode_bits(&file).unwrap(), Some(0o600));
        }
        #[cfg(not(unix))]
        {
            assert_eq!(mode_bits(&nested).unwrap(), None);
        }
    }
}
