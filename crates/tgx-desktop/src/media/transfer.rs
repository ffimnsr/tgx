//! Resumable document download engine with collision policy, size verification,
//! cancellation, and content hashing. Network transport is abstracted behind
//! [`ChunkSource`] so tests use synthetic chunks with temporary directories.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};
use tgx_core::filename::{
    choose_suffix_output_path, partial_download_path, safe_output_path, sanitize_filename,
};

use crate::media::cache::{map_io_error, MediaCacheError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollisionPolicy {
    #[default]
    SuffixExisting,
    SkipExisting,
    Overwrite,
    Resume,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    InvalidPath(String),
    Collision(String),
    SizeMismatch { expected: u64, actual: u64 },
    Cancelled,
    Source(String),
    Io(String),
    DiskFull,
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath(message) => write!(f, "invalid transfer path: {message}"),
            Self::Collision(path) => write!(f, "target already exists: {path}"),
            Self::SizeMismatch { expected, actual } => {
                write!(f, "size mismatch: expected {expected} bytes, got {actual}")
            }
            Self::Cancelled => write!(f, "transfer cancelled"),
            Self::Source(message) => write!(f, "transfer source error: {message}"),
            Self::Io(message) => write!(f, "transfer I/O error: {message}"),
            Self::DiskFull => write!(f, "disk full while writing transfer"),
        }
    }
}

impl std::error::Error for TransferError {}

impl From<MediaCacheError> for TransferError {
    fn from(error: MediaCacheError) -> Self {
        match error {
            MediaCacheError::DiskFull => Self::DiskFull,
            MediaCacheError::PathTraversal(message) | MediaCacheError::InvalidKey(message) => {
                Self::InvalidPath(message)
            }
            MediaCacheError::QuotaExceeded { size, limit } => {
                Self::Source(format!("quota exceeded: {size} > {limit}"))
            }
            MediaCacheError::Io(message) => Self::Io(message),
        }
    }
}

/// Pull-based synthetic chunk source. Real transports adapt their stream to
/// this interface; tests use [`FakeChunkSource`].
pub trait ChunkSource {
    fn total_size(&self) -> Option<u64>;
    /// Return bytes starting at `offset`, or `None` at EOF.
    fn read_chunk(&mut self, offset: u64, max_len: usize) -> Result<Option<Vec<u8>>, String>;
}

#[derive(Debug, Clone)]
pub struct FakeChunkSource {
    data: Vec<u8>,
    chunk_size: usize,
    fail_after: Option<u64>,
    fail_message: String,
}

impl FakeChunkSource {
    pub fn new(data: impl Into<Vec<u8>>, chunk_size: usize) -> Self {
        Self {
            data: data.into(),
            chunk_size: chunk_size.max(1),
            fail_after: None,
            fail_message: "synthetic transfer failure".into(),
        }
    }

    pub fn fail_after(mut self, offset: u64, message: impl Into<String>) -> Self {
        self.fail_after = Some(offset);
        self.fail_message = message.into();
        self
    }
}

impl ChunkSource for FakeChunkSource {
    fn total_size(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }

