//! Progressive chunked media stream buffer & bounded LRU range cache (TD-415).
//!
//! Reuses `media::cache` key sanitization and `media::security` contracts while
//! supporting aligned `upload.getFile` chunk prefetching, arbitrary seeking,
//! cancellation of stale in-flight ranges, and bounded in-memory chunk storage.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use iced::advanced::graphics::core::Bytes;
use tgx_core::api::raw_tl_stream::{align_stream_offset, MEDIA_STREAM_CHUNK_SIZE};
use tgx_core::model::{MessageId, PeerId};

/// Result of attempting to read a byte range from [`ProgressiveMediaBuffer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamRead {
    /// Requested bytes are already buffered and returned immediately.
    Ready(Vec<u8>),
    /// One or more aligned chunk offsets must be fetched before reading.
    NeedChunks(Vec<u64>),
    /// End of stream reached.
    Eof,
    /// Stream was cancelled by the caller.
    Cancelled,
}

/// Bounded progressive byte-range buffer for a single Telegram media item.
#[derive(Debug, Clone)]
pub struct ProgressiveMediaBuffer {
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub chunk_size: usize,
    pub total_size: Option<u64>,
    pub max_cached_chunks: usize,
    pub prefetch_chunks: usize,
    pub read_cursor: u64,
    pub cancelled: bool,
    pub eof_offset: Option<u64>,
    chunks: BTreeMap<u64, Bytes>,
    lru: VecDeque<u64>,
    in_flight: BTreeSet<u64>,
    pending_requests: BTreeSet<u64>,
    disk_backing: Option<PathBuf>,
    written_disk_chunks: BTreeSet<u64>,
}

impl ProgressiveMediaBuffer {
    pub fn new(peer_id: PeerId, message_id: MessageId, total_size: Option<u64>) -> Self {
        Self {
            peer_id,
            message_id,
            chunk_size: MEDIA_STREAM_CHUNK_SIZE,
            total_size,
            max_cached_chunks: 24, // 24 * 256 KiB = 6 MiB bounded RAM ring
            // Match tdesktop's ~1 MiB streaming read-ahead (4 * 256 KiB).
            prefetch_chunks: 4,
            read_cursor: 0,
            cancelled: false,
            eof_offset: total_size,
            chunks: BTreeMap::new(),
            lru: VecDeque::new(),
            in_flight: BTreeSet::new(),
            pending_requests: BTreeSet::new(),
            disk_backing: None,
            written_disk_chunks: BTreeSet::new(),
        }
    }

    pub fn with_chunk_size(mut self, chunk_size: usize) -> Self {
        self.chunk_size = chunk_size.max(4096);
        self
    }

    pub fn with_max_cached_chunks(mut self, max_chunks: usize) -> Self {
        self.max_cached_chunks = max_chunks.max(2);
        self
    }

    pub fn with_prefetch_chunks(mut self, prefetch_chunks: usize) -> Self {
        self.prefetch_chunks = prefetch_chunks;
        self
    }

    /// Attach a sparse local cache file (must live inside the validated media
    /// cache root) so evicted RAM chunks remain seekable locally without
    /// re-fetching over MTProto.
    pub fn with_disk_backing(mut self, path: PathBuf) -> Self {
        self.disk_backing = Some(path);
        self
    }

    pub fn disk_backing_path(&self) -> Option<&Path> {
        self.disk_backing.as_deref()
    }

