//! Resumable segmented download engine inspired by aria2's multi-connection
//! transfer model. Each file is split into aligned segments fetched by parallel
//! workers; completed segment indexes are persisted beside the `.part` file so
//! pause/resume only refetches missing ranges.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use tgx_core::api::{raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE, ApiError};
use tgx_core::filename::{partial_download_path, partial_download_state_path};

use crate::backend::DownloadProgressCallback;

pub(crate) const DOWNLOAD_SEGMENT_SIZE: u64 = 512 * 1024;
pub(crate) const MAX_DOWNLOAD_CONNECTIONS: usize = 6;
const MAX_DOWNLOAD_RETRIES: u32 = 4;
const RETRY_BASE_DELAY: Duration = Duration::from_millis(250);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const STATE_VERSION: u32 = 1;

pub(crate) type SegmentFuture =
    Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, ApiError>> + Send>>;

/// Byte-range transport used by the segmented downloader. Implementations must
/// return the aligned range starting at `offset` (up to `limit` bytes).
pub(crate) trait RangeFetcher: Send + Sync {
    fn fetch(&self, offset: u64, limit: usize) -> SegmentFuture;
}

#[derive(Debug, Clone, Copy)]
struct EngineOptions {
    segment_size: u64,
    connections: usize,
    max_retries: u32,
    retry_delay: Duration,
    progress_interval: Duration,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            segment_size: DOWNLOAD_SEGMENT_SIZE,
            connections: MAX_DOWNLOAD_CONNECTIONS,
            max_retries: MAX_DOWNLOAD_RETRIES,
            retry_delay: RETRY_BASE_DELAY,
            progress_interval: PROGRESS_INTERVAL,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PartialState {
    version: u32,
    total_size: u64,
    segment_size: u64,
    completed: Vec<u32>,
}

impl PartialState {
    fn fresh(total_size: u64, segment_size: u64) -> Self {
        Self {
            version: STATE_VERSION,
            total_size,
            segment_size,
            completed: Vec::new(),
        }
    }

