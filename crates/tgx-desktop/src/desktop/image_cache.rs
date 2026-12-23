//! Off-thread image decoder and bounded LRU `iced::widget::image::Handle` cache.
//!
//! Avoids filesystem `stat` calls and synchronous JPEG/PNG/WebP decoding on the
//! iced UI thread. Missing entries enqueue background decode+resize work and
//! bump a `tokio::sync::watch` generation counter so the UI redraws as soon as
//! decoded RGBA pixels are ready.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;

use iced::advanced::graphics::core::Bytes;
use iced::widget::image::Handle;
use image::imageops::FilterType;
use tokio::sync::watch;

pub const AVATAR_MAX_DIM: u32 = 160;
pub const THUMB_MAX_DIM: u32 = 800;
pub const STICKER_MAX_DIM: u32 = 256;
pub const VIEWER_MAX_DIM: u32 = 1600;

const DEFAULT_MAX_ENTRIES: usize = 512;
const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;
const DECODE_QUEUE_CAPACITY: usize = 256;
const DECODE_WORKERS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    path: PathBuf,
    max_dim: u32,
}

enum CacheEntry {
    Pending,
    Ready { handle: Handle, byte_size: usize },
    Failed,
}

struct CacheState {
    entries: HashMap<CacheKey, CacheEntry>,
    lru: VecDeque<CacheKey>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl CacheState {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            lru: VecDeque::new(),
            total_bytes: 0,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1024),
        }
    }

    fn touch_lru(&mut self, key: &CacheKey) {
        if let Some(pos) = self.lru.iter().position(|existing| existing == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key.clone());
    }

    fn remove_entry(&mut self, key: &CacheKey) {
        if let Some(CacheEntry::Ready { byte_size, .. }) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(byte_size);
        }
        if let Some(pos) = self.lru.iter().position(|existing| existing == key) {
            self.lru.remove(pos);
        }
    }

    fn insert_ready(&mut self, key: CacheKey, handle: Handle, byte_size: usize) {
        self.remove_entry(&key);
        self.entries
            .insert(key.clone(), CacheEntry::Ready { handle, byte_size });
        self.total_bytes = self.total_bytes.saturating_add(byte_size);
        self.lru.push_back(key);
        self.evict_if_needed();
    }

    fn evict_if_needed(&mut self) {
        while self.lru.len() > self.max_entries || self.total_bytes > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some(CacheEntry::Ready { byte_size, .. }) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(byte_size);
            }
            if self.lru.len() <= 1 && self.entries.len() <= 1 {
                break;
            }
        }
    }
}

struct DecodeJob {
    key: CacheKey,
}

pub struct ImageCache {
    state: Arc<Mutex<CacheState>>,
    tx: mpsc::SyncSender<DecodeJob>,
    ready_tx: Arc<watch::Sender<u64>>,
}

impl ImageCache {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        let state = Arc::new(Mutex::new(CacheState::new(max_entries, max_bytes)));
        let (tx, rx) = mpsc::sync_channel::<DecodeJob>(DECODE_QUEUE_CAPACITY);
        let shared_rx = Arc::new(Mutex::new(rx));
        let (ready_tx, _ready_rx) = watch::channel(0u64);
        let ready_tx = Arc::new(ready_tx);

        for worker_idx in 0..DECODE_WORKERS {
            let worker_rx = Arc::clone(&shared_rx);
            let worker_state = Arc::clone(&state);
            let worker_notify = Arc::clone(&ready_tx);
            let _ = thread::Builder::new()
                .name(format!("tgx-img-dec-{worker_idx}"))
                .spawn(move || decode_worker_loop(worker_rx, worker_state, worker_notify));
        }

        Self {
            state,
            tx,
            ready_tx,
        }
    }

    /// Return a decoded handle if cached, or enqueue off-thread decoding and
    /// return `None` without touching the filesystem on the UI thread.
    pub fn get_or_queue(&self, path: &str, max_dim: u32) -> Option<Handle> {
        if path.is_empty() {
            return None;
        }
        let key = CacheKey {
            path: PathBuf::from(path),
            max_dim: max_dim.max(16),
        };
        let mut should_enqueue = false;
        let result = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            match guard.entries.get(&key) {
                Some(CacheEntry::Ready { handle, .. }) => {
                    let handle = handle.clone();
                    guard.touch_lru(&key);
                    Some(handle)
                }
                Some(CacheEntry::Pending | CacheEntry::Failed) => None,
                None => {
                    guard.entries.insert(key.clone(), CacheEntry::Pending);
                    should_enqueue = true;
                    None
                }
            }
        };
        if should_enqueue && self.tx.try_send(DecodeJob { key: key.clone() }).is_err() {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(guard.entries.get(&key), Some(CacheEntry::Pending)) {
                guard.entries.remove(&key);
            }
        }
        result
    }

    /// Remove cached entries for `path` (all target resolutions) so a newly
    /// written or refreshed file will be decoded on next render.
    pub fn invalidate_path(&self, path: &str) {
        if path.is_empty() {
            return;
        }
        let target = Path::new(path);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let matching: Vec<CacheKey> = guard
            .entries
            .keys()
            .filter(|key| key.path == target)
            .cloned()
            .collect();
        for key in matching {
            guard.remove_entry(&key);
        }
    }

    /// Remove only failed entries for `path` (preserving already-decoded
    /// handles) so repeated `PeerUpdated` events never evict cached avatars.
    pub fn invalidate_failed_path(&self, path: &str) {
        if path.is_empty() {
            return;
        }
        let target = Path::new(path);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let failed: Vec<CacheKey> = guard
            .entries
            .iter()
            .filter(|(key, entry)| key.path == target && matches!(entry, CacheEntry::Failed))
            .map(|(key, _)| key.clone())
            .collect();
        for key in failed {
            guard.remove_entry(&key);
        }
    }

    /// Clear all cached decoded handles (e.g. after clearing local media cache).
    pub fn clear(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.clear();
        guard.lru.clear();
        guard.total_bytes = 0;
    }

    /// Subscribe to notifications whenever an off-thread decode completes.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.ready_tx.subscribe()
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, usize) {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (guard.lru.len(), guard.total_bytes)
    }
}

