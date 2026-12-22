//! Media cache directories, cache keys, size accounting, and path safety.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tgx_store::crypto::PasscodeCipher;

use tgx_core::filename::{partial_download_path, sanitize_filename};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaCacheError {
    InvalidKey(String),
    PathTraversal(String),
    DiskFull,
    QuotaExceeded { size: u64, limit: u64 },
    Io(String),
}

impl std::fmt::Display for MediaCacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidKey(key) => write!(f, "invalid media cache key: {key}"),
            Self::PathTraversal(path) => write!(f, "unsafe media cache path: {path}"),
            Self::DiskFull => write!(f, "disk full while writing media cache"),
            Self::QuotaExceeded { size, limit } => {
                write!(f, "media cache entry {size} bytes exceeds limit {limit}")
            }
            Self::Io(error) => write!(f, "media cache I/O error: {error}"),
        }
    }
}

impl std::error::Error for MediaCacheError {}

impl From<io::Error> for MediaCacheError {
    fn from(error: io::Error) -> Self {
        map_io_error(error)
    }
}

/// Map platform disk-full errors to an actionable media error.
pub fn map_io_error(error: io::Error) -> MediaCacheError {
    if is_disk_full(&error) {
        MediaCacheError::DiskFull
    } else {
        MediaCacheError::Io(error.to_string())
    }
}

fn is_disk_full(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    // ENOSPC on Linux/macOS, ERROR_DISK_FULL/ERROR_HANDLE_DISK_FULL on Windows.
    matches!(error.raw_os_error(), Some(28) | Some(112) | Some(39))
}

/// Build a deterministic cache key containing account, media id, size, and
/// version, matching the media pipeline contract.
pub fn cache_key(account_id: &str, media_id: &str, size: u64, version: &str) -> String {
    format!(
        "{}/{}/{}/{}",
        sanitize_segment(account_id),
        sanitize_segment(media_id),
        size,
        sanitize_segment(version)
    )
}

fn sanitize_segment(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.').trim_matches('_');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    pub path: PathBuf,
    pub size: u64,
    pub last_used: u64,
}

/// Bounded disk cache with LRU eviction and safe path resolution.
#[derive(Clone)]
pub struct MediaCache {
    root: PathBuf,
    account_id: String,
    limit_bytes: u64,
    entries: HashMap<String, CacheEntry>,
    clock: u64,
    cipher: Option<Arc<dyn PasscodeCipher>>,
}

impl std::fmt::Debug for MediaCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaCache")
            .field("root", &self.root)
            .field("account_id", &self.account_id)
            .field("limit_bytes", &self.limit_bytes)
            .field("entries", &self.entries.len())
            .field("encrypted", &self.cipher.is_some())
            .finish()
    }
}

impl MediaCache {
    pub fn new(root: impl Into<PathBuf>, account_id: impl Into<String>, limit_bytes: u64) -> Self {
        let root = root.into();
        let account_id = sanitize_segment(&account_id.into());
        Self {
            root,
            account_id,
            limit_bytes,
            entries: HashMap::new(),
            clock: 0,
            cipher: None,
        }
    }

    /// Enable or disable transparent payload encryption for subsequent writes.
    pub fn set_cipher(&mut self, cipher: Option<Arc<dyn PasscodeCipher>>) {
        self.cipher = cipher;
    }

    pub fn has_cipher(&self) -> bool {
        self.cipher.is_some()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn limit_bytes(&self) -> u64 {
        self.limit_bytes
    }

    pub fn set_limit_bytes(&mut self, limit_bytes: u64) {
        self.limit_bytes = limit_bytes;
    }

    pub fn ensure_dirs(&self) -> Result<PathBuf, MediaCacheError> {
        let dir = self.root.join(&self.account_id);
        fs::create_dir_all(&dir)?;
        ensure_no_symlink(&self.root, &dir)?;
        Ok(dir)
    }

    /// Resolve a cache key to a safe path under this account's cache directory.
    pub fn path_for_key(&self, key: &str) -> Result<PathBuf, MediaCacheError> {
        if key.is_empty() || key.contains('\0') || key.starts_with('/') || key.contains('\\') {
            return Err(MediaCacheError::InvalidKey(key.to_string()));
        }
        let segments: Vec<&str> = key.split('/').collect();
        if segments.iter().any(|segment| {
            segment.is_empty() || *segment == "." || *segment == ".." || segment.contains(':')
        }) {
            return Err(MediaCacheError::PathTraversal(key.to_string()));
        }
        if segments.first().copied() != Some(self.account_id.as_str()) {
            return Err(MediaCacheError::PathTraversal(key.to_string()));
        }
        let path = self.root.join(key);
        if !path.starts_with(&self.root)
            || path
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(MediaCacheError::PathTraversal(key.to_string()));
        }
        Ok(path)
    }