    fn is_compatible(&self, total_size: u64, segment_size: u64) -> bool {
        self.version == STATE_VERSION
            && self.total_size == total_size
            && self.segment_size == segment_size
    }
}

/// Download `total_size` bytes into `target_path` using parallel range workers.
pub(crate) async fn download_segmented(
    target_path: &Path,
    total_size: u64,
    fetcher: Arc<dyn RangeFetcher>,
    progress: DownloadProgressCallback,
) -> Result<u64, ApiError> {
    download_segmented_with_options(
        target_path,
        total_size,
        fetcher,
        progress,
        EngineOptions::default(),
    )
    .await
}

async fn download_segmented_with_options(
    target_path: &Path,
    total_size: u64,
    fetcher: Arc<dyn RangeFetcher>,
    progress: DownloadProgressCallback,
    options: EngineOptions,
) -> Result<u64, ApiError> {
    let parent = target_path.parent().ok_or_else(|| {
        ApiError::Storage(format!(
            "download target has no parent directory: {}",
            target_path.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|error| storage_error(parent, error))?;
    let part_path = partial_download_path(target_path);
    let state_path = partial_download_state_path(&part_path);
    let segment_size = options.segment_size.max(4096);
    let num_segments = u32::try_from(total_size.div_ceil(segment_size))
        .map_err(|_| ApiError::Storage("download is too large to segment".to_string()))?;
    let state = load_or_prepare_partial(
        &part_path,
        &state_path,
        total_size,
        segment_size,
        num_segments,
    )
    .map_err(|error| storage_error(&part_path, error))?;
    let completed: HashSet<u32> = state.completed.iter().copied().collect();
    let missing: Vec<u32> = (0..num_segments)
        .filter(|index| !completed.contains(index))
        .collect();
    let resumed_bytes: u64 = state
        .completed
        .iter()
        .filter_map(|index| segment_bounds(*index, segment_size, total_size))
        .map(|(start, end)| end - start)
        .sum();
    progress(resumed_bytes, Some(total_size));

    if !missing.is_empty() {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&part_path)
            .map_err(|error| storage_error(&part_path, error))?;
        let shared = Arc::new(SharedTransfer {
            file: Arc::new(file),
            state_path,
            state: Mutex::new(state),
            downloaded: AtomicU64::new(resumed_bytes),
            abort: AtomicBool::new(false),
            progress,
            last_report: Mutex::new(Instant::now() - options.progress_interval),
        });
        let next_missing = Arc::new(AtomicUsize::new(0));
        let missing = Arc::new(missing);
        let worker_count = options
            .connections
            .clamp(1, MAX_DOWNLOAD_CONNECTIONS)
            .min(missing.len())
            .max(1);
        let mut tasks = JoinSet::new();
        for _ in 0..worker_count {
            let worker = Worker {
                fetcher: Arc::clone(&fetcher),
                shared: Arc::clone(&shared),
                missing: Arc::clone(&missing),
                next_missing: Arc::clone(&next_missing),
                total_size,
                segment_size,
                max_retries: options.max_retries,
                retry_delay: options.retry_delay,
            };
            tasks.spawn(async move { worker.run().await });
        }
        let mut first_error = None;
        while let Some(joined) = tasks.join_next().await {
            match joined {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    shared.abort.store(true, Ordering::SeqCst);
                    first_error = Some(error);
                    tasks.abort_all();
                    break;
                }
                Err(error) if error.is_cancelled() => {}
                Err(error) => {
                    shared.abort.store(true, Ordering::SeqCst);
                    first_error = Some(ApiError::Internal(format!(
                        "download worker failed: {error}"
                    )));
                    tasks.abort_all();
                    break;
                }
            }
        }
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
        if let Some(error) = first_error {
            return Err(error);
        }
        let completed_count = shared
            .state
            .lock()
            .map(|state| state.completed.len())
            .map_err(|_| ApiError::Internal("download state lock poisoned".to_string()))?;
        if completed_count != num_segments as usize {
            return Err(ApiError::Media(format!(
                "download incomplete: {completed_count}/{num_segments} segments"
            )));
        }
        shared
            .file
            .sync_all()
            .map_err(|error| storage_error(&part_path, error))?;
        (shared.progress)(total_size, Some(total_size));
    }

    if target_path.exists() {
        return Err(ApiError::Storage(format!(
            "refusing to overwrite existing file: {}",
            target_path.display()
        )));
    }
    fs::rename(&part_path, target_path).map_err(|error| storage_error(target_path, error))?;
    let _ = fs::remove_file(partial_download_state_path(&partial_download_path(
        target_path,
    )));
    Ok(total_size)
}

fn load_or_prepare_partial(
    part_path: &Path,
    state_path: &Path,
    total_size: u64,
    segment_size: u64,
    num_segments: u32,
) -> io::Result<PartialState> {
    if let Ok(raw) = fs::read_to_string(state_path) {
        if let Ok(mut state) = serde_json::from_str::<PartialState>(&raw) {
            if state.is_compatible(total_size, segment_size)
                && fs::metadata(part_path)
                    .map(|meta| meta.len() == total_size)
                    .unwrap_or(false)
            {
                let mut seen = HashSet::new();
                state
                    .completed
                    .retain(|index| *index < num_segments && seen.insert(*index));
                state.completed.sort_unstable();
                return Ok(state);
            }
        }
    }

    if part_path.exists() {
        fs::remove_file(part_path)?;
    }
    if state_path.exists() {
        fs::remove_file(state_path)?;
    }
    let state = PartialState::fresh(total_size, segment_size);
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(true)
        .open(part_path)?;
    if total_size > 0 {
        file.set_len(total_size)?;
    }
    persist_state(state_path, &state)?;
    Ok(state)
}

struct SharedTransfer {
    file: Arc<File>,
    state_path: PathBuf,
    state: Mutex<PartialState>,
    downloaded: AtomicU64,
    abort: AtomicBool,
    progress: DownloadProgressCallback,
    last_report: Mutex<Instant>,
}

impl SharedTransfer {
    fn record_segment(&self, index: u32, bytes: u64) -> io::Result<()> {
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| io::Error::other("download state lock poisoned"))?;
            if let Err(position) = state.completed.binary_search(&index) {
                state.completed.insert(position, index);
            }
            persist_state(&self.state_path, &state)?;
        }
        let downloaded = self.downloaded.fetch_add(bytes, Ordering::SeqCst) + bytes;
        let total = self.state.lock().ok().map(|state| state.total_size);
        let should_report = self
            .last_report
            .lock()
            .map(|mut last| {
                if last.elapsed() >= PROGRESS_INTERVAL {
                    *last = Instant::now();
                    true
                } else {
                    false
                }
            })
            .unwrap_or(true);
        if should_report {
            (self.progress)(downloaded, total);
        }
        Ok(())
    }

