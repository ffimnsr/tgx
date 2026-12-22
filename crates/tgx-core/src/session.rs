use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Options controlling how the session lock is acquired.
#[derive(Clone, Copy, Debug)]
pub struct SessionOptions {
    pub force_unlock: bool,
    pub stale_lock_timeout: Duration,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            force_unlock: false,
            stale_lock_timeout: Duration::from_secs(30 * 60),
        }
    }
}

/// Return the default session directory path: `~/.config/tgx/`
pub fn default_config_dir() -> Result<PathBuf> {
    let config_dir = dirs::config_dir().context("Could not determine the user config directory")?;
    Ok(config_dir.join("tgx"))
}

/// Resolve the session file path from an optional override.
///
/// If `override_path` is given it is used as-is (file path).
/// Otherwise returns `~/.config/tgx/session`.
pub fn resolve_session_path(override_path: Option<PathBuf>) -> Result<PathBuf> {
    match override_path {
        Some(p) => Ok(p),
        None => {
            let dir = default_config_dir()?;
            Ok(dir.join("session"))
        }
    }
}

/// Resolve the config file path.
///
/// Returns `~/.config/tgx/config.toml`.
pub fn resolve_config_path() -> Result<PathBuf> {
    Ok(default_config_dir()?.join("config.toml"))
}

/// Remove the session file and any adjacent lock file.
pub fn clear_session(path: &Path) -> Result<bool> {
    let mut removed_any = false;

    if path.exists() {
        std::fs::remove_file(path)
            .with_context(|| format!("Failed to remove session file '{}'", path.display()))?;
        removed_any = true;
    }

    let lock_path = path.with_extension("lock");
    if lock_path.exists() {
        std::fs::remove_file(&lock_path).with_context(|| {
            format!(
                "Failed to remove session lock file '{}'",
                lock_path.display()
            )
        })?;
        removed_any = true;
    }

    Ok(removed_any)
}

/// Ensure that the parent directory of `path` exists, creating it if needed.
pub fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory '{}'", parent.display()))?;
    }
    Ok(())
}

/// Exclusive session lock file guard shared between CLI and desktop.
pub struct SessionLock {
    path: PathBuf,
    _file: std::fs::File,
}

impl SessionLock {
    pub fn acquire(session_path: &Path, options: SessionOptions) -> Result<Self> {
        let lock_path = session_path.with_extension("lock");
        if options.force_unlock && lock_path.exists() {
            std::fs::remove_file(&lock_path).with_context(|| {
                format!(
                    "Failed to remove session lock file '{}' during force unlock",
                    lock_path.display()
                )
            })?;
        } else if lock_owner_is_dead(&lock_path) {
            std::fs::remove_file(&lock_path).with_context(|| {
                format!(
                    "Failed to remove dead-process session lock file '{}'",
                    lock_path.display()
                )
            })?;
        } else if let Some(age) = lock_age(&lock_path)? {
            if age >= options.stale_lock_timeout {
                std::fs::remove_file(&lock_path).with_context(|| {
                    format!(
                        "Failed to remove stale session lock file '{}'",
                        lock_path.display()
                    )
                })?;
            }
        }

        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .with_context(|| {
                format!(
                    "Session '{}' is already in use by another tgx process. Wait for it to finish, allow stale-lock expiry, or re-run with `--force-unlock` for lock file '{}'.",
                    session_path.display(),
                    lock_path.display()
                )
            })?;

        let metadata = LockMetadata {
            pid: std::process::id(),
            created_unix: unix_timestamp(),
        };
        serde_json::to_writer(&file, &metadata).context("Failed to write session lock metadata")?;

        Ok(Self {
            path: lock_path,
            _file: file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Serialize, Deserialize)]
struct LockMetadata {
    pid: u32,
    created_unix: u64,
}

#[cfg(target_os = "linux")]
fn lock_owner_is_dead(lock_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(lock_path) else {
        return false;
    };
    let Ok(meta) = serde_json::from_str::<LockMetadata>(&raw) else {
        return false;
    };
    meta.pid > 0 && !Path::new(&format!("/proc/{}", meta.pid)).exists()
}

#[cfg(not(target_os = "linux"))]
fn lock_owner_is_dead(_lock_path: &Path) -> bool {
    false
}

fn lock_age(lock_path: &Path) -> Result<Option<Duration>> {
    if !lock_path.exists() {
        return Ok(None);
    }

    let modified = std::fs::metadata(lock_path)
        .with_context(|| format!("Failed to inspect lock file '{}'", lock_path.display()))?
        .modified()
        .with_context(|| format!("Failed to read lock mtime '{}'", lock_path.display()))?;
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default();
    Ok(Some(age))
}

pub fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_session_path_override() {
        let p = PathBuf::from("/tmp/my-session");
        let result = resolve_session_path(Some(p.clone())).unwrap();
        assert_eq!(result, p);
    }

    #[test]
    fn test_resolve_session_path_default() {
        let result = resolve_session_path(None).unwrap();
        assert!(result.ends_with("tgx/session"));
    }

    #[test]
    fn test_resolve_config_path_default() {
        let result = resolve_config_path().unwrap();
        assert!(result.ends_with("tgx/config.toml"));
    }

    #[test]
    fn test_clear_session_removes_session_and_lock() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        let lock = session.with_extension("lock");
        std::fs::write(&session, b"data").unwrap();
        std::fs::write(&lock, b"lock").unwrap();

        assert!(clear_session(&session).unwrap());
        assert!(!session.exists());
        assert!(!lock.exists());
        assert!(!clear_session(&session).unwrap());
    }

    #[test]
    fn test_session_lock_conflict_and_release() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");

        let lock = SessionLock::acquire(&session, SessionOptions::default()).unwrap();
        assert!(session.with_extension("lock").exists());

        let error = SessionLock::acquire(&session, SessionOptions::default())
            .err()
            .expect("second lock must fail");
        let message = format!("{:#}", error);
        assert!(message.contains("already in use by another tgx process"));
        assert!(message.contains("--force-unlock"));

        drop(lock);
        assert!(!session.with_extension("lock").exists());
        let _again = SessionLock::acquire(&session, SessionOptions::default()).unwrap();
    }

    #[test]
    fn test_session_lock_force_unlock_and_stale_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        let lock_path = session.with_extension("lock");

        std::fs::write(&lock_path, b"stale").unwrap();
        let _lock = SessionLock::acquire(
            &session,
            SessionOptions {
                force_unlock: true,
                stale_lock_timeout: Duration::from_secs(30 * 60),
            },
        )
        .unwrap();
        drop(_lock);

        std::fs::write(&lock_path, b"stale").unwrap();
        let _lock = SessionLock::acquire(
            &session,
            SessionOptions {
                force_unlock: false,
                stale_lock_timeout: Duration::ZERO,
            },
        )
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_session_lock_recovers_dead_pid_lock() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        let lock_path = session.with_extension("lock");
        let dead = LockMetadata {
            pid: u32::MAX,
            created_unix: unix_timestamp(),
        };
        std::fs::write(&lock_path, serde_json::to_vec(&dead).unwrap()).unwrap();

        let _lock = SessionLock::acquire(&session, SessionOptions::default()).unwrap();
    }
}
