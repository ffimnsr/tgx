//! Upload pipeline with bounded chunking, progress, cancellation, and retry.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

use crate::media::transfer::{TransferError, TransferError::Cancelled};

pub const DEFAULT_UPLOAD_CHUNK: usize = 64 * 1024;

pub trait UploadSink {
    fn write_chunk(&mut self, offset: u64, chunk: &[u8]) -> Result<(), String>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeUploadSink {
    data: Vec<u8>,
    fail_at: Option<u64>,
    chunks: usize,
}

impl FakeUploadSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fail_at(mut self, offset: u64) -> Self {
        self.fail_at = Some(offset);
        self
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn chunks(&self) -> usize {
        self.chunks
    }
}

impl UploadSink for FakeUploadSink {
    fn write_chunk(&mut self, offset: u64, chunk: &[u8]) -> Result<(), String> {
        if self.fail_at.is_some_and(|limit| offset >= limit) {
            return Err("synthetic upload failure".into());
        }
        if self.data.len() as u64 != offset {
            return Err("non-contiguous upload chunk".into());
        }
        self.data.extend_from_slice(chunk);
        self.chunks += 1;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadOutcome {
    pub bytes: u64,
    pub sha256: String,
    pub chunks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadOptions {
    pub chunk_size: usize,
    pub max_attempts: u32,
}

impl Default for UploadOptions {
    fn default() -> Self {
        Self {
            chunk_size: DEFAULT_UPLOAD_CHUNK,
            max_attempts: 2,
        }
    }
}

/// Stream a local file into a sink with bounded memory and cancellation.
pub fn upload_file(
    path: &Path,
    sink: &mut impl UploadSink,
    options: UploadOptions,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<UploadOutcome, TransferError> {
    let mut file = File::open(path).map_err(|error| TransferError::Io(error.to_string()))?;
    let total = file
        .metadata()
        .map_err(|error| TransferError::Io(error.to_string()))?
        .len();
    let mut hasher = Sha256::new();
    let chunk_size = options.chunk_size.max(1);
    let mut buffer = vec![0u8; chunk_size];
    let mut offset = 0u64;
    let mut chunks = 0usize;
    on_progress(0, total);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(Cancelled);
        }
        let read = file
            .read(&mut buffer)
            .map_err(|error| TransferError::Io(error.to_string()))?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        sink.write_chunk(offset, chunk)
            .map_err(TransferError::Source)?;
        hasher.update(chunk);
        offset = offset.saturating_add(read as u64);
        chunks += 1;
        on_progress(offset, total);
    }
    Ok(UploadOutcome {
        bytes: offset,
        sha256: hex(&hasher.finalize()),
        chunks,
    })
}

/// Retry a transient upload failure up to `max_attempts`, resetting the sink
/// between attempts via the caller's closure.
pub fn upload_with_retry(
    path: &Path,
    options: UploadOptions,
    cancel: &AtomicBool,
    mut make_sink: impl FnMut() -> FakeUploadSink,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(UploadOutcome, FakeUploadSink), TransferError> {
    let attempts = options.max_attempts.max(1);
    let mut last_error = None;
    for _ in 0..attempts {
        let mut sink = make_sink();
        match upload_file(path, &mut sink, options, cancel, &mut on_progress) {
            Ok(outcome) => return Ok((outcome, sink)),
            Err(error @ TransferError::Cancelled) => return Err(error),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| TransferError::Source("upload failed".into())))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn upload_pipeline_progress_cancel_retry_and_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("upload.bin");
        let data: Vec<u8> = (0..200u16).map(|v| v as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = Vec::new();
        let mut sink = FakeUploadSink::new();
        let outcome = upload_file(
            &path,
            &mut sink,
            UploadOptions {
                chunk_size: 64,
                max_attempts: 2,
            },
            &cancel,
            |done, total| progress.push((done, total)),
        )
        .unwrap();
        assert_eq!(outcome.bytes, 200);
        assert_eq!(outcome.chunks, 4);
        assert_eq!(sink.data(), data.as_slice());
        assert!(progress.len() >= 2);

        // Retry succeeds after first sink fails.
        let attempts = std::cell::Cell::new(0);
        let (outcome, sink) = upload_with_retry(
            &path,
            UploadOptions {
                chunk_size: 64,
                max_attempts: 2,
            },
            &cancel,
            || {
                let attempt = attempts.get();
                attempts.set(attempt + 1);
                if attempt == 0 {
                    FakeUploadSink::new().fail_at(64)
                } else {
                    FakeUploadSink::new()
                }
            },
            |_, _| {},
        )
        .unwrap();
        assert_eq!(outcome.bytes, 200);
        assert_eq!(sink.data(), data.as_slice());
        assert_eq!(attempts.get(), 2);

        // Cancellation stops before writing.
        let cancel = AtomicBool::new(true);
        let error = upload_file(
            &path,
            &mut FakeUploadSink::new(),
            UploadOptions::default(),
            &cancel,
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, Cancelled);
    }
}