    fn maybe_report_throttled(&self, interval: Duration, downloaded: u64, total: u64) {
        let should_report = self
            .last_report
            .lock()
            .map(|mut last| {
                if last.elapsed() >= interval {
                    *last = Instant::now();
                    true
                } else {
                    false
                }
            })
            .unwrap_or(true);
        if should_report {
            (self.progress)(downloaded, Some(total));
        }
    }
}

struct Worker {
    fetcher: Arc<dyn RangeFetcher>,
    shared: Arc<SharedTransfer>,
    missing: Arc<Vec<u32>>,
    next_missing: Arc<AtomicUsize>,
    total_size: u64,
    segment_size: u64,
    max_retries: u32,
    retry_delay: Duration,
}

impl Worker {
    async fn run(self) -> Result<(), ApiError> {
        loop {
            if self.shared.abort.load(Ordering::SeqCst) {
                return Ok(());
            }
            let position = self.next_missing.fetch_add(1, Ordering::SeqCst);
            let Some(&segment_index) = self.missing.get(position) else {
                return Ok(());
            };
            match self.download_segment(segment_index).await {
                Ok(()) => {}
                Err(error) => {
                    self.shared.abort.store(true, Ordering::SeqCst);
                    return Err(error);
                }
            }
        }
    }

    async fn download_segment(&self, segment_index: u32) -> Result<(), ApiError> {
        let Some((start, end)) = segment_bounds(segment_index, self.segment_size, self.total_size)
        else {
            return Err(ApiError::Media(format!(
                "segment {segment_index} is outside the file"
            )));
        };
        let expected = (end - start) as usize;
        let mut cursor = start;
        let mut buffer = Vec::with_capacity(expected);
        while cursor < end {
            let remaining = (end - cursor) as usize;
            let request_limit = remaining.min(MEDIA_STREAM_CHUNK_SIZE);
            let chunk = self.fetch_with_retry(cursor, request_limit).await?;
            if chunk.is_empty() {
                return Err(ApiError::Media(format!(
                    "media range at offset {cursor} returned no bytes"
                )));
            }
            let take = chunk.len().min(remaining);
            buffer.extend_from_slice(&chunk[..take]);
            cursor += take as u64;
            self.shared.maybe_report_throttled(
                PROGRESS_INTERVAL,
                self.shared.downloaded.load(Ordering::Relaxed),
                self.total_size,
            );
        }
        if buffer.len() != expected {
            return Err(ApiError::Media(format!(
                "segment {segment_index} size mismatch: expected {expected}, got {}",
                buffer.len()
            )));
        }
        write_all_at(&self.shared.file, &buffer, start)
            .map_err(|error| storage_error(Path::new("download"), error))?;
        self.shared
            .record_segment(segment_index, expected as u64)
            .map_err(|error| storage_error(&self.shared.state_path, error))
    }

