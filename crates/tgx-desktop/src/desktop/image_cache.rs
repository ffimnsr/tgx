//! Off-thread image decoder and bounded LRU `iced::widget::image::Handle` cache.
//!
//! Avoids filesystem `stat` calls and synchronous JPEG/PNG/WebP decoding on the
//! iced UI thread. Missing entries enqueue background decode+resize work and
//! bump a `tokio::sync::watch` generation counter so the UI redraws as soon as
//! decoded RGBA pixels are ready.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;

use iced::advanced::graphics::core::Bytes;
use iced::widget::image::Handle;
use image::imageops::FilterType;
use tokio::sync::watch;

pub const AVATAR_MAX_DIM: u32 = 160;
pub const THUMB_MAX_DIM: u32 = 800;
pub const STICKER_MAX_DIM: u32 = 256;
pub const VIEWER_MAX_DIM: u32 = 1600;
pub const PRIORITY_VIEWER: u64 = 0;
pub const PRIORITY_CHAT_BASE: u64 = 1;
pub const PRIORITY_NORMAL: u64 = u32::MAX as u64;

const DEFAULT_MAX_ENTRIES: usize = 512;
const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;
const AVATAR_MAX_ENTRIES: usize = 1024;
const AVATAR_CACHE_MAX_BYTES: usize = 24 * 1024 * 1024;
const DECODE_QUEUE_CAPACITY: usize = 256;
const DECODE_WORKERS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    path: PathBuf,
    max_dim: u32,
}

enum CacheEntry {
    Queued,
    Decoding,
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
    priority: u64,
    order: u64,
}

struct DecodeQueueInner {
    jobs: Vec<DecodeJob>,
    next_order: u64,
    capacity: usize,
}

struct DecodeQueue {
    inner: Mutex<DecodeQueueInner>,
    ready: Condvar,
}

enum QueuePush {
    Enqueued,
    Promoted,
    Rejected,
    Evicted(CacheKey),
}

impl DecodeQueue {
    fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(DecodeQueueInner {
                jobs: Vec::new(),
                next_order: 1,
                capacity: capacity.max(1),
            }),
            ready: Condvar::new(),
        }
    }

    fn enqueue_or_promote(&self, key: CacheKey, priority: u64) -> QueuePush {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let order = inner.next_order;
        inner.next_order = inner.next_order.wrapping_add(1);
        if let Some(job) = inner.jobs.iter_mut().find(|job| job.key == key) {
            job.priority = priority;
            job.order = order;
            return QueuePush::Promoted;
        }
        if inner.jobs.len() >= inner.capacity {
            let Some(worst) = inner.jobs.iter().enumerate().max_by(|(_, a), (_, b)| {
                a.priority
                    .cmp(&b.priority)
                    .then_with(|| b.order.cmp(&a.order))
            }) else {
                return QueuePush::Rejected;
            };
            let candidate_better = priority < worst.1.priority
                || (priority == worst.1.priority && order > worst.1.order);
            if !candidate_better {
                return QueuePush::Rejected;
            }
            let worst_index = worst.0;
            let evicted = inner.jobs.swap_remove(worst_index).key;
            inner.jobs.push(DecodeJob {
                key,
                priority,
                order,
            });
            self.ready.notify_one();
            return QueuePush::Evicted(evicted);
        }
        inner.jobs.push(DecodeJob {
            key,
            priority,
            order,
        });
        self.ready.notify_one();
        QueuePush::Enqueued
    }

    fn pop(&self) -> DecodeJob {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(index) = inner
                .jobs
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    a.priority
                        .cmp(&b.priority)
                        .then_with(|| b.order.cmp(&a.order))
                })
                .map(|(index, _)| index)
            {
                return inner.jobs.remove(index);
            }
            inner = self.ready.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
    }
}

pub struct ImageCache {
    state: Arc<Mutex<CacheState>>,
    queue: Arc<DecodeQueue>,
    ready_tx: Arc<watch::Sender<u64>>,
}

