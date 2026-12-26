//! Main-shell media wiring for [`App`]: cache lifecycle, thumbnails, viewer
//! actions, and explicit save flows.

use std::path::{Path, PathBuf};

use tgx_core::api::ApiError;
use tgx_core::model::{MediaKind, MessageId};
use tgx_store::cache::CleanupReport;

use crate::app::App;
use crate::media::{
    cache_key, decode_thumbnail_off_thread, save_existing_file, CollisionPolicy, DecodeError,
    DecodeLimits, DownloadOutcome, MediaCache, MediaCacheError, PhotoViewer, TransferError,
    ViewerItem,
};
use crate::message_list::{MediaPhase, MediaViewState};

pub const DEFAULT_MEDIA_CACHE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

impl App {
    pub fn init_media_cache(&mut self) {
        let Some(root) = self.cache_root.clone() else {
            return;
        };
        let account = self
            .active_account
            .as_ref()
            .map(|account| account.0.clone())
            .unwrap_or_else(|| "default".to_string());
        let cache = MediaCache::new(root, account, DEFAULT_MEDIA_CACHE_LIMIT);
        let _ = cache.ensure_dirs();
        self.media_cache = Some(cache);
        self.sync_media_cache_cipher();
    }

    pub fn set_media_cache_limit(&mut self, limit_bytes: u64) {
        if let Some(cache) = &mut self.media_cache {
            cache.set_limit_bytes(limit_bytes);
        }
    }

    pub fn media_cache(&self) -> Option<&MediaCache> {
        self.media_cache.as_ref()
    }

    pub fn read_cached_media(&mut self, key: &str) -> Result<Vec<u8>, MediaCacheError> {
        let cache = self
            .media_cache
            .as_mut()
            .ok_or_else(|| MediaCacheError::Io("media cache is not initialized".to_string()))?;
        cache.read_bytes(key)
    }

