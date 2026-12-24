//! Desktop download manager state: queue ordering, pause/resume/retry,
//! cancellation, per-item destination changes, and SQLite record mapping.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tgx_core::api::RequestId;
use tgx_core::filename::{
    choose_suffix_output_path, mime_to_ext, partial_download_path, partial_download_state_path,
    safe_output_path, sanitize_filename,
};
use tgx_core::model::{Media, MediaKind, MessageId, PeerId};
use tgx_store::state::DownloadRecord;

pub type DownloadId = u64;

/// Maximum simultaneously running downloads per manager. Each active download
/// fans out into parallel Telegram range connections internally.
pub const MAX_ACTIVE_DOWNLOADS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Stopping,
    Paused,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading | Self::Stopping => "downloading",
            Self::Paused => "paused",
            Self::Completed => "done",
            Self::Failed => "failed",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Downloading | Self::Stopping)
    }

    fn from_store(value: &str) -> Self {
        match value {
            "done" => Self::Completed,
            "failed" => Self::Failed,
            "paused" => Self::Paused,
            "queued" | "downloading" | "stopping" => Self::Paused,
            _ => Self::Paused,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadItem {
    pub id: DownloadId,
    pub store_id: Option<i64>,
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub file_name: String,
    pub target_path: PathBuf,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub status: DownloadStatus,
    pub error: Option<String>,
    pub priority: i64,
    pub request_id: Option<RequestId>,
    pub speed_bytes_per_sec: f64,
    pub pending_location_dir: Option<PathBuf>,
    last_sample_at: Option<Instant>,
    last_sample_bytes: u64,
}

impl DownloadItem {
    pub fn progress(&self) -> Option<f32> {
        let total = self.total_bytes?;
        if total == 0 {
            return Some(1.0);
        }
        Some((self.downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0))
    }

    pub fn target_dir(&self) -> Option<&Path> {
        self.target_path.parent()
    }

    pub fn retryable(&self) -> bool {
        matches!(self.status, DownloadStatus::Paused | DownloadStatus::Failed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnqueueOutcome {
    Created(DownloadId),
    Existing(DownloadId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseOutcome {
    None,
    Paused(DownloadId),
    CancelRequest(DownloadId, RequestId),
}

#[derive(Debug, Clone)]
pub struct RemoveOutcome {
    pub item: DownloadItem,
    pub cancel_request: Option<RequestId>,
    pub cleanup_partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeLocationOutcome {
    Changed(DownloadId),
    /// Active transfer was asked to stop; destination moves after the runtime
    /// acknowledges cancellation.
    Deferred {
        id: DownloadId,
        cancel_request: Option<RequestId>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DownloadManager {
    items: Vec<DownloadItem>,
    next_id: DownloadId,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }

    pub fn items(&self) -> &[DownloadItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, id: DownloadId) -> Option<&DownloadItem> {
        self.items.iter().find(|item| item.id == id)
    }

    fn get_mut(&mut self, id: DownloadId) -> Option<&mut DownloadItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    pub fn active_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status.is_active())
            .count()
    }

    pub fn queued_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == DownloadStatus::Queued)
            .count()
    }

    pub fn completed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == DownloadStatus::Completed)
            .count()
    }

    pub fn paused_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == DownloadStatus::Paused)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == DownloadStatus::Failed)
            .count()
    }

    pub fn in_progress_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    DownloadStatus::Downloading
                        | DownloadStatus::Stopping
                        | DownloadStatus::Queued
                        | DownloadStatus::Paused
                )
            })
            .count()
    }

    pub fn total_speed_bytes_per_sec(&self) -> f64 {
        self.items
            .iter()
            .filter(|item| item.status == DownloadStatus::Downloading)
            .map(|item| item.speed_bytes_per_sec.max(0.0))
            .sum()
    }

    pub fn has_active(&self) -> bool {
        self.active_count() > 0
    }

    /// Load persisted records, ordered by priority. Interrupted transfers become
    /// paused so the user explicitly resumes them.
    pub fn load_records(&mut self, mut records: Vec<DownloadRecord>) {
        records.sort_by_key(|record| (record.priority, record.id.unwrap_or(i64::MAX)));
        self.items.clear();
        self.next_id = 1;
        for record in records {
            if record.status == "cancelled" {
                continue;
            }
            let Ok(message_id) = i32::try_from(record.message_id) else {
                continue;
            };
            let peer_id = PeerId(record.peer_id);
            let message_id = MessageId(message_id);
            if self
                .items
                .iter()
                .any(|existing| existing.peer_id == peer_id && existing.message_id == message_id)
            {
                continue;
            }
            let mut status = DownloadStatus::from_store(&record.status);
            let target_path = PathBuf::from(&record.target_path);
            let total = (record.total_bytes > 0).then_some(record.total_bytes as u64);
            let mut error = record.error.clone();
            if status == DownloadStatus::Completed && !target_path.exists() {
                status = DownloadStatus::Failed;
                error = Some("saved file is no longer available".to_string());
            }
            let file_name = if record.file_name.trim().is_empty() {
                target_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| "download".to_string())
            } else {
                record.file_name.clone()
            };
            let id = self.allocate_id();
            let downloaded = if status == DownloadStatus::Completed {
                total.unwrap_or(record.downloaded_bytes.max(0) as u64)
            } else {
                record.downloaded_bytes.max(0) as u64
            };
            self.items.push(DownloadItem {
                id,
                store_id: record.id,
                peer_id,
                message_id,
                file_name,
                target_path,
                total_bytes: total,
                downloaded_bytes: downloaded,
                status,
                error,
                priority: record.priority,
                request_id: None,
                speed_bytes_per_sec: 0.0,
                pending_location_dir: None,
                last_sample_at: None,
                last_sample_bytes: 0,
            });
        }
        self.renumber_priorities();
    }

    /// Queue a message attachment for download. Reuses an existing item for the
    /// same message unless the previous completed file was removed.
    pub fn enqueue(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        media: Option<&Media>,
        target_dir: &Path,
    ) -> Result<EnqueueOutcome, String> {
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| item.peer_id == peer_id && item.message_id == message_id)
        {
            match existing.status {
                DownloadStatus::Completed => {
                    if existing.target_path.exists() {
                        return Ok(EnqueueOutcome::Existing(existing.id));
                    }
                    existing.status = DownloadStatus::Queued;
                    existing.downloaded_bytes = 0;
                    existing.error = None;
                    existing.request_id = None;
                    existing.pending_location_dir = None;
                    existing.total_bytes = media.and_then(|value| value.size);
                    return Ok(EnqueueOutcome::Existing(existing.id));
                }
                DownloadStatus::Paused | DownloadStatus::Failed => {
                    existing.status = DownloadStatus::Queued;
                    existing.error = None;
                    existing.request_id = None;
                    existing.speed_bytes_per_sec = 0.0;
                    existing.pending_location_dir = None;
                    if existing.total_bytes.is_none() {
                        existing.total_bytes = media.and_then(|value| value.size);
                    }
                    return Ok(EnqueueOutcome::Existing(existing.id));
                }
                DownloadStatus::Queued | DownloadStatus::Downloading | DownloadStatus::Stopping => {
                    return Ok(EnqueueOutcome::Existing(existing.id));
                }
            }
        }

        let file_name = download_file_name(media, peer_id, message_id);
        let target_path = resolve_download_target(target_dir, &file_name)?;
        let id = self.allocate_id();
        let priority = self
            .items
            .iter()
            .map(|item| item.priority)
            .max()
            .map_or(0, |value| value.saturating_add(1));
        self.items.push(DownloadItem {
            id,
            store_id: None,
            peer_id,
            message_id,
            file_name,
            target_path,
            total_bytes: media.and_then(|value| value.size),
            downloaded_bytes: 0,
            status: DownloadStatus::Queued,
            error: None,
            priority,
            request_id: None,
            speed_bytes_per_sec: 0.0,
            pending_location_dir: None,
            last_sample_at: None,
            last_sample_bytes: 0,
        });
        Ok(EnqueueOutcome::Created(id))
    }

    fn allocate_id(&mut self) -> DownloadId {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Next queued item that may start without exceeding the active cap.
    pub fn next_queued(&self) -> Option<DownloadId> {
        if self.active_count() >= MAX_ACTIVE_DOWNLOADS {
            return None;
        }
        self.items
            .iter()
            .find(|item| item.status == DownloadStatus::Queued)
            .map(|item| item.id)
    }

    pub fn note_started(&mut self, id: DownloadId, request_id: RequestId) -> bool {
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        if item.status != DownloadStatus::Queued {
            return false;
        }
        item.status = DownloadStatus::Downloading;
        item.request_id = Some(request_id);
        item.error = None;
        item.speed_bytes_per_sec = 0.0;
        item.last_sample_at = None;
        item.last_sample_bytes = item.downloaded_bytes;
        true
    }

    pub fn note_start_failed(&mut self, id: DownloadId, error: String) -> bool {
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        if item.status != DownloadStatus::Downloading {
            return false;
        }
        item.status = DownloadStatus::Failed;
        item.request_id = None;
        item.error = Some(error);
        item.speed_bytes_per_sec = 0.0;
        true
    }

    pub fn on_progress(
        &mut self,
        request_id: RequestId,
        downloaded: u64,
        total: Option<u64>,
    ) -> Option<DownloadId> {
        let item = self.items.iter_mut().find(|item| {
            item.request_id == Some(request_id) && item.status == DownloadStatus::Downloading
        })?;
        let now = Instant::now();
        if let Some(previous_at) = item.last_sample_at {
            let elapsed = now.duration_since(previous_at).as_secs_f64();
            if elapsed >= 0.1 {
                let delta = downloaded.saturating_sub(item.last_sample_bytes) as f64;
                let sample = delta / elapsed;
                item.speed_bytes_per_sec = if item.speed_bytes_per_sec <= 0.0 {
                    sample
                } else {
                    item.speed_bytes_per_sec * 0.6 + sample * 0.4
                };
                item.last_sample_at = Some(now);
                item.last_sample_bytes = downloaded;
            }
        } else {
            item.last_sample_at = Some(now);
            item.last_sample_bytes = downloaded;
        }
        item.downloaded_bytes = downloaded;
        if total.is_some() {
            item.total_bytes = total;
        }
        Some(item.id)
    }

    pub fn on_finished(
        &mut self,
        request_id: RequestId,
        path: Option<String>,
    ) -> Option<DownloadId> {
        let item = self.items.iter_mut().find(|item| {
            item.request_id == Some(request_id)
                && matches!(
                    item.status,
                    DownloadStatus::Downloading | DownloadStatus::Stopping
                )
        })?;
        item.request_id = None;
        item.speed_bytes_per_sec = 0.0;
        item.last_sample_at = None;
        let pending_dir = item.pending_location_dir.take();
        match path {
            Some(path) => {
                let mut final_path = PathBuf::from(path);
                if let Some(new_dir) = pending_dir {
                    let file_name = path_file_name(&final_path, &item.file_name);
                    if let Ok(new_target) = resolve_download_target(&new_dir, &file_name) {
                        if new_target != final_path
                            && final_path.exists()
                            && move_file(&final_path, &new_target).is_ok()
                        {
                            final_path = new_target;
                        }
                    }
                }
                if let Ok(metadata) = fs::metadata(&final_path) {
                    if item.total_bytes.is_none() {
                        item.total_bytes = Some(metadata.len());
                    }
                    item.downloaded_bytes = item.total_bytes.unwrap_or(metadata.len());
                } else {
                    item.downloaded_bytes = item.total_bytes.unwrap_or(item.downloaded_bytes);
                }
                item.target_path = final_path;
                item.status = DownloadStatus::Completed;
                item.error = None;
            }
            None => {
                item.status = DownloadStatus::Failed;
                item.error = Some("download finished without a saved path".to_string());
            }
        }
        Some(item.id)
    }

    pub fn on_error(&mut self, request_id: RequestId, error: String) -> Option<DownloadId> {
        let item = self.items.iter_mut().find(|item| {
            item.request_id == Some(request_id) && item.status == DownloadStatus::Downloading
        })?;
        item.request_id = None;
        item.status = DownloadStatus::Failed;
        item.error = Some(error);
        item.speed_bytes_per_sec = 0.0;
        item.last_sample_at = None;
        Some(item.id)
    }

    pub fn on_stopped(&mut self, request_id: RequestId) -> Option<DownloadId> {
        let item = self.items.iter_mut().find(|item| {
            item.request_id == Some(request_id) && item.status == DownloadStatus::Stopping
        })?;
        item.request_id = None;
        item.status = DownloadStatus::Paused;
        item.speed_bytes_per_sec = 0.0;
        item.last_sample_at = None;
        Some(item.id)
    }

    pub fn request_pause(&mut self, id: DownloadId) -> PauseOutcome {
        let Some(item) = self.get_mut(id) else {
            return PauseOutcome::None;
        };
        match item.status {
            DownloadStatus::Queued => {
                item.status = DownloadStatus::Paused;
                PauseOutcome::Paused(id)
            }
            DownloadStatus::Downloading => match item.request_id {
                Some(request_id) => {
                    item.status = DownloadStatus::Stopping;
                    item.speed_bytes_per_sec = 0.0;
                    PauseOutcome::CancelRequest(id, request_id)
                }
                None => {
                    item.status = DownloadStatus::Paused;
                    PauseOutcome::Paused(id)
                }
            },
            DownloadStatus::Stopping
            | DownloadStatus::Paused
            | DownloadStatus::Completed
            | DownloadStatus::Failed => PauseOutcome::None,
        }
    }

    /// Start, resume, or retry an item by moving it back into the queue.
    pub fn request_start(&mut self, id: DownloadId) -> bool {
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        if !matches!(item.status, DownloadStatus::Paused | DownloadStatus::Failed) {
            return false;
        }
        item.status = DownloadStatus::Queued;
        item.error = None;
        item.request_id = None;
        item.speed_bytes_per_sec = 0.0;
        item.last_sample_at = None;
        item.pending_location_dir = None;
        true
    }

    pub fn request_remove(&mut self, id: DownloadId) -> Option<RemoveOutcome> {
        let position = self.items.iter().position(|item| item.id == id)?;
        let item = self.items.remove(position);
        let cancel_request = if item.status.is_active() {
            item.request_id
        } else {
            None
        };
        let cleanup_partial = item.status != DownloadStatus::Completed;
        self.renumber_priorities();
        Some(RemoveOutcome {
            item,
            cancel_request,
            cleanup_partial,
        })
    }

    /// Pause every queued or actively downloading item.
    pub fn pause_all(&mut self) -> Vec<PauseOutcome> {
        let ids: Vec<DownloadId> = self
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading
                )
            })
            .map(|item| item.id)
            .collect();
        ids.into_iter()
            .filter_map(|id| match self.request_pause(id) {
                PauseOutcome::None => None,
                outcome => Some(outcome),
            })
            .collect()
    }

    /// Move every paused or failed item back into the queue.
    pub fn resume_all(&mut self) -> Vec<DownloadId> {
        let ids: Vec<DownloadId> = self
            .items
            .iter()
            .filter(|item| item.retryable())
            .map(|item| item.id)
            .collect();
        let mut resumed = Vec::new();
        for id in ids {
            if self.request_start(id) {
                resumed.push(id);
            }
        }
        resumed
    }

    /// Remove all completed items from the manager while leaving saved files on disk.
    pub fn clear_completed(&mut self) -> Vec<RemoveOutcome> {
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.items.len());
        for item in self.items.drain(..) {
            if item.status == DownloadStatus::Completed {
                removed.push(RemoveOutcome {
                    item,
                    cancel_request: None,
                    cleanup_partial: false,
                });
            } else {
                kept.push(item);
            }
        }
        self.items = kept;
        if !removed.is_empty() {
            self.renumber_priorities();
        }
        removed
    }

    pub fn move_up(&mut self, id: DownloadId) -> bool {
        let Some(position) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        if position == 0 {
            return false;
        }
        self.items.swap(position - 1, position);
        self.renumber_priorities();
        true
    }

    pub fn move_down(&mut self, id: DownloadId) -> bool {
        let Some(position) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        if position + 1 >= self.items.len() {
            return false;
        }
        self.items.swap(position, position + 1);
        self.renumber_priorities();
        true
    }

    /// Change the destination directory for one item. Completed files are moved
    /// immediately; paused/queued/failed partial state moves with the target;
    /// active transfers stop first and move after the runtime acknowledges.
    pub fn change_location(
        &mut self,
        id: DownloadId,
        new_dir: &Path,
    ) -> Result<ChangeLocationOutcome, String> {
        if !new_dir.is_absolute() {
            return Err("download location must be an absolute path".to_string());
        }
        fs::create_dir_all(new_dir)
            .map_err(|error| format!("could not create {}: {error}", new_dir.display()))?;
        let Some(item) = self.get_mut(id) else {
            return Err("download no longer exists".to_string());
        };
        if item.target_path.parent() == Some(new_dir) {
            item.pending_location_dir = None;
            return Ok(ChangeLocationOutcome::Changed(id));
        }
        match item.status {
            DownloadStatus::Downloading | DownloadStatus::Stopping => {
                let cancel = if item.status == DownloadStatus::Downloading {
                    let request = item.request_id;
                    item.status = DownloadStatus::Stopping;
                    item.speed_bytes_per_sec = 0.0;
                    request
                } else {
                    None
                };
                item.pending_location_dir = Some(new_dir.to_path_buf());
                Ok(ChangeLocationOutcome::Deferred {
                    id,
                    cancel_request: cancel,
                })
            }
            DownloadStatus::Completed => {
                let file_name = path_file_name(&item.target_path, &item.file_name);
                let new_target = resolve_download_target(new_dir, &file_name)?;
                if new_target != item.target_path {
                    if item.target_path.exists() {
                        move_file(&item.target_path, &new_target)?;
                    }
                    item.target_path = new_target;
                }
                Ok(ChangeLocationOutcome::Changed(id))
            }
            DownloadStatus::Queued | DownloadStatus::Paused | DownloadStatus::Failed => {
                let file_name = path_file_name(&item.target_path, &item.file_name);
                let new_target = resolve_download_target(new_dir, &file_name)?;
                move_partial_files(&item.target_path, &new_target)?;
                item.target_path = new_target;
                item.pending_location_dir = None;
                Ok(ChangeLocationOutcome::Changed(id))
            }
        }
    }

    /// Apply a deferred location change after a stopped transfer was acknowledged.
    pub fn apply_pending_location(&mut self, id: DownloadId) -> Result<Option<DownloadId>, String> {
        let Some(item) = self.get_mut(id) else {
            return Ok(None);
        };
        let Some(new_dir) = item.pending_location_dir.take() else {
            return Ok(None);
        };
        let file_name = path_file_name(&item.target_path, &item.file_name);
        let new_target = resolve_download_target(&new_dir, &file_name)?;
        move_partial_files(&item.target_path, &new_target)?;
        item.target_path = new_target;
        Ok(Some(id))
    }

    pub fn set_store_id(&mut self, id: DownloadId, store_id: i64) -> bool {
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        item.store_id = Some(store_id);
        true
    }

    pub fn record_for(&self, id: DownloadId) -> Option<DownloadRecord> {
        let item = self.get(id)?;
        Some(DownloadRecord {
            id: item.store_id,
            peer_id: item.peer_id.0,
            message_id: i64::from(item.message_id.0),
            file_name: item.file_name.clone(),
            target_path: item.target_path.to_string_lossy().into_owned(),
            total_bytes: match item.total_bytes {
                Some(value) => i64::try_from(value).unwrap_or(i64::MAX),
                None => 0,
            },
            downloaded_bytes: i64::try_from(item.downloaded_bytes).unwrap_or(i64::MAX),
            status: item.status.as_str().to_string(),
            error: item.error.clone(),
            priority: item.priority,
        })
    }

    pub fn record_ids(&self) -> Vec<DownloadId> {
        self.items.iter().map(|item| item.id).collect()
    }

    fn renumber_priorities(&mut self) {
        for (index, item) in self.items.iter_mut().enumerate() {
            item.priority = index as i64;
        }
    }
}