    /// Insert bytes atomically, update accounting, and evict LRU entries until
    /// the configured limit is respected.
    pub fn insert(&mut self, key: &str, bytes: &[u8]) -> Result<PathBuf, MediaCacheError> {
        let size = bytes.len() as u64;
        if size > self.limit_bytes {
            return Err(MediaCacheError::QuotaExceeded {
                size,
                limit: self.limit_bytes,
            });
        }
        let payload = match &self.cipher {
            Some(cipher) => cipher
                .encrypt(bytes)
                .map_err(|error| MediaCacheError::Io(error.to_string()))?,
            None => bytes.to_vec(),
        };
        let stored_size = payload.len() as u64;
        if stored_size > self.limit_bytes {
            return Err(MediaCacheError::QuotaExceeded {
                size: stored_size,
                limit: self.limit_bytes,
            });
        }
        let path = self.path_for_key(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            ensure_no_symlink(&self.root, parent)?;
        }
        let temp = temp_path(&path);
        let write_result = (|| -> io::Result<()> {
            fs::write(&temp, &payload)?;
            fs::rename(&temp, &path)?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp);
            return Err(map_io_error(error));
        }
        self.clock = self.clock.saturating_add(1);
        self.entries.insert(
            key.to_string(),
            CacheEntry {
                path: path.clone(),
                size: stored_size,
                last_used: self.clock,
            },
        );
        self.evict_to_limit();
        Ok(path)
    }

    pub fn touch(&mut self, key: &str) -> bool {
        let Some(entry) = self.entries.get_mut(key) else {
            return false;
        };
        self.clock = self.clock.saturating_add(1);
        entry.last_used = self.clock;
        true
    }

    pub fn get_path(&mut self, key: &str) -> Option<PathBuf> {
        if !self.entries.contains_key(key) {
            return None;
        }
        self.touch(key);
        self.entries.get(key).map(|entry| entry.path.clone())
    }

    /// Read a cached payload, decrypting it when cache encryption is enabled.
    pub fn read_bytes(&mut self, key: &str) -> Result<Vec<u8>, MediaCacheError> {
        if !self.entries.contains_key(key) {
            return Err(MediaCacheError::InvalidKey(key.to_string()));
        }
        let path = self
            .entries
            .get(key)
            .map(|entry| entry.path.clone())
            .ok_or_else(|| MediaCacheError::InvalidKey(key.to_string()))?;
        let raw = fs::read(&path).map_err(map_io_error)?;
        self.touch(key);
        match &self.cipher {
            Some(cipher) => cipher
                .decrypt(&raw)
                .map_err(|error| MediaCacheError::Io(error.to_string())),
            None => Ok(raw),
        }
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let Some(entry) = self.entries.remove(key) else {
            return false;
        };
        let _ = fs::remove_file(&entry.path);
        true
    }

    pub fn clear(&mut self) -> usize {
        let count = self.entries.len();
        for entry in self.entries.drain().map(|(_, entry)| entry) {
            let _ = fs::remove_file(&entry.path);
        }
        let _ = fs::remove_file(self.root.join(&self.account_id).join("index.tmp"));
        count
    }

    /// Remove least-recently-used entries until total size is under the limit.
    pub fn evict_to_limit(&mut self) -> Vec<String> {
        let mut evicted = Vec::new();
        while self.total_size() > self.limit_bytes {
            let Some((key, _)) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| (entry.last_used, entry.size))
                .map(|(key, entry)| (key.clone(), entry.last_used))
            else {
                break;
            };
            self.remove(&key);
            evicted.push(key);
        }
        evicted
    }

    pub fn total_size(&self) -> u64 {
        self.entries
            .values()
            .fold(0u64, |total, entry| total.saturating_add(entry.size))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Scan the account cache directory and return `(files, bytes)`.
    pub fn usage_on_disk(&self) -> Result<(usize, u64), MediaCacheError> {
        let dir = self.root.join(&self.account_id);
        if !dir.exists() {
            return Ok((0, 0));
        }
        let mut files = 0usize;
        let mut bytes = 0u64;
        let mut stack = vec![dir];
        while let Some(current) = stack.pop() {
            for entry in fs::read_dir(&current)? {
                let entry = entry?;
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
                    files += 1;
                    bytes = bytes.saturating_add(meta.len());
                }
            }
        }
        Ok((files, bytes))
    }

    /// Remove stale `.part` files under this account cache directory.
    pub fn cleanup_parts(&self, max_age_secs: u64, now: std::time::SystemTime) -> usize {
        let dir = self.root.join(&self.account_id);
        if !dir.exists() {
            return 0;
        }
        let mut removed = 0usize;
        let mut stack = vec![dir];
        while let Some(current) = stack.pop() {
            let Ok(entries) = fs::read_dir(&current) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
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
                    .and_then(|m| now.duration_since(m).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if age >= max_age_secs && fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }
}

fn ensure_no_symlink(root: &Path, path: &Path) -> Result<(), MediaCacheError> {
    let mut current = path.to_path_buf();
    while current.starts_with(root) && current != root {
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                return Err(MediaCacheError::PathTraversal(
                    current.to_string_lossy().into_owned(),
                ));
            }
        }
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent.to_path_buf();
    }
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_string());
    path.with_file_name(format!("{}.tmp-{}-{counter}", name, std::process::id()))
}