    /// Cancel all pending prefetch work and prevent further reads.
    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.in_flight.clear();
        self.pending_requests.clear();
    }

    /// Seek to an arbitrary byte offset, dropping stale out-of-window
    /// in-flight markers and returning the chunk offsets to fetch immediately.
    pub fn seek(&mut self, offset: u64) -> Vec<u64> {
        if self.cancelled {
            return Vec::new();
        }
        let clamped = self.eof_offset.map_or(offset, |eof| offset.min(eof));
        self.read_cursor = clamped;
        let base = align_stream_offset(clamped, self.chunk_size);
        let window_end = base.saturating_add(
            (self.chunk_size as u64).saturating_mul((self.prefetch_chunks + 2) as u64),
        );
        self.in_flight
            .retain(|&off| off >= base && off < window_end);
        self.pending_requests
            .retain(|&off| off >= base && off < window_end);
        let missing = self.missing_chunks_for_window(base);
        self.pending_requests.extend(missing.iter().copied());
        missing
    }

    /// Insert a downloaded chunk into the progressive buffer (and optional
    /// sparse cache file) and mark it no longer in-flight.
    pub fn ingest_chunk(
        &mut self,
        offset: u64,
        bytes: Vec<u8>,
        total_size: Option<u64>,
        eof: bool,
    ) {
        if let Some((path, aligned, payload)) =
            self.ingest_chunk_deferred_disk(offset, bytes, total_size, eof)
        {
            if write_sparse_chunk(&path, aligned, &payload).is_ok() {
                self.mark_disk_chunk_written(aligned);
            }
        }
    }

    /// Insert a downloaded chunk into RAM without performing synchronous disk
    /// I/O. Returns `(path, aligned_offset, bytes)` when a background disk
    /// writer should persist the sparse chunk off-thread.
    pub fn ingest_chunk_deferred_disk(
        &mut self,
        offset: u64,
        bytes: Vec<u8>,
        total_size: Option<u64>,
        eof: bool,
    ) -> Option<(PathBuf, u64, Bytes)> {
        if self.cancelled {
            return None;
        }
        let aligned = align_stream_offset(offset, self.chunk_size);
        self.in_flight.remove(&aligned);
        self.pending_requests.remove(&aligned);
        if let Some(total) = total_size {
            self.total_size = Some(total);
            self.eof_offset = Some(total);
        }
        if eof {
            let end = aligned.saturating_add(bytes.len() as u64);
            let eof = self.eof_offset.map_or(end, |prev| prev.min(end));
            self.eof_offset = Some(eof);
            // One fewer byte than requested means this is the final chunk; use
            // it to learn the total when metadata omitted the document size.
            if self.total_size.is_none() {
                self.total_size = Some(eof);
            }
        }
        let payload = Bytes::from(bytes);
        let disk_job = self
            .disk_backing
            .as_ref()
            .map(|path| (path.clone(), aligned, payload.clone()));
        self.chunks.insert(aligned, payload);
        self.touch_lru(aligned);
        self.evict_if_needed();
        disk_job
    }

    /// Record that a chunk previously queued via [`Self::ingest_chunk_deferred_disk`]
    /// has been persisted to `disk_backing`.
    pub fn mark_disk_chunk_written(&mut self, aligned: u64) {
        if !self.cancelled {
            self.written_disk_chunks.insert(aligned);
        }
    }

    /// Read up to `len` bytes starting at `offset` (or return missing aligned
    /// chunk offsets that should be requested from the runtime).
    pub fn read_at(&mut self, offset: u64, len: usize) -> StreamRead {
        if self.cancelled {
            return StreamRead::Cancelled;
        }
        if len == 0 {
            return StreamRead::Ready(Vec::new());
        }
        if let Some(eof) = self.eof_offset {
            if offset >= eof {
                return StreamRead::Eof;
            }
        }
        let aligned = align_stream_offset(offset, self.chunk_size);
        if let Some(chunk) = self.get_or_reload_chunk(aligned) {
            let within = (offset - aligned) as usize;
            if within >= chunk.len() {
                return StreamRead::Eof;
            }
            let avail = chunk.len() - within;
            let take = avail.min(len);
            let data = chunk[within..within + take].to_vec();
            self.read_cursor = offset.saturating_add(take as u64);
            return StreamRead::Ready(data);
        }
        // Re-anchor prefetching on the reader-demanded range so random HTTP
        // range requests (demuxer seeks, trailing metadata) fetch nearby chunks.
        self.read_cursor = offset;
        let missing = self.missing_chunks_for_window(aligned);
        self.pending_requests.extend(missing.iter().copied());
        StreamRead::NeedChunks(missing)
    }

    /// Drain reader-demanded and lookahead chunks that still need fetching,
    /// marking each returned offset in flight exactly once.
    pub fn take_fetch_requests(&mut self) -> Vec<u64> {
        if self.cancelled {
            return Vec::new();
        }
        let base = align_stream_offset(self.read_cursor, self.chunk_size);
        let prefetch = self.missing_chunks_for_window(base);
        let pending: Vec<u64> = self.pending_requests.iter().copied().collect();
        self.pending_requests.clear();
        let mut offsets = Vec::new();
        for off in pending.into_iter().chain(prefetch) {
            if self.chunks.contains_key(&off) || self.written_disk_chunks.contains(&off) {
                continue;
            }
            if self.in_flight.insert(off) {
                offsets.push(off);
            }
        }
        offsets.sort_unstable();
        offsets.dedup();
        offsets
    }

    /// Return aligned chunk offsets ahead of the current `read_cursor` that
    /// should be prefetched in the background.
    pub fn prefetch_offsets(&mut self) -> Vec<u64> {
        if self.cancelled {
            return Vec::new();
        }
        let base = align_stream_offset(self.read_cursor, self.chunk_size);
        self.missing_chunks_for_window(base)
    }

    /// Mark an aligned offset as actively requested so duplicate commands are
    /// not emitted while it is in flight.
    pub fn mark_in_flight(&mut self, offset: u64) {
        if !self.cancelled {
            self.in_flight.insert(offset);
        }
    }

    /// Fraction of known total bytes currently buffered (`0.0..=1.0`).
    pub fn buffered_ratio(&self) -> f32 {
        let Some(total) = self.total_size.filter(|&t| t > 0) else {
            return if self.chunks.is_empty() { 0.0 } else { 0.25 };
        };
        let buffered_bytes: u64 = self
            .chunks
            .values()
            .map(|c| c.len() as u64)
            .sum::<u64>()
            .max(self.written_disk_chunks.len() as u64 * self.chunk_size as u64);
        (buffered_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32
    }

    /// True when every chunk from `0` through `total_size` has been persisted
    /// to `disk_backing`.
    pub fn is_fully_buffered(&self) -> bool {
        let Some(total) = self.total_size.filter(|&t| t > 0) else {
            return false;
        };
        let needed = total.div_ceil(self.chunk_size as u64);
        (0..needed).all(|idx| {
            let off = idx * self.chunk_size as u64;
            self.chunks.contains_key(&off) || self.written_disk_chunks.contains(&off)
        })
    }

    fn missing_chunks_for_window(&mut self, base: u64) -> Vec<u64> {
        let mut missing = Vec::new();
        for step in 0..=self.prefetch_chunks {
            let off = base.saturating_add((step * self.chunk_size) as u64);
            if let Some(eof) = self.eof_offset {
                if off >= eof {
                    break;
                }
            }
            if !self.chunks.contains_key(&off)
                && !self.written_disk_chunks.contains(&off)
                && !self.in_flight.contains(&off)
            {
                missing.push(off);
            }
        }
        missing
    }

    fn get_or_reload_chunk(&mut self, aligned: u64) -> Option<Bytes> {
        if let Some(bytes) = self.chunks.get(&aligned).cloned() {
            self.touch_lru(aligned);
            return Some(bytes);
        }
        if self.written_disk_chunks.contains(&aligned) {
            if let Some(path) = &self.disk_backing {
                if let Ok(bytes) = read_sparse_chunk(path, aligned, self.chunk_size) {
                    let payload = Bytes::from(bytes);
                    self.chunks.insert(aligned, payload.clone());
                    self.touch_lru(aligned);
                    self.evict_if_needed();
                    return Some(payload);
                }
            }
        }
        None
    }

    fn touch_lru(&mut self, offset: u64) {
        if let Some(pos) = self.lru.iter().position(|&x| x == offset) {
            self.lru.remove(pos);
        }
        self.lru.push_back(offset);
    }

    fn evict_if_needed(&mut self) {
        while self.chunks.len() > self.max_cached_chunks {
            if let Some(oldest) = self.lru.pop_front() {
                self.chunks.remove(&oldest);
            } else {
                break;
            }
        }
    }
}