impl ImageCache {
    #[cfg(test)]
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        let (ready_tx, _ready_rx) = watch::channel(0u64);
        Self::with_ready_sender(max_entries, max_bytes, Arc::new(ready_tx))
    }

    fn with_ready_sender(
        max_entries: usize,
        max_bytes: usize,
        ready_tx: Arc<watch::Sender<u64>>,
    ) -> Self {
        let state = Arc::new(Mutex::new(CacheState::new(max_entries, max_bytes)));
        let queue = Arc::new(DecodeQueue::new(DECODE_QUEUE_CAPACITY));

        for worker_idx in 0..DECODE_WORKERS {
            let worker_queue = Arc::clone(&queue);
            let worker_state = Arc::clone(&state);
            let worker_notify = Arc::clone(&ready_tx);
            let _ = thread::Builder::new()
                .name(format!("tgx-img-dec-{worker_idx}"))
                .spawn(move || decode_worker_loop(worker_queue, worker_state, worker_notify));
        }

        Self {
            state,
            queue,
            ready_tx,
        }
    }

    /// Return a decoded handle if cached, or enqueue off-thread decoding and
    /// return `None` without touching the filesystem on the UI thread.
    pub fn get_or_queue(&self, path: &str, max_dim: u32) -> Option<Handle> {
        self.get_or_queue_prioritized(path, max_dim, PRIORITY_NORMAL)
    }

    /// Queue a decode with an explicit priority. Lower values run first, so
    /// viewport-center media outranks overscan and stale scroll positions.
    pub fn get_or_queue_prioritized(
        &self,
        path: &str,
        max_dim: u32,
        priority: u64,
    ) -> Option<Handle> {
        if path.is_empty() {
            return None;
        }
        let key = CacheKey {
            path: PathBuf::from(path),
            max_dim: max_dim.max(16),
        };
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let action = match guard.entries.get(&key) {
            Some(CacheEntry::Ready { handle, .. }) => {
                let handle = handle.clone();
                guard.touch_lru(&key);
                return Some(handle);
            }
            Some(CacheEntry::Queued) => Some(()),
            Some(CacheEntry::Decoding | CacheEntry::Failed) => None,
            None => {
                guard.entries.insert(key.clone(), CacheEntry::Queued);
                Some(())
            }
        };
        action?;
        match self.queue.enqueue_or_promote(key.clone(), priority) {
            QueuePush::Enqueued | QueuePush::Promoted => {}
            QueuePush::Rejected => {
                if matches!(guard.entries.get(&key), Some(CacheEntry::Queued)) {
                    guard.entries.remove(&key);
                }
            }
            QueuePush::Evicted(evicted) => {
                if matches!(guard.entries.get(&evicted), Some(CacheEntry::Queued)) {
                    guard.entries.remove(&evicted);
                }
            }
        }
        None
    }

    pub fn is_ready(&self, path: &str, max_dim: u32) -> bool {
        if path.is_empty() {
            return false;
        }
        let key = CacheKey {
            path: PathBuf::from(path),
            max_dim: max_dim.max(16),
        };
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        matches!(guard.entries.get(&key), Some(CacheEntry::Ready { .. }))
    }

    pub fn is_failed(&self, path: &str, max_dim: u32) -> bool {
        if path.is_empty() {
            return false;
        }
        let key = CacheKey {
            path: PathBuf::from(path),
            max_dim: max_dim.max(16),
        };
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        matches!(guard.entries.get(&key), Some(CacheEntry::Failed))
    }

    pub fn get_or_queue_with_fallback_prioritized(
        &self,
        path: &str,
        max_dim: u32,
        priority: u64,
    ) -> Option<Handle> {
        if let Some(handle) = self.get_or_queue_prioritized(path, max_dim, priority) {
            return Some(handle);
        }
        self.cached_any_size(path)
    }

    fn cached_any_size(&self, path: &str) -> Option<Handle> {
        if path.is_empty() {
            return None;
        }
        let target = Path::new(path);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let best_key = guard
            .entries
            .iter()
            .filter_map(|(key, entry)| match entry {
                CacheEntry::Ready { .. } if key.path == target => Some((key.max_dim, key.clone())),
                _ => None,
            })
            .max_by_key(|(max_dim, _)| *max_dim)
            .map(|(_, key)| key)?;
        let handle = match guard.entries.get(&best_key) {
            Some(CacheEntry::Ready { handle, .. }) => handle.clone(),
            _ => return None,
        };
        guard.touch_lru(&best_key);
        Some(handle)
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

fn shared_ready_sender() -> Arc<watch::Sender<u64>> {
    static READY: OnceLock<Arc<watch::Sender<u64>>> = OnceLock::new();
    Arc::clone(READY.get_or_init(|| {
        let (tx, _rx) = watch::channel(0u64);
        Arc::new(tx)
    }))
}

/// Media thumbnails, stickers, and full-screen images. Kept separate from
/// avatars so large media inserts cannot evict chat-list avatars.
pub fn global_image_cache() -> &'static ImageCache {
    static CACHE: OnceLock<ImageCache> = OnceLock::new();
    CACHE.get_or_init(|| {
        ImageCache::with_ready_sender(
            DEFAULT_MAX_ENTRIES,
            DEFAULT_MAX_BYTES,
            shared_ready_sender(),
        )
    })
}

