//! CLI session/config compatibility detection.
//!
//! The desktop reuses the existing CLI `config.toml` and session file under
//! `~/.config/tgx/`. The session database itself stays owned by grammers; this
//! module only reports whether an existing session/config is present and
//! detects the CLI session lock conflict with an actionable message.

use std::path::{Path, PathBuf};

use crate::error::{StoreError, StoreResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatPaths {
    pub session_path: PathBuf,
    pub config_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    Missing,
    Reusable,
    Locked { lock_path: PathBuf, stale: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatReport {
    pub session: SessionStatus,
    pub session_path: PathBuf,
    pub config_present: bool,
    pub config_path: PathBuf,
    /// True when an existing session can be opened without re-login.
    pub reuse_session_without_login: bool,
}

/// Inspect CLI session and config paths without mutating them.
pub fn detect(
    paths: &CompatPaths,
    stale_lock_secs: u64,
    now_unix: u64,
) -> StoreResult<CompatReport> {
    let lock_path = paths.session_path.with_extension("lock");
    let session = if lock_path.exists() {
        let stale = lock_is_stale(&lock_path, stale_lock_secs, now_unix)?;
        SessionStatus::Locked { lock_path, stale }
    } else if paths.session_path.exists() {
        SessionStatus::Reusable
    } else {
        SessionStatus::Missing
    };
    let config_present = paths.config_path.exists();
    Ok(CompatReport {
        reuse_session_without_login: matches!(session, SessionStatus::Reusable),
        session,
        session_path: paths.session_path.clone(),
        config_present,
        config_path: paths.config_path.clone(),
    })
}

/// Return an actionable error when a live (non-stale) session lock is held.
pub fn ensure_session_unlocked(
    session_path: &Path,
    stale_lock_secs: u64,
    now_unix: u64,
) -> StoreResult<()> {
    let lock_path = session_path.with_extension("lock");
    if !lock_path.exists() {
        return Ok(());
    }
    if lock_is_stale(&lock_path, stale_lock_secs, now_unix)? {
        return Ok(());
    }
    Err(StoreError::LockConflict {
        path: session_path.to_path_buf(),
        message: format!(
            "session '{}' is already in use by another tgx process (lock '{}'); \
             wait for it to finish or re-run with --force-unlock",
            session_path.display(),
            lock_path.display()
        ),
    })
}

fn lock_is_stale(lock_path: &Path, stale_lock_secs: u64, now_unix: u64) -> StoreResult<bool> {
    let modified = std::fs::metadata(lock_path)
        .and_then(|m| m.modified())
        .map_err(|e| StoreError::io(lock_path, e))?;
    let mtime_unix = modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    Ok(now_unix.saturating_sub(mtime_unix) >= stale_lock_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_reusable_session_and_config() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        let config = dir.path().join("config.toml");
        std::fs::write(&session, b"session").unwrap();
        std::fs::write(&config, "telegram_api_id = 1\n").unwrap();

        let report = detect(
            &CompatPaths {
                session_path: session.clone(),
                config_path: config,
            },
            1800,
            10_000,
        )
        .unwrap();
        assert_eq!(report.session, SessionStatus::Reusable);
        assert!(report.config_present);
        assert!(report.reuse_session_without_login);
        ensure_session_unlocked(&session, 1800, 10_000).unwrap();
    }

    #[test]
    fn test_locked_session_reports_actionable_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        std::fs::write(&session, b"session").unwrap();
        let lock = session.with_extension("lock");
        std::fs::write(&lock, b"{}").unwrap();
        let mtime = std::fs::metadata(&lock)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let report = detect(
            &CompatPaths {
                session_path: session.clone(),
                config_path: dir.path().join("config.toml"),
            },
            1800,
            mtime,
        )
        .unwrap();
        assert!(matches!(
            report.session,
            SessionStatus::Locked { stale: false, .. }
        ));
        assert!(!report.reuse_session_without_login);

        let error = ensure_session_unlocked(&session, 1800, mtime).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("already in use by another tgx process"));
        assert!(message.contains("--force-unlock"));

        // Stale lock is reported as stale and does not block.
        let later = mtime + 3600;
        let report = detect(
            &CompatPaths {
                session_path: session.clone(),
                config_path: dir.path().join("config.toml"),
            },
            1800,
            later,
        )
        .unwrap();
        assert!(matches!(
            report.session,
            SessionStatus::Locked { stale: true, .. }
        ));
        ensure_session_unlocked(&session, 1800, later).unwrap();
    }
}
