//! Media placeholder, thumbnail, download progress, and save-button state.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use tgx_core::api::{ApiError, Command, RequestId};
use tgx_core::model::{Media, MediaId, MediaKind, Message, MessageId, PeerId, VoiceWaveform};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaPhase {
    Placeholder,
    ThumbnailReady { path: String },
    Downloading { downloaded: u64, total: Option<u64> },
    Downloaded { path: String },
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaViewState {
    pub media_id: MediaId,
    pub kind: MediaKind,
    pub file_name: Option<String>,
    pub size: Option<u64>,
    pub mime_type: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<u32>,
    pub downloadable: bool,
    pub waveform: Option<VoiceWaveform>,
    pub phase: MediaPhase,
    pub request_id: Option<RequestId>,
    pub thumbnail_path: Option<String>,
    pub thumbnail_unavailable: bool,
}

impl MediaViewState {
    pub fn from_media(media: &Media) -> Self {
        Self {
            media_id: media.id.clone(),
            kind: media.kind,
            file_name: media.file_name.clone(),
            size: media.size,
            mime_type: media.mime_type.clone(),
            width: media.width,
            height: media.height,
            duration: media.duration,
            downloadable: media.downloadable,
            waveform: media.waveform.clone(),
            phase: MediaPhase::Placeholder,
            request_id: None,
            thumbnail_path: None,
            thumbnail_unavailable: false,
        }
    }

    pub fn from_message(message: &Message) -> Option<Self> {
        message.media.as_ref().map(Self::from_media)
    }

    pub fn thumbnail_path(&self) -> Option<&str> {
        self.thumbnail_path
            .as_deref()
            .or_else(|| match &self.phase {
                MediaPhase::ThumbnailReady { path } => Some(path),
                _ => None,
            })
    }

    /// Path used to render image previews. Keep the cached thumbnail when
    /// available so opening/downloading the full photo does not swap the inline
    /// preview path and trigger a reload. Placeholder-only bubbles still fall
    /// back to the downloaded photo.
    pub fn preview_path(&self) -> Option<&str> {
        if let Some(thumbnail) = self.thumbnail_path() {
            return Some(thumbnail);
        }
        if self.kind == MediaKind::Photo {
            if let MediaPhase::Downloaded { path } = &self.phase {
                return Some(path);
            }
        }
        None
    }

    pub fn progress(&self) -> Option<f32> {
        match &self.phase {
            MediaPhase::Downloading {
                downloaded,
                total: Some(total),
            } if *total > 0 => Some((*downloaded as f32 / *total as f32).clamp(0.0, 1.0)),
            MediaPhase::Downloading { total: None, .. } => None,
            MediaPhase::Downloaded { .. } => Some(1.0),
            _ => None,
        }
    }

    pub fn can_download(&self) -> bool {
        self.downloadable
            && matches!(
                self.phase,
                MediaPhase::Placeholder
                    | MediaPhase::ThumbnailReady { .. }
                    | MediaPhase::Failed { .. }
            )
    }

    pub fn can_save(&self) -> bool {
        matches!(self.phase, MediaPhase::Downloaded { .. })
    }

    pub fn is_downloading(&self) -> bool {
        matches!(self.phase, MediaPhase::Downloading { .. })
    }

    pub fn status_key(&self) -> MessageKey {
        match &self.phase {
            MediaPhase::Placeholder => MessageKey::MainMediaPlaceholder,
            MediaPhase::ThumbnailReady { .. } => MessageKey::MainMediaThumbnail,
            MediaPhase::Downloading { .. } => MessageKey::MainMediaDownloading,
            MediaPhase::Downloaded { .. } => MessageKey::MainMediaDownloaded,
            MediaPhase::Failed { .. } => MessageKey::MainMediaFailed,
        }
    }

    pub fn action_key(&self) -> MessageKey {
        if self.can_save() {
            MessageKey::MainMediaSave
        } else if self.is_downloading() {
            MessageKey::MainMediaDownloading
        } else {
            MessageKey::MainMediaDownload
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ThumbnailRetry {
    attempts: u8,
    retry_after: Instant,
}

const MAX_THUMBNAIL_ATTEMPTS: u8 = 3;
const THUMBNAIL_RETRY_BASE: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaTracker {
    states: HashMap<MessageId, MediaViewState>,
    pending_downloads: HashMap<RequestId, MessageId>,
    requested_thumbnails: HashMap<MessageId, Option<RequestId>>,
    thumbnail_retries: HashMap<MessageId, ThumbnailRetry>,
}

impl MediaTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seed(&mut self, messages: &[Message]) {
        let media_ids: HashSet<MessageId> = messages
            .iter()
            .filter(|message| message.media.is_some())
            .map(|message| message.id)
            .collect();
        self.states
            .retain(|message_id, _| media_ids.contains(message_id));
        self.requested_thumbnails
            .retain(|message_id, _| media_ids.contains(message_id));
        self.thumbnail_retries
            .retain(|message_id, _| media_ids.contains(message_id));
        for message in messages {
            if let Some(media) = &message.media {
                self.states
                    .entry(message.id)
                    .or_insert_with(|| MediaViewState::from_media(media));
            }
        }
    }

    /// Update tracker state for one inserted or edited message without
    /// rescanning the entire loaded history.
    pub fn sync_message(&mut self, message: &Message) {
        if let Some(media) = &message.media {
            self.states
                .entry(message.id)
                .or_insert_with(|| MediaViewState::from_media(media));
        } else {
            self.states.remove(&message.id);
            self.requested_thumbnails.remove(&message.id);
            self.thumbnail_retries.remove(&message.id);
        }
    }

    pub fn state_for(&self, message: &Message) -> Option<MediaViewState> {
        message.media.as_ref().map(|media| {
            self.states
                .get(&message.id)
                .cloned()
                .unwrap_or_else(|| MediaViewState::from_media(media))
        })
    }

    pub fn get(&self, message_id: MessageId) -> Option<&MediaViewState> {
        self.states.get(&message_id)
    }

    pub fn begin_download(&mut self, request_id: RequestId, message_id: MessageId) {
        self.pending_downloads.insert(request_id, message_id);
        if let Some(state) = self.states.get_mut(&message_id) {
            state.request_id = Some(request_id);
            state.phase = MediaPhase::Downloading {
                downloaded: 0,
                total: state.size,
            };
        }
    }

    pub fn on_progress(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        downloaded: u64,
        total: Option<u64>,
    ) -> bool {
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        state.phase = MediaPhase::Downloading { downloaded, total };
        let _ = peer_id;
        true
    }

    pub fn on_finished(
        &mut self,
        request_id: RequestId,
        path: Option<String>,
    ) -> Option<MessageId> {
        let message_id = self.pending_downloads.remove(&request_id)?;
        if let Some(state) = self.states.get_mut(&message_id) {
            state.request_id = None;
            state.phase = match path {
                Some(path) => MediaPhase::Downloaded { path },
                None => MediaPhase::Failed {
                    error: "download finished without path".to_string(),
                },
            };
        }
        Some(message_id)
    }

    pub fn request_thumbnail(&mut self, message_id: MessageId) -> bool {
        self.request_thumbnail_at(message_id, Instant::now())
    }

    /// True when a thumbnail request for `message_id` is already in flight.
    pub fn has_pending_thumbnail(&self, message_id: MessageId) -> bool {
        self.requested_thumbnails.contains_key(&message_id)
    }

    pub fn request_thumbnail_at(&mut self, message_id: MessageId, now: Instant) -> bool {
        let Some(state) = self.states.get(&message_id) else {
            return false;
        };
        if state.thumbnail_path().is_some() || state.thumbnail_unavailable {
            return false;
        }
        if self.requested_thumbnails.contains_key(&message_id) {
            return false;
        }
        if self
            .thumbnail_retries
            .get(&message_id)
            .is_some_and(|retry| now < retry.retry_after)
        {
            return false;
        }
        self.requested_thumbnails.insert(message_id, None);
        true
    }

    /// Attach the runtime request id once the command is queued so a stale
    /// viewport request can be cancelled explicitly.
    pub fn note_thumbnail_request(&mut self, message_id: MessageId, request_id: RequestId) {
        if let Some(slot) = self.requested_thumbnails.get_mut(&message_id) {
            *slot = Some(request_id);
        }
    }

    pub fn cancel_thumbnail_request(&mut self, message_id: MessageId) -> Option<RequestId> {
        self.requested_thumbnails.remove(&message_id).flatten()
    }

    /// Cancel requests for thumbnails no longer inside the visible window.
    pub fn take_stale_thumbnail_requests(
        &mut self,
        keep: &HashSet<MessageId>,
    ) -> Vec<(MessageId, Option<RequestId>)> {
        let stale: Vec<(MessageId, Option<RequestId>)> = self
            .requested_thumbnails
            .iter()
            .filter(|(message_id, _)| !keep.contains(message_id))
            .map(|(message_id, request_id)| (*message_id, *request_id))
            .collect();
        for (message_id, _) in &stale {
            self.requested_thumbnails.remove(message_id);
        }
        stale
    }

    pub fn take_all_thumbnail_requests(&mut self) -> Vec<(MessageId, Option<RequestId>)> {
        self.requested_thumbnails.drain().collect()
    }

    pub fn on_thumbnail(&mut self, message_id: MessageId, path: String) -> bool {
        self.requested_thumbnails.remove(&message_id);
        self.thumbnail_retries.remove(&message_id);
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        state.thumbnail_unavailable = false;
        state.thumbnail_path = Some(path.clone());
        if matches!(
            state.phase,
            MediaPhase::Placeholder | MediaPhase::Failed { .. }
        ) {
            state.phase = MediaPhase::ThumbnailReady { path };
        }
        true
    }

    /// Clear the in-flight marker after a failed thumbnail fetch. Retryable
    /// failures back off; permanent failures switch the skeleton to static.
    pub fn on_thumbnail_failed(
        &mut self,
        message_id: MessageId,
        request_id: Option<RequestId>,
        retryable: bool,
        now: Instant,
    ) -> bool {
        if let Some(Some(current)) = self.requested_thumbnails.get(&message_id) {
            if request_id.is_some_and(|id| id != *current) {
                return false;
            }
        }
        self.requested_thumbnails.remove(&message_id);
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        if state.thumbnail_path().is_some() {
            return false;
        }
        let was_unavailable = state.thumbnail_unavailable;
        if !retryable {
            state.thumbnail_unavailable = true;
            self.thumbnail_retries.remove(&message_id);
        } else {
            let attempts = self
                .thumbnail_retries
                .get(&message_id)
                .map_or(0, |retry| retry.attempts)
                + 1;
            if attempts >= MAX_THUMBNAIL_ATTEMPTS {
                state.thumbnail_unavailable = true;
                self.thumbnail_retries.remove(&message_id);
            } else {
                let backoff = THUMBNAIL_RETRY_BASE * u32::from(attempts);
                self.thumbnail_retries.insert(
                    message_id,
                    ThumbnailRetry {
                        attempts,
                        retry_after: now + backoff,
                    },
                );
            }
        }
        was_unavailable != state.thumbnail_unavailable
    }

    pub fn on_error(&mut self, request_id: RequestId, error: &ApiError) -> Option<MessageId> {
        let message_id = self.pending_downloads.remove(&request_id)?;
        if let Some(state) = self.states.get_mut(&message_id) {
            state.request_id = None;
            state.phase = MediaPhase::Failed {
                error: error.to_string(),
            };
        }
        Some(message_id)
    }

    /// Reflect a completed managed download even when the request was started
    /// outside the currently mounted chat view.
    pub fn mark_downloaded(&mut self, message_id: MessageId, path: String) -> bool {
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        state.request_id = None;
        state.phase = MediaPhase::Downloaded { path };
        true
    }

    /// Reflect a failed managed download on a visible media bubble.
    pub fn mark_failed(&mut self, message_id: MessageId, error: String) -> bool {
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        if let Some(request_id) = state.request_id.take() {
            self.pending_downloads.remove(&request_id);
        }
        state.phase = MediaPhase::Failed { error };
        true
    }

    /// Reset a paused or cancelled download back to its resting thumbnail or
    /// placeholder state so the bubble can be downloaded again.
    pub fn mark_stopped(&mut self, message_id: MessageId) -> bool {
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        if let Some(request_id) = state.request_id.take() {
            self.pending_downloads.remove(&request_id);
        }
        if !matches!(state.phase, MediaPhase::Downloading { .. }) {
            return false;
        }
        state.phase = match state.thumbnail_path.clone() {
            Some(path) => MediaPhase::ThumbnailReady { path },
            None => MediaPhase::Placeholder,
        };
        true
    }

    pub fn on_stopped(&mut self, request_id: RequestId) -> Option<MessageId> {
        let message_id = self.pending_downloads.remove(&request_id)?;
        let _ = self.mark_stopped(message_id);
        Some(message_id)
    }

    pub fn download_command(&self, peer_id: PeerId, message: &Message) -> Option<Command> {
        let state = self.state_for(message)?;
        if !state.can_download() {
            return None;
        }
        Some(Command::DownloadMedia {
            peer_id,
            message_id: message.id,
        })
    }

    pub fn remove(&mut self, message_id: MessageId) {
        self.states.remove(&message_id);
        self.pending_downloads.retain(|_, id| *id != message_id);
        self.requested_thumbnails.remove(&message_id);
        self.thumbnail_retries.remove(&message_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::SendState;

    fn message(id: i32, media: Option<Media>) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(10),
            sender_id: None,
            date: i64::from(id),
            edit_date: None,
            text: String::new(),
            entities: Vec::new(),
            media,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    fn media() -> Media {
        Media {
            id: MediaId("m1".into()),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(1000),
            file_name: Some("photo.jpg".into()),
            width: Some(640),
            height: Some(480),
            duration: None,
            downloadable: true,
            waveform: None,
        }
    }

    #[test]
    fn media_states_render_from_fake_media_events() {
        let msg = message(1, Some(media()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        let placeholder = tracker.state_for(&msg).unwrap();
        assert_eq!(placeholder.phase, MediaPhase::Placeholder);
        assert_eq!(placeholder.status_key(), MessageKey::MainMediaPlaceholder);
        assert!(placeholder.can_download());
        assert_eq!(
            tracker.download_command(PeerId(10), &msg),
            Some(Command::DownloadMedia {
                peer_id: PeerId(10),
                message_id: MessageId(1),
            })
        );

        assert!(tracker.request_thumbnail(MessageId(1)));
        assert!(!tracker.request_thumbnail(MessageId(1)));
        assert!(tracker.on_thumbnail(MessageId(1), "thumb.jpg".into()));
        assert_eq!(
            tracker.get(MessageId(1)).unwrap().phase,
            MediaPhase::ThumbnailReady {
                path: "thumb.jpg".into()
            }
        );
        assert_eq!(
            tracker.get(MessageId(1)).unwrap().thumbnail_path(),
            Some("thumb.jpg")
        );

        tracker.begin_download(RequestId(7), MessageId(1));
        assert!(tracker.on_progress(PeerId(10), MessageId(1), 500, Some(1000)));
        let downloading = tracker.get(MessageId(1)).unwrap();
        assert_eq!(downloading.progress(), Some(0.5));
        assert_eq!(downloading.action_key(), MessageKey::MainMediaDownloading);
        assert!(!downloading.can_download());

        assert_eq!(
            tracker.on_finished(RequestId(7), Some("cache/photo.jpg".into())),
            Some(MessageId(1))
        );
        let downloaded = tracker.get(MessageId(1)).unwrap();
        assert_eq!(downloaded.progress(), Some(1.0));
        assert!(downloaded.can_save());
        assert_eq!(downloaded.action_key(), MessageKey::MainMediaSave);
        assert_eq!(downloaded.status_key(), MessageKey::MainMediaDownloaded);
        assert_eq!(downloaded.thumbnail_path(), Some("thumb.jpg"));
        assert_eq!(downloaded.preview_path(), Some("thumb.jpg"));

        let mut placeholder_only = MediaViewState::from_media(&media());
        placeholder_only.phase = MediaPhase::Downloaded {
            path: "cache/photo.jpg".into(),
        };
        assert_eq!(placeholder_only.preview_path(), Some("cache/photo.jpg"));
    }

    #[test]
    fn failed_thumbnail_retries_with_backoff_then_settles() {
        let msg = message(3, Some(media()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        let now = Instant::now();

        assert!(tracker.request_thumbnail_at(MessageId(3), now));
        assert!(!tracker.request_thumbnail_at(MessageId(3), now));
        assert!(!tracker.on_thumbnail_failed(MessageId(3), None, true, now));
        assert!(!tracker.request_thumbnail_at(MessageId(3), now));

        let retry_one = now + Duration::from_millis(1_300);
        assert!(tracker.request_thumbnail_at(MessageId(3), retry_one));
        tracker.note_thumbnail_request(MessageId(3), RequestId(9));
        assert!(!tracker.on_thumbnail_failed(MessageId(3), Some(RequestId(9)), true, retry_one));
        assert!(!tracker.request_thumbnail_at(MessageId(3), retry_one));

        let retry_two = retry_one + Duration::from_millis(2_500);
        assert!(tracker.request_thumbnail_at(MessageId(3), retry_two));
        assert!(tracker.on_thumbnail_failed(MessageId(3), None, true, retry_two));
        assert!(tracker.get(MessageId(3)).unwrap().thumbnail_unavailable);
        assert!(!tracker.request_thumbnail_at(MessageId(3), retry_two + Duration::from_secs(60)));
    }

    #[test]
    fn permanent_thumbnail_failure_disables_retries() {
        let msg = message(4, Some(media()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        let now = Instant::now();
        assert!(tracker.request_thumbnail_at(MessageId(4), now));
        assert!(tracker.on_thumbnail_failed(MessageId(4), None, false, now));
        assert!(!tracker.request_thumbnail_at(MessageId(4), now + Duration::from_secs(60)));
    }

    #[test]
    fn stale_thumbnail_requests_can_be_cancelled_and_requeued() {
        let msg = message(5, Some(media()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        let now = Instant::now();
        assert!(tracker.request_thumbnail_at(MessageId(5), now));
        tracker.note_thumbnail_request(MessageId(5), RequestId(11));
        let keep = HashSet::from([MessageId(99)]);
        let stale = tracker.take_stale_thumbnail_requests(&keep);
        assert_eq!(stale, vec![(MessageId(5), Some(RequestId(11)))]);
        assert!(tracker.request_thumbnail_at(MessageId(5), now));
    }

    #[test]
    fn failed_download_can_be_retried() {
        let msg = message(2, Some(media()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        tracker.begin_download(RequestId(9), MessageId(2));
        let error = ApiError::Network("offline".into());
        assert_eq!(tracker.on_error(RequestId(9), &error), Some(MessageId(2)));
        let failed = tracker.get(MessageId(2)).unwrap();
        assert!(matches!(failed.phase, MediaPhase::Failed { .. }));
        assert!(failed.can_download());
        assert_eq!(failed.status_key(), MessageKey::MainMediaFailed);
    }
}