    fn read_chunk(&mut self, offset: u64, max_len: usize) -> Result<Option<Vec<u8>>, String> {
        if self.fail_after.is_some_and(|limit| offset >= limit) {
            return Err(self.fail_message.clone());
        }
        let start = offset as usize;
        if start >= self.data.len() {
            return Ok(None);
        }
        let end = (start + self.chunk_size.min(max_len)).min(self.data.len());
        Ok(Some(self.data[start..end].to_vec()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOptions {
    pub expected_size: Option<u64>,
    pub collision: CollisionPolicy,
    pub max_chunk_bytes: usize,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            expected_size: None,
            collision: CollisionPolicy::SuffixExisting,
            max_chunk_bytes: 64 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    pub resumed_from: u64,
    pub skipped: bool,
}

/// Download into `target_dir` with safe naming, `.part` resume, and size check.
pub fn download_to(
    target_dir: &Path,
    filename: &str,
    source: &mut impl ChunkSource,
    options: &DownloadOptions,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<DownloadOutcome, TransferError> {
    fs::create_dir_all(target_dir).map_err(io_error)?;
    let base_path = safe_output_path(target_dir, filename).map_err(TransferError::InvalidPath)?;
    let target_path = resolve_collision(&base_path, options.collision)?;
    let part_path = partial_download_path(&target_path);
    if options.collision == CollisionPolicy::SkipExisting && target_path.exists() {
        return Ok(DownloadOutcome {
            path: target_path,
            bytes: fs::metadata(&base_path).map(|m| m.len()).unwrap_or(0),
            sha256: String::new(),
            resumed_from: 0,
            skipped: true,
        });
    }
    if options.collision == CollisionPolicy::Error && target_path.exists() {
        return Err(TransferError::Collision(target_path.display().to_string()));
    }

    let expected = options.expected_size.or_else(|| source.total_size());
    let resumed_from = if options.collision == CollisionPolicy::Resume && part_path.exists() {
        fs::metadata(&part_path).map_err(io_error)?.len()
    } else {
        if part_path.exists() {
            fs::remove_file(&part_path).map_err(io_error)?;
        }
        0
    };
    if let Some(expected) = expected {
        if resumed_from > expected {
            return Err(TransferError::SizeMismatch {
                expected,
                actual: resumed_from,
            });
        }
    }

    let mut hasher = Sha256::new();
    if resumed_from > 0 {
        let mut existing = File::open(&part_path).map_err(io_error)?;
        let mut buffer = [0u8; 8192];
        let mut remaining = resumed_from;
        while remaining > 0 {
            let take = remaining.min(buffer.len() as u64) as usize;
            let read = existing.read(&mut buffer[..take]).map_err(io_error)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            remaining -= read as u64;
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&part_path)
        .map_err(io_error)?;
    let mut offset = resumed_from;
    on_progress(offset, expected);
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = file.flush();
            return Err(TransferError::Cancelled);
        }
        let max_len = options.max_chunk_bytes.max(1);
        let chunk = source
            .read_chunk(offset, max_len)
            .map_err(TransferError::Source)?;
        let Some(chunk) = chunk else {
            break;
        };
        if chunk.is_empty() {
            break;
        }
        if let Some(expected) = expected {
            if offset.saturating_add(chunk.len() as u64) > expected {
                let _ = file.flush();
                return Err(TransferError::SizeMismatch {
                    expected,
                    actual: offset.saturating_add(chunk.len() as u64),
                });
            }
        }
        file.write_all(&chunk).map_err(io_error)?;
        hasher.update(&chunk);
        offset = offset.saturating_add(chunk.len() as u64);
        on_progress(offset, expected);
    }
    file.flush().map_err(io_error)?;
    file.sync_all().map_err(io_error)?;
    drop(file);
    if let Some(expected) = expected {
        if offset != expected {
            return Err(TransferError::SizeMismatch {
                expected,
                actual: offset,
            });
        }
    }
    if target_path.exists() {
        fs::remove_file(&target_path).map_err(io_error)?;
    }
    fs::rename(&part_path, &target_path).map_err(io_error)?;
    Ok(DownloadOutcome {
        path: target_path,
        bytes: offset,
        sha256: hex(&hasher.finalize()),
        resumed_from,
        skipped: false,
    })
}

fn resolve_collision(base: &Path, policy: CollisionPolicy) -> Result<PathBuf, TransferError> {
    let exists = |path: &Path| path.exists();
    match policy {
        CollisionPolicy::SuffixExisting => {
            choose_suffix_output_path(base, exists).map_err(TransferError::InvalidPath)
        }
        CollisionPolicy::Overwrite => {
            if base.exists() {
                fs::remove_file(base).map_err(io_error)?;
            }
            let part = partial_download_path(base);
            if part.exists() {
                fs::remove_file(&part).map_err(io_error)?;
            }
            Ok(base.to_path_buf())
        }
        CollisionPolicy::SkipExisting => Ok(base.to_path_buf()),
        CollisionPolicy::Resume => Ok(base.to_path_buf()),
        CollisionPolicy::Error => {
            if base.exists() || partial_download_path(base).exists() {
                Err(TransferError::Collision(base.display().to_string()))
            } else {
                Ok(base.to_path_buf())
            }
        }
    }
}

fn io_error(error: std::io::Error) -> TransferError {
    match map_io_error(error) {
        MediaCacheError::DiskFull => TransferError::DiskFull,
        other => TransferError::Io(other.to_string()),
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// File-backed chunk source used for "Save a copy" without buffering the
/// entire media file in memory.
pub struct FileChunkSource {
    file: File,
    total: u64,
}

impl FileChunkSource {
    pub fn open(path: &Path) -> Result<Self, TransferError> {
        let file = File::open(path).map_err(io_error)?;
        let total = file.metadata().map_err(io_error)?.len();
        Ok(Self { file, total })
    }
}

impl ChunkSource for FileChunkSource {
    fn total_size(&self) -> Option<u64> {
        Some(self.total)
    }

    fn read_chunk(&mut self, offset: u64, max_len: usize) -> Result<Option<Vec<u8>>, String> {
        if offset >= self.total {
            return Ok(None);
        }
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|error| error.to_string())?;
        let len = (self.total - offset).min(max_len as u64) as usize;
        let mut buffer = vec![0u8; len];
        let read = self
            .file
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        buffer.truncate(read);
        Ok(Some(buffer))
    }
}

/// Copy an already downloaded file using the same sanitization, collision, and
/// `.part` rules as a fresh download.
pub fn save_existing_file(
    source_path: &Path,
    target_dir: &Path,
    filename: &str,
    collision: CollisionPolicy,
) -> Result<DownloadOutcome, TransferError> {
    let mut source = FileChunkSource::open(source_path)?;
    let expected_size = source.total_size();
    let cancel = AtomicBool::new(false);
    download_to(
        target_dir,
        filename,
        &mut source,
        &DownloadOptions {
            expected_size,
            collision,
            max_chunk_bytes: 64 * 1024,
        },
        &cancel,
        |_, _| {},
    )
}

/// Shared filename helper exposed for the save dialog and viewer.
pub fn sanitize_download_name(name: &str) -> String {
    sanitize_filename(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn fake_chunk_download_resumes_cancel_reports_errors_and_verifies_size() {
        let dir = tempfile::tempdir().unwrap();
        let payload: Vec<u8> = (0..256u16).map(|value| value as u8).collect();
        let cancel = AtomicBool::new(false);
        let mut progress = Vec::new();
        let outcome = download_to(
            dir.path(),
            "file.bin",
            &mut FakeChunkSource::new(payload.clone(), 32),
            &DownloadOptions {
                expected_size: Some(payload.len() as u64),
                collision: CollisionPolicy::SuffixExisting,
                max_chunk_bytes: 64,
            },
            &cancel,
            |done, total| progress.push((done, total)),
        )
        .unwrap();
        assert_eq!(outcome.bytes, 256);
        assert_eq!(outcome.resumed_from, 0);
        assert_eq!(fs::read(&outcome.path).unwrap(), payload);
        assert!(!progress.is_empty());

        // Partial file resumes from its existing length.
        let part = partial_download_path(&dir.path().join("resume.bin"));
        fs::write(&part, &payload[..100]).unwrap();
        let mut source = FakeChunkSource::new(payload.clone(), 32);
        let outcome = download_to(
            dir.path(),
            "resume.bin",
            &mut source,
            &DownloadOptions {
                expected_size: Some(payload.len() as u64),
                collision: CollisionPolicy::Resume,
                max_chunk_bytes: 64,
            },
            &cancel,
            |_, _| {},
        )
        .unwrap();
        assert_eq!(outcome.resumed_from, 100);
        assert_eq!(fs::read(&outcome.path).unwrap(), payload);

        // Cancellation keeps the partial file.
        let cancel = AtomicBool::new(true);
        let error = download_to(
            dir.path(),
            "cancelled.bin",
            &mut FakeChunkSource::new(payload.clone(), 32),
            &DownloadOptions::default(),
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, TransferError::Cancelled);
        assert!(partial_download_path(&dir.path().join("cancelled.bin")).exists());

        // Source error is surfaced.
        let cancel = AtomicBool::new(false);
        let error = download_to(
            dir.path(),
            "failed.bin",
            &mut FakeChunkSource::new(payload.clone(), 32).fail_after(64, "boom"),
            &DownloadOptions::default(),
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        assert!(matches!(error, TransferError::Source(_)));

        // Wrong expected size is rejected.
        let error = download_to(
            dir.path(),
            "mismatch.bin",
            &mut FakeChunkSource::new(payload, 32),
            &DownloadOptions {
                expected_size: Some(999),
                ..DownloadOptions::default()
            },
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        assert!(matches!(error, TransferError::SizeMismatch { .. }));

        // Suffix collision policy keeps existing file and picks a new name.
        let mut existing = dir.path().join("dup.bin");
        fs::write(&existing, b"old").unwrap();
        let outcome = download_to(
            dir.path(),
            "dup.bin",
            &mut FakeChunkSource::new(b"new".to_vec(), 8),
            &DownloadOptions::default(),
            &cancel,
            |_, _| {},
        )
        .unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"old");
        assert_eq!(outcome.path.file_name().unwrap(), "dup (1).bin");
        existing = outcome.path;
        assert_eq!(fs::read(existing).unwrap(), b"new");
    }

    #[test]
    fn sanitization_matches_cli_rules() {
        assert_eq!(sanitize_download_name("../../CON.txt"), "_CON.txt");
        assert_eq!(sanitize_download_name("..\\evil"), "evil");
    }
}