    pub fn cache_media_bytes(
        &mut self,
        key: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, MediaCacheError> {
        let cache = self
            .media_cache
            .as_mut()
            .ok_or_else(|| MediaCacheError::Io("media cache is not initialized".to_string()))?;
        cache.insert(key, bytes)
    }

    /// Decode a thumbnail off the state thread, cache it, and notify the
    /// message list placeholder.
    pub async fn decode_message_thumbnail(
        &mut self,
        message_id: MessageId,
        bytes: Vec<u8>,
        limits: DecodeLimits,
    ) -> Result<PathBuf, DecodeError> {
        let source_len = bytes.len() as u64;
        let thumbnail = decode_thumbnail_off_thread(bytes, limits).await?;
        let account = self
            .media_cache
            .as_ref()
            .map(|cache| cache.account_id().to_string())
            .unwrap_or_else(|| "default".to_string());
        let key = cache_key(
            &account,
            &format!("msg-{}", message_id.0),
            source_len,
            "thumb",
        );
        let payload = if thumbnail.pixels.is_empty() {
            format!(
                "{}:{}x{}",
                thumbnail.format.mime(),
                thumbnail.width,
                thumbnail.height
            )
            .into_bytes()
        } else {
            thumbnail.pixels.clone()
        };
        let path = self
            .cache_media_bytes(&key, &payload)
            .map_err(|error| DecodeError::Malformed(error.to_string()))?;
        self.main
            .chat_pane
            .media
            .on_thumbnail(message_id, path.to_string_lossy().into_owned());
        Ok(path)
    }

    pub async fn media_cache_usage(&self) -> Result<(u64, u64), ApiError> {
        let Some(store) = self.store.clone() else {
            return Ok((0, 0));
        };
        store
            .media_cache_usage()
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))
    }

    pub async fn clear_media_cache(&mut self) -> Result<CleanupReport, ApiError> {
        let root = self
            .cache_root
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("tgx-media"));
        if let Some(cache) = &mut self.media_cache {
            cache.clear();
            cache.cleanup_parts(0, std::time::SystemTime::now());
        }
        if let Some(store) = self.store.clone() {
            return store
                .clear_cache(root)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()));
        }
        Ok(CleanupReport::default())
    }

    pub async fn enforce_media_cache_limit(&mut self) -> Result<CleanupReport, ApiError> {
        let root = self
            .cache_root
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("tgx-media"));
        let limit = self
            .media_cache
            .as_ref()
            .map(|cache| cache.limit_bytes())
            .unwrap_or(DEFAULT_MEDIA_CACHE_LIMIT);
        if let Some(cache) = &mut self.media_cache {
            cache.evict_to_limit();
        }
        if let Some(store) = self.store.clone() {
            return store
                .enforce_cache_limit(root, limit)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()));
        }
        Ok(CleanupReport::default())
    }

    pub fn open_photo_viewer_for_message(&mut self, message_id: MessageId) -> bool {
        let in_active = self
            .main
            .active_messages()
            .iter()
            .any(|message| message.id == message_id);
        let messages = if in_active {
            self.main.active_messages()
        } else {
            self.main
                .shared_media
                .pages
                .tab_messages_for(message_id)
                .unwrap_or(&[])
        };
        let items: Vec<ViewerItem> = messages
            .iter()
            .filter_map(|message| {
                let media = message.media.as_ref()?;
                let state = self.main.active_media_state(message.id);
                let path =
                    state.and_then(|state| viewer_item_path(state, media.kind == MediaKind::Photo));
                Some(ViewerItem {
                    message_id: message.id,
                    media_id: media.id.clone(),
                    path,
                })
            })
            .collect();
        let index = items
            .iter()
            .position(|item| item.message_id == message_id)
            .unwrap_or(0);
        self.main.open_photo_viewer(items, index)
    }

    /// Refresh open viewer item paths after thumbnails or full downloads land.
    pub fn sync_viewer_media_paths(&mut self) {
        let paths: Vec<(MessageId, Option<String>)> = {
            let main = &self.main;
            let Some(viewer) = main.viewer.as_ref() else {
                return;
            };
            viewer
                .items
                .iter()
                .map(|item| {
                    let is_photo = main
                        .active_message(item.message_id)
                        .and_then(|message| message.media.as_ref())
                        .is_some_and(|media| media.kind == MediaKind::Photo);
                    let path = main
                        .active_media_state(item.message_id)
                        .and_then(|state| viewer_item_path(state, is_photo));
                    (item.message_id, path)
                })
                .collect()
        };
        if let Some(viewer) = self.main.viewer.as_mut() {
            for item in &mut viewer.items {
                if let Some((_, path)) = paths.iter().find(|(id, _)| *id == item.message_id) {
                    item.path = path.clone();
                }
            }
        }
    }

    pub fn viewer(&self) -> Option<&PhotoViewer> {
        self.main.viewer.as_ref()
    }

    pub fn viewer_next(&mut self) -> bool {
        self.main
            .viewer
            .as_mut()
            .is_some_and(PhotoViewer::next_item)
    }

    pub fn viewer_previous(&mut self) -> bool {
        self.main.viewer.as_mut().is_some_and(PhotoViewer::previous)
    }

    pub fn viewer_zoom_in(&mut self) -> Option<f32> {
        self.main.viewer.as_mut().map(PhotoViewer::zoom_in)
    }

    pub fn viewer_zoom_out(&mut self) -> Option<f32> {
        self.main.viewer.as_mut().map(PhotoViewer::zoom_out)
    }

    pub fn viewer_pan(&mut self, dx: f32, dy: f32) -> bool {
        let Some(viewer) = self.main.viewer.as_mut() else {
            return false;
        };
        viewer.pan_by(dx, dy);
        true
    }

    pub fn viewer_copy(&mut self) -> bool {
        let Some(viewer) = self.main.viewer.as_mut() else {
            return false;
        };
        if !viewer.is_open() {
            return false;
        }
        viewer.mark_copied();
        true
    }

    pub fn viewer_save_copy(
        &mut self,
        target_dir: &Path,
        filename: &str,
        collision: CollisionPolicy,
    ) -> Result<DownloadOutcome, TransferError> {
        let source = self
            .main
            .viewer
            .as_ref()
            .and_then(|viewer| viewer.save_path())
            .map(PathBuf::from)
            .ok_or_else(|| TransferError::Source("image is not downloaded".into()))?;
        let outcome = save_existing_file(&source, target_dir, filename, collision)?;
        if let Some(viewer) = self.main.viewer.as_mut() {
            viewer.mark_saved();
        }
        Ok(outcome)
    }

    pub fn viewer_close(&mut self) {
        self.main.close_photo_viewer();
    }

    pub fn save_downloaded_file(
        &self,
        source: &Path,
        target_dir: &Path,
        filename: &str,
        collision: CollisionPolicy,
    ) -> Result<DownloadOutcome, TransferError> {
        save_existing_file(source, target_dir, filename, collision)
    }
}

fn viewer_item_path(state: &MediaViewState, prefer_downloaded: bool) -> Option<String> {
    if prefer_downloaded {
        if let MediaPhase::Downloaded { path } = &state.phase {
            return Some(path.clone());
        }
    }
    state.thumbnail_path().map(str::to_string)
}