    async fn fetch_with_retry(&self, offset: u64, limit: usize) -> Result<Vec<u8>, ApiError> {
        let mut attempt = 0u32;
        loop {
            match self.fetcher.fetch(offset, limit).await {
                Ok(bytes) => return Ok(bytes),
                Err(error) if attempt < self.max_retries && is_retryable_download_error(&error) => {
                    attempt += 1;
                    tokio::time::sleep(self.retry_delay * attempt).await;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

fn segment_bounds(index: u32, segment_size: u64, total_size: u64) -> Option<(u64, u64)> {
    let start = u64::from(index).checked_mul(segment_size)?;
    if start >= total_size {
        return None;
    }
    Some((start, start.saturating_add(segment_size).min(total_size)))
}

fn persist_state(path: &Path, state: &PartialState) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let bytes = serde_json::to_vec(state).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn is_retryable_download_error(error: &ApiError) -> bool {
    matches!(error, ApiError::Network(_))
}

pub(crate) fn is_file_reference_error(error: &ApiError) -> bool {
    let text = error.to_string().to_ascii_uppercase();
    text.contains("FILE_REFERENCE") || text.contains("FILE_ID_INVALID")
}

fn storage_error(path: &Path, error: io::Error) -> ApiError {
    ApiError::Storage(format!("{}: {error}", path.display()))
}

#[cfg(unix)]
fn write_all_at(file: &File, mut buffer: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !buffer.is_empty() {
        let written = file.write_at(buffer, offset)?;
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "failed to write download segment",
            ));
        }
        buffer = &buffer[written..];
        offset += written as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn write_all_at(file: &File, mut buffer: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buffer.is_empty() {
        let written = file.seek_write(buffer, offset)?;
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "failed to write download segment",
            ));
        }
        buffer = &buffer[written..];
        offset += written as u64;
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn write_all_at(_file: &File, _buffer: &[u8], _offset: u64) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "offset writes are unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct FakeFetcher {
        payload: Vec<u8>,
        requests: AtomicUsize,
        fail_at: Mutex<HashSet<u64>>,
        fail_until_attempt: AtomicUsize,
    }

    impl FakeFetcher {
        fn new(payload: Vec<u8>) -> Self {
            Self {
                payload,
                requests: AtomicUsize::new(0),
                fail_at: Mutex::new(HashSet::new()),
                fail_until_attempt: AtomicUsize::new(0),
            }
        }

        fn fail_at(&self, offset: u64) {
            self.fail_at.lock().unwrap().insert(offset);
        }
    }

    impl RangeFetcher for FakeFetcher {
        fn fetch(&self, offset: u64, limit: usize) -> SegmentFuture {
            let payload = self.payload.clone();
            let requests = self.requests.fetch_add(1, Ordering::SeqCst);
            let should_fail = self
                .fail_at
                .lock()
                .map(|offsets| offsets.contains(&offset))
                .unwrap_or(false)
                && requests < self.fail_until_attempt.load(Ordering::SeqCst);
            let bytes = if should_fail {
                Err(ApiError::Network("temporary test failure".to_string()))
            } else {
                let start = offset as usize;
                let end = (start + limit).min(payload.len());
                if start >= payload.len() {
                    Ok(Vec::new())
                } else {
                    Ok(payload[start..end].to_vec())
                }
            };
            Box::pin(async move { bytes })
        }
    }

    fn test_options() -> EngineOptions {
        EngineOptions {
            segment_size: 4096,
            connections: 3,
            max_retries: 2,
            retry_delay: Duration::from_millis(1),
            progress_interval: Duration::ZERO,
        }
    }

    #[tokio::test]
    async fn downloads_parallel_segments_with_progress_and_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let payload: Vec<u8> = (0..20_000u32).map(|value| (value % 251) as u8).collect();
        let fetcher = Arc::new(FakeFetcher::new(payload.clone()));
        let progress = Arc::new(Mutex::new(Vec::new()));
        let progress_for_cb = Arc::clone(&progress);
        let callback: DownloadProgressCallback = Arc::new(move |downloaded, total| {
            progress_for_cb.lock().unwrap().push((downloaded, total));
        });
        let target = dir.path().join("video.mp4");
        let result = download_segmented_with_options(
            &target,
            payload.len() as u64,
            fetcher.clone(),
            callback,
            test_options(),
        )
        .await
        .unwrap();
        assert_eq!(result, payload.len() as u64);
        assert_eq!(fs::read(&target).unwrap(), payload);
        assert!(!partial_download_path(&target).exists());
        assert!(!partial_download_state_path(&partial_download_path(&target)).exists());
        assert!(fetcher.requests.load(Ordering::SeqCst) >= 5);
        let progress = progress.lock().unwrap();
        assert!(progress
            .iter()
            .any(|(done, total)| *done == payload.len() as u64
                && *total == Some(payload.len() as u64)));
    }

