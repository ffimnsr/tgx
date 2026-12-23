//! Media placeholder, thumbnail, download progress, and save-button state.

use std::collections::{HashMap, HashSet};

use tgx_core::api::{ApiError, Command, RequestId};
use tgx_core::model::{Media, MediaId, MediaKind, Message, MessageId, PeerId};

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
    pub phase: MediaPhase,
    pub request_id: Option<RequestId>,
    pub thumbnail_path: Option<String>,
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
            phase: MediaPhase::Placeholder,
            request_id: None,
            thumbnail_path: None,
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

    /// Path used to render image previews. A fully downloaded photo is preferred
    /// over its thumbnail so placeholder-only bubbles show the image afterwards.
    pub fn preview_path(&self) -> Option<&str> {
        if self.kind == MediaKind::Photo {
            if let MediaPhase::Downloaded { path } = &self.phase {
                return Some(path);
            }
        }
        self.thumbnail_path()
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaTracker {
    states: HashMap<MessageId, MediaViewState>,
    pending_downloads: HashMap<RequestId, MessageId>,
    requested_thumbnails: HashSet<MessageId>,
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
            .retain(|message_id| media_ids.contains(message_id));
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
        let Some(state) = self.states.get(&message_id) else {
            return false;
        };
        if state.thumbnail_path().is_some() {
            return false;
        }
        self.requested_thumbnails.insert(message_id)
    }

    pub fn on_thumbnail(&mut self, message_id: MessageId, path: String) -> bool {
        self.requested_thumbnails.remove(&message_id);
        let Some(state) = self.states.get_mut(&message_id) else {
            return false;
        };
        state.thumbnail_path = Some(path.clone());
        if matches!(
            state.phase,
            MediaPhase::Placeholder | MediaPhase::Failed { .. }
        ) {
            state.phase = MediaPhase::ThumbnailReady { path };
        }
        true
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
        assert_eq!(downloaded.preview_path(), Some("cache/photo.jpg"));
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
