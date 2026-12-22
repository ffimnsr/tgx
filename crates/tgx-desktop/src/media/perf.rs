//! Large-file transfer performance helpers: progress coalescing and bounded
//! memory synthetic fixture.

use crate::media::transfer::ChunkSource;

/// Coalesce progress updates to at most one per `min_delta` bytes or interval.
#[derive(Debug, Clone)]
pub struct ProgressCoalescer {
    last_emitted: u64,
    min_delta: u64,
    updates: u64,
}

impl ProgressCoalescer {
    pub fn new(min_delta: u64) -> Self {
        Self {
            last_emitted: 0,
            min_delta: min_delta.max(1),
            updates: 0,
        }
    }

    pub fn should_emit(&mut self, bytes: u64, total: Option<u64>, finished: bool) -> bool {
        let reached_total = total.is_some_and(|total| bytes >= total);
        if finished || reached_total || bytes.saturating_sub(self.last_emitted) >= self.min_delta {
            self.last_emitted = bytes;
            self.updates += 1;
            true
        } else {
            false
        }
    }

    pub fn updates(&self) -> u64 {
        self.updates
    }
}

/// Deterministic large-file fixture using a streaming synthetic source so the
/// test never allocates the whole payload in memory.
pub struct StreamingFixtureSource {
    total: u64,
    chunk_size: usize,
}

impl StreamingFixtureSource {
    pub fn new(total: u64, chunk_size: usize) -> Self {
        Self {
            total,
            chunk_size: chunk_size.max(1),
        }
    }
}

impl ChunkSource for StreamingFixtureSource {
    fn total_size(&self) -> Option<u64> {
        Some(self.total)
    }

    fn read_chunk(&mut self, offset: u64, max_len: usize) -> Result<Option<Vec<u8>>, String> {
        if offset >= self.total {
            return Ok(None);
        }
        let remaining = (self.total - offset) as usize;
        let len = remaining.min(self.chunk_size).min(max_len);
        // Deterministic byte pattern without holding the full file.
        let byte = (offset % 251) as u8;
        Ok(Some(vec![byte; len]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::transfer::{download_to, CollisionPolicy, DownloadOptions, FakeChunkSource};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn large_file_download_progress_is_coalesced_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut coalescer = ProgressCoalescer::new(256 * 1024);
        let mut emitted = 0u64;
        let outcome = download_to(
            dir.path(),
            "large.bin",
            &mut StreamingFixtureSource::new(8 * 1024 * 1024, 32 * 1024),
            &DownloadOptions {
                expected_size: Some(8 * 1024 * 1024),
                collision: CollisionPolicy::Overwrite,
                max_chunk_bytes: 64 * 1024,
            },
            &cancel,
            |done, total| {
                if coalescer.should_emit(done, total, total == Some(done)) {
                    emitted += 1;
                }
            },
        )
        .unwrap();
        assert_eq!(outcome.bytes, 8 * 1024 * 1024);
        assert_eq!(outcome.path.metadata().unwrap().len(), 8 * 1024 * 1024);
        assert!(emitted <= 40);
        assert!(emitted >= 2);
        // Fake chunk source keeps only one chunk live; coalescer is bounded.
        let mut source = FakeChunkSource::new(vec![0u8; 1024], 64);
        assert_eq!(source.read_chunk(0, 64).unwrap().unwrap().len(), 64);
    }
}