    #[tokio::test]
    async fn resumes_only_missing_segments_after_failure() {
        let dir = tempfile::tempdir().unwrap();
        let payload: Vec<u8> = (0..16_384u32).map(|value| (value % 241) as u8).collect();
        let fetcher = Arc::new(FakeFetcher::new(payload.clone()));
        let fail_offset = 8192;
        fetcher.fail_at(fail_offset);
        fetcher.fail_until_attempt.store(3, Ordering::SeqCst);
        let callback: DownloadProgressCallback = Arc::new(|_, _| {});
        let target = dir.path().join("archive.bin");
        let options = EngineOptions {
            connections: 1,
            max_retries: 0,
            ..test_options()
        };
        let error = download_segmented_with_options(
            &target,
            payload.len() as u64,
            fetcher.clone(),
            callback.clone(),
            options,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, ApiError::Network(_)));
        let part = partial_download_path(&target);
        assert!(part.exists());
        assert!(partial_download_state_path(&part).exists());

        // Second run uses a fetcher that fails if a completed segment is refetched.
        struct GuardFetcher {
            inner: Arc<FakeFetcher>,
            completed_offsets: Vec<u64>,
        }
        impl RangeFetcher for GuardFetcher {
            fn fetch(&self, offset: u64, limit: usize) -> SegmentFuture {
                if self.completed_offsets.contains(&offset) {
                    return Box::pin(async move {
                        Err(ApiError::Internal(format!(
                            "refetched completed offset {offset}"
                        )))
                    });
                }
                self.inner.fetch(offset, limit)
            }
        }
        let resumed = download_segmented_with_options(
            &target,
            payload.len() as u64,
            Arc::new(GuardFetcher {
                inner: fetcher,
                completed_offsets: vec![0, 4096],
            }),
            callback,
            EngineOptions {
                connections: 1,
                max_retries: 0,
                ..test_options()
            },
        )
        .await
        .unwrap();
        assert_eq!(resumed, payload.len() as u64);
        assert_eq!(fs::read(&target).unwrap(), payload);
    }

    #[tokio::test]
    async fn retries_transient_segment_failures() {
        let dir = tempfile::tempdir().unwrap();
        let payload = vec![7u8; 8192];
        let fetcher = Arc::new(FakeFetcher::new(payload.clone()));
        fetcher.fail_at(0);
        fetcher.fail_until_attempt.store(1, Ordering::SeqCst);
        let target = dir.path().join("retry.bin");
        download_segmented_with_options(
            &target,
            payload.len() as u64,
            fetcher,
            Arc::new(|_, _| {}),
            EngineOptions {
                connections: 1,
                max_retries: 2,
                retry_delay: Duration::from_millis(1),
                ..test_options()
            },
        )
        .await
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), payload);
    }

    #[test]
    fn file_reference_errors_are_classified_separately() {
        assert!(is_file_reference_error(&ApiError::Media(
            "FILE_REFERENCE_EXPIRED".to_string()
        )));
        assert!(!is_file_reference_error(&ApiError::Network(
            "timeout".to_string()
        )));
    }
}