/// Build a safe, extension-preserving filename for a downloaded attachment.
pub fn download_file_name(media: Option<&Media>, peer_id: PeerId, message_id: MessageId) -> String {
    let extension = media
        .and_then(|value| value.mime_type.as_deref())
        .map(mime_to_ext)
        .unwrap_or("");
    if let Some(raw) = media
        .and_then(|value| value.file_name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let sanitized = sanitize_filename(raw);
        if Path::new(&sanitized).extension().is_some() || extension.is_empty() {
            return sanitized;
        }
        return format!("{sanitized}{extension}");
    }
    let kind = media.map_or(MediaKind::Document, |value| value.kind);
    let stem = match kind {
        MediaKind::Photo => format!("photo_{}_{}", peer_id.0, message_id.0),
        MediaKind::Video => format!("video_{}_{}", peer_id.0, message_id.0),
        MediaKind::Audio => format!("audio_{}_{}", peer_id.0, message_id.0),
        MediaKind::Sticker => format!("sticker_{}_{}", peer_id.0, message_id.0),
        MediaKind::Animation => format!("animation_{}_{}", peer_id.0, message_id.0),
        MediaKind::Voice => format!("voice_{}_{}", peer_id.0, message_id.0),
        MediaKind::VideoNote => format!("videonote_{}_{}", peer_id.0, message_id.0),
        MediaKind::Document
        | MediaKind::Link
        | MediaKind::Contact
        | MediaKind::Poll
        | MediaKind::Location
        | MediaKind::Venue
        | MediaKind::Dice
        | MediaKind::Unknown => {
            format!("document_{}_{}", peer_id.0, message_id.0)
        }
    };
    let fallback_ext = match kind {
        MediaKind::Photo => ".jpg",
        MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote => ".mp4",
        MediaKind::Audio => ".mp3",
        MediaKind::Voice => ".ogg",
        MediaKind::Sticker => ".webp",
        MediaKind::Document
        | MediaKind::Link
        | MediaKind::Contact
        | MediaKind::Poll
        | MediaKind::Location
        | MediaKind::Venue
        | MediaKind::Dice
        | MediaKind::Unknown => "",
    };
    let final_ext = if extension.is_empty() {
        fallback_ext
    } else {
        extension
    };
    format!("{stem}{final_ext}")
}