pub fn global_image_cache() -> &'static ImageCache {
    static CACHE: OnceLock<ImageCache> = OnceLock::new();
    CACHE.get_or_init(|| ImageCache::new(DEFAULT_MAX_ENTRIES, DEFAULT_MAX_BYTES))
}

fn decode_worker_loop(
    rx: Arc<Mutex<mpsc::Receiver<DecodeJob>>>,
    state: Arc<Mutex<CacheState>>,
    notify: Arc<watch::Sender<u64>>,
) {
    loop {
        let job = {
            let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
            guard.recv()
        };
        let Ok(job) = job else {
            break;
        };
        match decode_and_scale(&job.key.path, job.key.max_dim) {
            Some((width, height, rgba)) => {
                let byte_size = rgba.len();
                let handle = Handle::from_rgba(width, height, rgba);
                let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                guard.insert_ready(job.key, handle, byte_size);
                drop(guard);
                notify.send_modify(|gen| *gen = gen.wrapping_add(1));
            }
            None => {
                let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                guard.entries.insert(job.key, CacheEntry::Failed);
            }
        }
    }
}

fn decode_and_scale(path: &Path, max_dim: u32) -> Option<(u32, u32, Bytes)> {
    let raw = std::fs::read(path).ok()?;
    if raw.is_empty() {
        return None;
    }
    let decoded = image::load_from_memory(&raw).ok()?;
    let (w, h) = (decoded.width(), decoded.height());
    if w == 0 || h == 0 {
        return None;
    }
    let scaled = if w > max_dim || h > max_dim {
        decoded.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = scaled.to_rgba8();
    let (out_w, out_h) = rgba.dimensions();
    Some((out_w, out_h, Bytes::from(rgba.into_raw())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn write_test_png(path: &Path, width: u32, height: u32) {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba([20, 140, 220, 255]));
        img.save_with_format(path, image::ImageFormat::Png).unwrap();
    }

    fn wait_ready(cache: &ImageCache, path: &str, max_dim: u32) -> Handle {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Some(handle) = cache.get_or_queue(path, max_dim) {
                return handle;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for off-thread decode of {path}");
    }

    #[test]
    fn decodes_and_downscales_off_thread_and_evicts_lru() {
        let dir = tempfile::TempDir::new().unwrap();
        let p1 = dir.path().join("big1.png");
        let p2 = dir.path().join("big2.png");
        write_test_png(&p1, 200, 100);
        write_test_png(&p2, 200, 100);

        // Max 1 entry -> second decode evicts the first.
        let cache = ImageCache::new(1, 1024 * 1024);
        let p1_str = p1.to_string_lossy().into_owned();
        let p2_str = p2.to_string_lossy().into_owned();

        // First call returns None (queued off-thread, never blocks UI).
        assert!(cache.get_or_queue(&p1_str, 64).is_none());
        let h1 = wait_ready(&cache, &p1_str, 64);
        assert_eq!(cache.stats().0, 1);
        // 200x100 downscaled to max_dim=64 -> 64x32x4 = 8192 bytes.
        assert_eq!(cache.stats().1, 64 * 32 * 4);
        // Repeat hit returns identical handle id.
        assert_eq!(cache.get_or_queue(&p1_str, 64).unwrap().id(), h1.id());

        let _h2 = wait_ready(&cache, &p2_str, 64);
        assert_eq!(cache.stats().0, 1);
    }

    #[test]
    fn invalidate_path_allows_redecode_after_file_appears() {
        let dir = tempfile::TempDir::new().unwrap();
        let p = dir.path().join("late.png");
        let p_str = p.to_string_lossy().into_owned();
        let cache = ImageCache::new(8, 1024 * 1024);
        assert!(cache.get_or_queue(&p_str, 64).is_none());
        thread::sleep(Duration::from_millis(30));
        write_test_png(&p, 32, 32);
        cache.invalidate_path(&p_str);
        let _ = wait_ready(&cache, &p_str, 64);
    }
}