pub(crate) fn write_sparse_chunk(path: &Path, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(bytes)?;
    Ok(())
}

fn read_sparse_chunk(path: &Path, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    let n = file.read(&mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_fetch_requests_slides_window_as_reader_advances() {
        let chunk = 4096usize;
        let total = (chunk * 8) as u64;
        let mut buf = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk);
        assert_eq!(
            buf.take_fetch_requests(),
            vec![
                0,
                chunk as u64,
                (chunk * 2) as u64,
                (chunk * 3) as u64,
                (chunk * 4) as u64
            ]
        );
        for index in 0..3 {
            buf.ingest_chunk(
                (index * chunk) as u64,
                vec![index as u8; chunk],
                Some(total),
                false,
            );
        }
        let StreamRead::Ready(_) = buf.read_at((chunk * 2) as u64, 4) else {
            panic!("expected cached chunk");
        };
        // Reader advanced to chunk 2: chunks 3..4 are still in flight and the
        // window now reaches chunks 5..6.
        assert_eq!(
            buf.take_fetch_requests(),
            vec![(chunk * 5) as u64, (chunk * 6) as u64]
        );
    }

    #[test]
    fn prefetch_window_is_configurable_for_streaming_read_ahead() {
        let chunk = 4096usize;
        let total = (chunk * 32) as u64;
        let mut buf = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk)
            .with_prefetch_chunks(3);
        assert_eq!(buf.take_fetch_requests().len(), 4);
        let StreamRead::NeedChunks(needed) = buf.read_at((chunk * 8) as u64, 4) else {
            panic!("expected NeedChunks");
        };
        assert_eq!(needed.len(), 4);
        assert_eq!(needed[0], (chunk * 8) as u64);
        assert_eq!(needed[3], (chunk * 11) as u64);
    }

    #[test]
    fn seek_drops_stale_pending_requests_outside_new_window() {
        let chunk = 4096usize;
        let total = (chunk * 10) as u64;
        let mut buf = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk);
        let StreamRead::NeedChunks(needed) = buf.read_at(chunk as u64, 4) else {
            panic!("expected NeedChunks");
        };
        assert_eq!(
            needed,
            vec![
                chunk as u64,
                (chunk * 2) as u64,
                (chunk * 3) as u64,
                (chunk * 4) as u64,
                (chunk * 5) as u64
            ]
        );
        let seek_needed = buf.seek((chunk * 8) as u64);
        assert_eq!(seek_needed, vec![(chunk * 8) as u64, (chunk * 9) as u64]);
        assert_eq!(
            buf.take_fetch_requests(),
            vec![(chunk * 8) as u64, (chunk * 9) as u64]
        );
    }

    #[test]
    fn eof_chunk_infers_total_size_when_metadata_is_missing() {
        let chunk = 4096usize;
        let mut buf =
            ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), None).with_chunk_size(chunk);
        buf.ingest_chunk(0, vec![1u8; chunk], None, false);
        buf.ingest_chunk(chunk as u64, vec![2u8; 100], None, true);
        let expected = (chunk + 100) as u64;
        assert_eq!(buf.total_size, Some(expected));
        assert_eq!(buf.eof_offset, Some(expected));
        assert!(buf.is_fully_buffered());
    }

    #[test]
    fn progressive_buffer_reads_prefetches_seeks_and_evicts_cleanly() {
        let dir = tempfile::TempDir::new().unwrap();
        let backing = dir.path().join("stream.bin");
        let chunk = 4096usize;
        let total = (chunk * 6) as u64;
        let mut buf = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk)
            .with_max_cached_chunks(2)
            .with_disk_backing(backing);

        // Initial read requests chunk 0 + prefetch lookahead chunks.
        let StreamRead::NeedChunks(needed) = buf.read_at(0, 128) else {
            panic!("expected NeedChunks");
        };
        assert_eq!(needed[0], 0);
        for &off in &needed {
            buf.mark_in_flight(off);
        }

        // Ingest chunk 0, 1, 2 -> chunk 0 evicted from RAM but preserved on disk.
        buf.ingest_chunk(0, vec![0xAA; chunk], Some(total), false);
        buf.ingest_chunk(chunk as u64, vec![0xBB; chunk], Some(total), false);
        buf.ingest_chunk((chunk * 2) as u64, vec![0xCC; chunk], Some(total), false);

        // Reading chunk 0 reloads seamlessly from sparse disk cache!
        assert_eq!(buf.read_at(16, 4), StreamRead::Ready(vec![0xAA; 4]));

        // Seek to final chunk -> stale in-flight markers are dropped and only
        // the missing chunk 5 is requested.
        let seek_needed = buf.seek((chunk * 5) as u64 + 10);
        assert_eq!(seek_needed, vec![(chunk * 5) as u64]);
        buf.ingest_chunk((chunk * 3) as u64, vec![0xDD; chunk], Some(total), false);
        buf.ingest_chunk((chunk * 4) as u64, vec![0xEE; chunk], Some(total), false);
        buf.ingest_chunk((chunk * 5) as u64, vec![0xFF; chunk], Some(total), true);
        assert!(buf.is_fully_buffered());
        assert_eq!(buf.buffered_ratio(), 1.0);
        assert_eq!(
            buf.read_at((chunk * 5) as u64, 4),
            StreamRead::Ready(vec![0xFF; 4])
        );
        assert_eq!(buf.read_at(total, 4), StreamRead::Eof);

        buf.cancel();
        assert_eq!(buf.read_at(0, 4), StreamRead::Cancelled);
    }
}