/// Small, stable cache dedicated to peer avatars.
pub fn avatar_image_cache() -> &'static ImageCache {
    static CACHE: OnceLock<ImageCache> = OnceLock::new();
    CACHE.get_or_init(|| {
        ImageCache::with_ready_sender(
            AVATAR_MAX_ENTRIES,
            AVATAR_CACHE_MAX_BYTES,
            shared_ready_sender(),
        )
    })
}

/// Clear both decoded image pools after local media cache invalidation.
pub fn clear_image_caches() {
    global_image_cache().clear();
    avatar_image_cache().clear();
}

fn decode_worker_loop(
    queue: Arc<DecodeQueue>,
    state: Arc<Mutex<CacheState>>,
    notify: Arc<watch::Sender<u64>>,
) {
    loop {
        let job = queue.pop();
        let should_decode = {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            match guard.entries.get(&job.key) {
                Some(CacheEntry::Queued) => {
                    guard.entries.insert(job.key.clone(), CacheEntry::Decoding);
                    true
                }
                _ => false,
            }
        };
        if !should_decode {
            continue;
        }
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

    fn queue_key(path: &str) -> CacheKey {
        CacheKey {
            path: PathBuf::from(path),
            max_dim: 64,
        }
    }

    #[test]
    fn priority_queue_runs_center_first_and_evicts_stale_work() {
        let queue = DecodeQueue::new(2);
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("stale"), 200),
            QueuePush::Enqueued
        ));
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("center"), 1),
            QueuePush::Enqueued
        ));
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("near"), 5),
            QueuePush::Evicted(evicted) if evicted == queue_key("stale")
        ));
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("center"), 1),
            QueuePush::Promoted
        ));
        assert_eq!(queue.pop().key, queue_key("center"));
        assert_eq!(queue.pop().key, queue_key("near"));
    }

    #[test]
    fn newer_center_request_wins_priority_tie() {
        let queue = DecodeQueue::new(4);
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("old-center"), 1),
            QueuePush::Enqueued
        ));
        assert!(matches!(
            queue.enqueue_or_promote(queue_key("new-center"), 1),
            QueuePush::Enqueued
        ));
        assert_eq!(queue.pop().key, queue_key("new-center"));
        assert_eq!(queue.pop().key, queue_key("old-center"));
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

    fn wait_notified(rx: &mut watch::Receiver<u64>) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while *rx.borrow_and_update() == 0 {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for decode notify"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn media_eviction_does_not_drop_cached_avatars_and_shares_notifier() {
        let dir = tempfile::TempDir::new().unwrap();
        let avatar_path = dir.path().join("avatar.png");
        let media1 = dir.path().join("media1.png");
        let media2 = dir.path().join("media2.png");
        write_test_png(&avatar_path, 64, 64);
        write_test_png(&media1, 200, 200);
        write_test_png(&media2, 200, 200);
        let avatar = avatar_path.to_string_lossy().into_owned();
        let media1 = media1.to_string_lossy().into_owned();
        let media2 = media2.to_string_lossy().into_owned();

        let (ready_tx, mut ready_rx) = watch::channel(0u64);
        let ready_tx = Arc::new(ready_tx);
        let media_cache = ImageCache::with_ready_sender(1, 1024 * 1024, Arc::clone(&ready_tx));
        let avatar_cache = ImageCache::with_ready_sender(8, 1024 * 1024, ready_tx);

        let avatar_handle = wait_ready(&avatar_cache, &avatar, 64);
        wait_notified(&mut ready_rx);
        let _m1 = wait_ready(&media_cache, &media1, 200);
        let _m2 = wait_ready(&media_cache, &media2, 200);

        let cached_avatar = avatar_cache
            .get_or_queue(&avatar, 64)
            .expect("avatar cache entry must survive media cache churn");
        assert_eq!(cached_avatar.id(), avatar_handle.id());
    }

    #[test]
    fn fallback_returns_cached_lower_resolution_while_higher_res_decodes() {
        let dir = tempfile::TempDir::new().unwrap();
        let p = dir.path().join("fallback.png");
        write_test_png(&p, 200, 100);
        let p_str = p.to_string_lossy().into_owned();
        let cache = ImageCache::new(8, 1024 * 1024);

        let small = wait_ready(&cache, &p_str, 64);
        let placeholder = cache
            .get_or_queue_with_fallback_prioritized(&p_str, 256, PRIORITY_NORMAL)
            .expect("cached lower-resolution handle");
        assert_eq!(placeholder.id(), small.id());

        let large = wait_ready(&cache, &p_str, 256);
        let resolved = cache
            .get_or_queue_with_fallback_prioritized(&p_str, 256, PRIORITY_NORMAL)
            .expect("high-resolution handle");
        assert_eq!(resolved.id(), large.id());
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