/// Ensure the destination directory exists and pick a collision-free filename.
pub fn resolve_download_target(target_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(target_dir)
        .map_err(|error| format!("could not create {}: {error}", target_dir.display()))?;
    let base = safe_output_path(target_dir, filename)?;
    choose_suffix_output_path(&base, |path| {
        path.exists() || partial_download_path(path).exists()
    })
}

/// Default Downloads folder. Uses the platform user downloads directory and
/// falls back to the app data directory.
pub fn default_download_dir() -> PathBuf {
    tgx_store::paths::downloads_dir().unwrap_or_else(|_| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join("Downloads"))
            .unwrap_or_else(|| std::env::temp_dir().join("tgx-downloads"))
    })
}

/// Remove partial transfer data for a target, leaving a completed file untouched.
pub fn cleanup_partial_files(target_path: &Path) {
    let part = partial_download_path(target_path);
    let state = partial_download_state_path(&part);
    let _ = fs::remove_file(part);
    let _ = fs::remove_file(state);
}

fn path_file_name(target_path: &Path, fallback: &str) -> String {
    target_path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| sanitize_filename(fallback))
}

fn move_partial_files(old_target: &Path, new_target: &Path) -> Result<(), String> {
    if old_target == new_target {
        return Ok(());
    }
    let old_part = partial_download_path(old_target);
    let new_part = partial_download_path(new_target);
    let old_state = partial_download_state_path(&old_part);
    let new_state = partial_download_state_path(&new_part);
    if old_part.exists() {
        move_file(&old_part, &new_part)?;
    }
    if old_state.exists() {
        move_file(&old_state, &new_state)?;
    }
    Ok(())
}