/// Public helper used by tests and the transfer pipeline to validate that a
/// path is safe for writing under a root directory.
pub fn ensure_within_root(root: &Path, path: &Path) -> Result<PathBuf, MediaCacheError> {
    if !path.starts_with(root)
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(MediaCacheError::PathTraversal(
            path.to_string_lossy().into_owned(),
        ));
    }
    Ok(path.to_path_buf())
}

/// Re-export the CLI sanitizer so callers share one rule set.
pub fn safe_media_filename(name: &str) -> String {
    sanitize_filename(name)
}

/// Re-export `.part` naming for media transfers.
pub fn part_path(path: &Path) -> PathBuf {
    partial_download_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn cache_keys_include_account_media_size_and_version() {
        let key = cache_key("acct/1", "media:2", 4096, "v1");
        assert!(key.contains("acct_1"));
        assert!(key.contains("media_2"));
        assert!(key.contains("4096"));
        assert!(key.ends_with("/v1"));
    }

    #[test]
    fn cache_rejects_traversal_and_symlink_escapes() {
        let dir = tempfile::tempdir().unwrap();
        let cache = MediaCache::new(dir.path().join("media"), "acct", 1024);
        assert!(matches!(
            cache.path_for_key("acct/../escape"),
            Err(MediaCacheError::PathTraversal(_))
        ));
        assert!(matches!(
            cache.path_for_key("/etc/passwd"),
            Err(MediaCacheError::InvalidKey(_))
        ));
        assert!(matches!(
            cache.path_for_key("other/file"),
            Err(MediaCacheError::PathTraversal(_))
        ));
        let key = cache_key("acct", "m1", 3, "v1");
        let path = cache.path_for_key(&key).unwrap();
        assert!(path.starts_with(dir.path().join("media")));
    }

    #[test]
    fn cache_tracks_size_and_evicts_lru() {
        let dir = tempfile::tempdir().unwrap();
        let mut cache = MediaCache::new(dir.path().join("media"), "acct", 10);
        let a = cache_key("acct", "a", 4, "v1");
        let b = cache_key("acct", "b", 4, "v1");
        let c = cache_key("acct", "c", 4, "v1");
        cache.insert(&a, b"aaaa").unwrap();
        cache.insert(&b, b"bbbb").unwrap();
        assert!(cache.touch(&a));
        assert!(cache.touch(&a));
        cache.insert(&c, b"cccc").unwrap();
        assert!(cache.get_path(&a).is_some());
        assert!(cache.get_path(&c).is_some());
        assert!(cache.get_path(&b).is_none());
        assert_eq!(cache.total_size(), 8);
        assert_eq!(cache.usage_on_disk().unwrap().1, 8);
    }

    #[test]
    fn cache_maps_disk_full_and_rejects_oversize_entries() {
        assert_eq!(
            map_io_error(io::Error::from_raw_os_error(28)),
            MediaCacheError::DiskFull
        );
        assert_eq!(
            map_io_error(io::Error::from(io::ErrorKind::StorageFull)),
            MediaCacheError::DiskFull
        );
        let dir = tempfile::tempdir().unwrap();
        let mut cache = MediaCache::new(dir.path().join("media"), "acct", 3);
        let key = cache_key("acct", "big", 4, "v1");
        assert_eq!(
            cache.insert(&key, b"1234"),
            Err(MediaCacheError::QuotaExceeded { size: 4, limit: 3 })
        );
    }

    #[test]
    fn cache_cleanup_removes_stale_parts() {
        let dir = tempfile::tempdir().unwrap();
        let cache = MediaCache::new(dir.path().join("media"), "acct", 1024);
        let account = cache.ensure_dirs().unwrap();
        let part = account.join("a.part");
        fs::write(&part, b"partial").unwrap();
        let future = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(cache.cleanup_parts(60, future), 1);
        assert!(!part.exists());
    }
}