fn move_file(source: &Path, destination: &Path) -> Result<(), String> {
    if source == destination {
        return Ok(());
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            fs::copy(source, destination).map_err(|copy_error| {
                format!(
                    "could not move {} to {}: {rename_error}; copy failed: {copy_error}",
                    source.display(),
                    destination.display()
                )
            })?;
            fs::remove_file(source).map_err(|error| {
                format!("could not remove {} after copy: {error}", source.display())
            })
        }
    }
}

/// Destination editor target shown in the download-manager UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadLocationTarget {
    Default,
    Item(DownloadId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadLocationEditor {
    pub target: DownloadLocationTarget,
    pub value: String,
    pub error: Option<String>,
}

/// Filter tab active inside the download-manager modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadFilter {
    #[default]
    All,
    Active,
    Completed,
    Failed,
}

impl DownloadFilter {
    pub fn matches(self, status: DownloadStatus) -> bool {
        match self {
            Self::All => true,
            Self::Active => matches!(
                status,
                DownloadStatus::Downloading
                    | DownloadStatus::Stopping
                    | DownloadStatus::Queued
                    | DownloadStatus::Paused
            ),
            Self::Completed => status == DownloadStatus::Completed,
            Self::Failed => status == DownloadStatus::Failed,
        }
    }
}

/// UI-facing download manager state owned by [`crate::MainState`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DownloadUiState {
    pub manager: DownloadManager,
    pub open: bool,
    pub filter: DownloadFilter,
    pub location_editor: Option<DownloadLocationEditor>,
}

#[cfg(test)]
#[path = "download_manager_tests.rs"]
mod tests;
