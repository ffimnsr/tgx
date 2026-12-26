//! Paged server-side shared media state for chat info tabs.

use std::collections::{HashMap, HashSet};

use tgx_core::api::{Command, Event, RequestId};
use tgx_core::model::{Message, MessageId, PeerId, SharedMediaFilter};

use crate::message_list::{MediaTracker, MediaViewState};

pub const SHARED_MEDIA_PAGE_LIMIT: u32 = 50;
const LOAD_MORE_VIEWPORT_RATIO: f32 = 0.75;
const LOAD_MORE_MIN_MARGIN: f32 = 240.0;
const DEFAULT_VIEWPORT_HEIGHT: f32 = 600.0;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SharedMediaTabState {
    pub messages: Vec<Message>,
    pub total: u32,
    pub next_offset_id: Option<MessageId>,
    pub loaded_once: bool,
    pub loading: bool,
    pub error: bool,
    pub media: MediaTracker,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SharedMediaPagesState {
    pub peer: Option<PeerId>,
    pub active_filter: Option<SharedMediaFilter>,
    pub tabs: HashMap<SharedMediaFilter, SharedMediaTabState>,
    pub scroll_offset: f32,
    pub viewport_height: f32,
    pub content_height: f32,
}

impl SharedMediaPagesState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn ensure_peer(&mut self, peer_id: PeerId) {
        if self.peer != Some(peer_id) {
            *self = Self {
                peer: Some(peer_id),
                ..Self::default()
            };
        }
    }

    /// Select `filter` for `peer_id`, resetting scroll state and requesting the
    /// first page once. Re-selecting a failed tab retries the failed request.
    pub fn select_tab(&mut self, peer_id: PeerId, filter: SharedMediaFilter) -> Option<Command> {
        let switched_peer = self.peer != Some(peer_id);
        self.ensure_peer(peer_id);
        let switched_tab = switched_peer || self.active_filter != Some(filter);
        self.active_filter = Some(filter);
        if switched_tab {
            self.scroll_offset = 0.0;
            self.content_height = 0.0;
        }
        let tab = self.tabs.entry(filter).or_default();
        if tab.loading {
            return None;
        }
        if tab.error {
            tab.error = false;
            let offset_id = if tab.loaded_once {
                Some(tab.next_offset_id?)
            } else {
                None
            };
            tab.loading = true;
            return Some(Command::LoadSharedMedia {
                peer_id,
                filter,
                offset_id,
                limit: SHARED_MEDIA_PAGE_LIMIT,
            });
        }
        if tab.loaded_once {
            return None;
        }
        tab.loading = true;
        Some(Command::LoadSharedMedia {
            peer_id,
            filter,
            offset_id: None,
            limit: SHARED_MEDIA_PAGE_LIMIT,
        })
    }

    /// Request the first page if the active tab never loaded one. Never retries
    /// automatically after an error; user tab selection performs retries.
    pub fn ensure_loaded(&mut self, peer_id: PeerId, filter: SharedMediaFilter) -> Option<Command> {
        self.ensure_peer(peer_id);
        self.active_filter = Some(filter);
        let tab = self.tabs.entry(filter).or_default();
        if tab.loading || tab.error || tab.loaded_once {
            return None;
        }
        tab.loading = true;
        Some(Command::LoadSharedMedia {
            peer_id,
            filter,
            offset_id: None,
            limit: SHARED_MEDIA_PAGE_LIMIT,
        })
    }

    pub fn load_more_command(
        &mut self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
    ) -> Option<Command> {
        if self.peer != Some(peer_id) {
            return None;
        }
        let tab = self.tabs.get_mut(&filter)?;
        if tab.loading || tab.error || !tab.loaded_once {
            return None;
        }
        let offset_id = tab.next_offset_id?;
        if tab.total > 0 && tab.messages.len() >= tab.total as usize {
            tab.next_offset_id = None;
            return None;
        }
        tab.loading = true;
        Some(Command::LoadSharedMedia {
            peer_id,
            filter,
            offset_id: Some(offset_id),
            limit: SHARED_MEDIA_PAGE_LIMIT,
        })
    }

    /// Record info-panel scroll geometry and request the next page when the
    /// viewport approaches the bottom of the active shared-media tab.
    pub fn update_scroll(
        &mut self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
        offset_y: f32,
        viewport_height: f32,
        content_height: f32,
    ) -> Option<Command> {
        if self.peer != Some(peer_id) || self.active_filter != Some(filter) {
            return None;
        }
        if viewport_height > 0.0 {
            self.viewport_height = viewport_height;
        }
        self.content_height = content_height.max(0.0);
        self.scroll_offset = if self.content_height <= self.viewport_height {
            0.0
        } else {
            offset_y.max(0.0)
        };
        if self.content_height <= 0.0 {
            return None;
        }
        let margin = (self.viewport_height * LOAD_MORE_VIEWPORT_RATIO).max(LOAD_MORE_MIN_MARGIN);
        if self.scroll_offset + self.viewport_height + margin < self.content_height {
            return None;
        }
        self.load_more_command(peer_id, filter)
    }

    pub fn effective_viewport_height(&self, fallback: f32) -> f32 {
        if self.viewport_height > 0.0 {
            self.viewport_height
        } else {
            fallback.max(DEFAULT_VIEWPORT_HEIGHT)
        }
    }

    pub fn tab(&self, filter: SharedMediaFilter) -> Option<&SharedMediaTabState> {
        self.tabs.get(&filter)
    }

    pub fn tab_for(
        &self,
        peer_id: PeerId,
        filter: SharedMediaFilter,
    ) -> Option<&SharedMediaTabState> {
        (self.peer == Some(peer_id))
            .then(|| self.tabs.get(&filter))
            .flatten()
    }

    pub fn active_tab_mut(
        &mut self,
        filter: SharedMediaFilter,
    ) -> Option<&mut SharedMediaTabState> {
        self.tabs.get_mut(&filter)
    }

    pub fn message(&self, message_id: MessageId) -> Option<&Message> {
        self.tabs
            .values()
            .find_map(|tab| tab.messages.iter().find(|message| message.id == message_id))
    }

    pub fn has_message(&self, message_id: MessageId) -> bool {
        self.message(message_id).is_some()
    }

    pub fn message_peer(&self, message_id: MessageId) -> Option<PeerId> {
        self.message(message_id).map(|message| message.peer_id)
    }

    pub fn media_state(&self, message_id: MessageId) -> Option<&MediaViewState> {
        self.tabs.values().find_map(|tab| tab.media.get(message_id))
    }

    pub fn tab_messages_for(&self, message_id: MessageId) -> Option<&[Message]> {
        self.tabs.values().find_map(|tab| {
            tab.messages
                .iter()
                .any(|message| message.id == message_id)
                .then_some(tab.messages.as_slice())
        })
    }

    pub fn download_command(&self, peer_id: PeerId, message_id: MessageId) -> Option<Command> {
        let message = self.message(message_id)?;
        let tab = self.tabs.values().find(|tab| {
            tab.messages
                .iter()
                .any(|candidate| candidate.id == message_id)
        })?;
        tab.media.download_command(peer_id, message)
    }

    pub fn note_download_request(&mut self, request_id: RequestId, message_id: MessageId) {
        for tab in self.tabs.values_mut() {
            if tab.messages.iter().any(|message| message.id == message_id) {
                tab.media.begin_download(request_id, message_id);
            }
        }
    }

    pub fn mark_downloaded(&mut self, message_id: MessageId, path: String) -> bool {
        let mut changed = false;
        for tab in self.tabs.values_mut() {
            if tab.messages.iter().any(|message| message.id == message_id) {
                changed |= tab.media.mark_downloaded(message_id, path.clone());
            }
        }
        changed
    }

    pub fn mark_failed(&mut self, message_id: MessageId, error: String) -> bool {
        let mut changed = false;
        for tab in self.tabs.values_mut() {
            if tab.messages.iter().any(|message| message.id == message_id) {
                changed |= tab.media.mark_failed(message_id, error.clone());
            }
        }
        changed
    }

    pub fn mark_stopped(&mut self, message_id: MessageId) -> bool {
        let mut changed = false;
        for tab in self.tabs.values_mut() {
            if tab.messages.iter().any(|message| message.id == message_id) {
                changed |= tab.media.mark_stopped(message_id);
            }
        }
        changed
    }

    /// Drop in-flight grid thumbnails outside the currently visible media rows.
    pub fn take_stale_thumbnail_requests(
        &mut self,
        active_filter: Option<SharedMediaFilter>,
        keep: &HashSet<MessageId>,
    ) -> Vec<(MessageId, Option<RequestId>)> {
        let mut stale = Vec::new();
        let empty = HashSet::new();
        for (filter, tab) in self.tabs.iter_mut() {
            let keep = if Some(*filter) == active_filter {
                keep
            } else {
                &empty
            };
            stale.extend(tab.media.take_stale_thumbnail_requests(keep));
        }
        stale
    }

    pub fn take_all_thumbnail_requests(&mut self) -> Vec<(MessageId, Option<RequestId>)> {
        let mut stale = Vec::new();
        for tab in self.tabs.values_mut() {
            stale.extend(tab.media.take_all_thumbnail_requests());
        }
        stale
    }

    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::SharedMediaLoaded {
                peer_id,
                filter,
                page,
                ..
            } => {
                if self.peer != Some(*peer_id) {
                    return;
                }
                let tab = self.tabs.entry(*filter).or_default();
                tab.loading = false;
                tab.error = false;
                tab.loaded_once = true;
                tab.total = page.total;
                let previous_next = tab.next_offset_id;
                let mut fresh = 0usize;
                for message in &page.messages {
                    if let Some(existing) = tab
                        .messages
                        .iter_mut()
                        .find(|existing| existing.id == message.id)
                    {
                        *existing = message.clone();
                    } else {
                        tab.messages.push(message.clone());
                        fresh += 1;
                    }
                    tab.media.sync_message(message);
                }
                let exhausted = page.messages.is_empty()
                    || page.next_offset_id.is_none()
                    || (page.total > 0 && tab.messages.len() >= page.total as usize);
                let stalled = fresh == 0 && previous_next == page.next_offset_id;
                tab.next_offset_id = if exhausted || stalled {
                    None
                } else {
                    page.next_offset_id
                };
            }
            Event::SharedMediaFailed {
                peer_id, filter, ..
            } => {
                if self.peer != Some(*peer_id) {
                    return;
                }
                if let Some(tab) = self.tabs.get_mut(filter) {
                    tab.loading = false;
                    tab.error = true;
                }
            }
            Event::ThumbnailReady {
                peer_id,
                message_id,
                path,
                ..
            } => {
                if self.peer == Some(*peer_id) {
                    for tab in self.tabs.values_mut() {
                        tab.media.on_thumbnail(*message_id, path.clone());
                    }
                }
            }
            Event::ThumbnailFailed {
                request_id,
                peer_id,
                message_id,
                retryable,
            } => {
                if self.peer == Some(*peer_id) {
                    let now = std::time::Instant::now();
                    for tab in self.tabs.values_mut() {
                        tab.media.on_thumbnail_failed(
                            *message_id,
                            Some(*request_id),
                            *retryable,
                            now,
                        );
                    }
                }
            }
            Event::DownloadProgress {
                peer_id,
                message_id,
                downloaded,
                total,
                ..
            } => {
                for tab in self.tabs.values_mut() {
                    tab.media
                        .on_progress(*peer_id, *message_id, *downloaded, *total);
                }
            }
            Event::DownloadFinished { request_id, path } => {
                for tab in self.tabs.values_mut() {
                    tab.media.on_finished(*request_id, path.clone());
                }
            }
            Event::DownloadStopped { request_id } => {
                for tab in self.tabs.values_mut() {
                    tab.media.on_stopped(*request_id);
                }
            }
            Event::Error {
                request_id: Some(request_id),
                error,
            } => {
                for tab in self.tabs.values_mut() {
                    tab.media.on_error(*request_id, error);
                }
            }
            Event::MessageDeleted {
                peer_id,
                message_id,
            } => {
                if self.peer == Some(*peer_id) {
                    for tab in self.tabs.values_mut() {
                        let before = tab.messages.len();
                        tab.messages.retain(|message| message.id != *message_id);
                        if tab.messages.len() != before {
                            tab.media.remove(*message_id);
                        }
                    }
                }
            }
            Event::ChatLeft { peer_id, .. } if self.peer == Some(*peer_id) => {
                self.reset();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Media, MediaId, MediaKind, SendState, SharedMediaPage};

    fn media_message(id: i32) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(10),
            sender_id: Some(PeerId(10)),
            date: 1_700_000_000 + i64::from(id),
            edit_date: None,
            text: String::new(),
            entities: Vec::new(),
            media: Some(Media {
                id: MediaId(format!("media-{id}")),
                kind: MediaKind::Photo,
                mime_type: Some("image/jpeg".into()),
                size: Some(1024),
                file_name: None,
                width: Some(640),
                height: Some(480),
                duration: None,
                downloadable: true,
                waveform: None,
            }),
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

    fn load_event(peer: PeerId, filter: SharedMediaFilter, page: SharedMediaPage) -> Event {
        Event::SharedMediaLoaded {
            request_id: RequestId(1),
            peer_id: peer,
            filter,
            page,
        }
    }

    #[test]
    fn selects_first_page_once_and_appends_pages() {
        let mut state = SharedMediaPagesState::default();
        let peer = PeerId(10);
        let first = state.select_tab(peer, SharedMediaFilter::Photos);
        assert_eq!(
            first,
            Some(Command::LoadSharedMedia {
                peer_id: peer,
                filter: SharedMediaFilter::Photos,
                offset_id: None,
                limit: SHARED_MEDIA_PAGE_LIMIT,
            })
        );
        assert_eq!(state.select_tab(peer, SharedMediaFilter::Photos), None);

        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: vec![media_message(30), media_message(20)],
                total: 5,
                next_offset_id: Some(MessageId(20)),
            },
        ));
        let tab = state.tab(SharedMediaFilter::Photos).unwrap();
        assert!(tab.loaded_once);
        assert!(!tab.loading);
        assert_eq!(tab.messages.len(), 2);
        assert_eq!(tab.next_offset_id, Some(MessageId(20)));
        assert!(tab.media.get(MessageId(30)).is_some());

        let more = state.load_more_command(peer, SharedMediaFilter::Photos);
        assert_eq!(
            more,
            Some(Command::LoadSharedMedia {
                peer_id: peer,
                filter: SharedMediaFilter::Photos,
                offset_id: Some(MessageId(20)),
                limit: SHARED_MEDIA_PAGE_LIMIT,
            })
        );
        assert_eq!(
            state.load_more_command(peer, SharedMediaFilter::Photos),
            None
        );

        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: vec![media_message(19)],
                total: 5,
                next_offset_id: Some(MessageId(19)),
            },
        ));
        let tab = state.tab(SharedMediaFilter::Photos).unwrap();
        assert_eq!(tab.messages.len(), 3);
        assert_eq!(tab.next_offset_id, Some(MessageId(19)));

        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: Vec::new(),
                total: 5,
                next_offset_id: None,
            },
        ));
        assert_eq!(
            state.tab(SharedMediaFilter::Photos).unwrap().next_offset_id,
            None
        );
    }

    #[test]
    fn near_bottom_scroll_requests_next_page_once() {
        let mut state = SharedMediaPagesState::default();
        let peer = PeerId(10);
        let _ = state.select_tab(peer, SharedMediaFilter::Photos);
        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: vec![media_message(2), media_message(1)],
                total: 100,
                next_offset_id: Some(MessageId(1)),
            },
        ));
        assert_eq!(
            state.update_scroll(peer, SharedMediaFilter::Photos, 100.0, 500.0, 2_000.0),
            None
        );
        let command = state.update_scroll(peer, SharedMediaFilter::Photos, 1_500.0, 500.0, 2_000.0);
        assert_eq!(
            command,
            Some(Command::LoadSharedMedia {
                peer_id: peer,
                filter: SharedMediaFilter::Photos,
                offset_id: Some(MessageId(1)),
                limit: SHARED_MEDIA_PAGE_LIMIT,
            })
        );
        assert_eq!(
            state.update_scroll(peer, SharedMediaFilter::Photos, 1_600.0, 500.0, 2_000.0),
            None
        );
    }

    #[test]
    fn failed_tab_retries_on_reselect_and_ignores_stale_peer() {
        let mut state = SharedMediaPagesState::default();
        let peer = PeerId(10);
        let _ = state.select_tab(peer, SharedMediaFilter::Videos);
        state.apply_event(&Event::SharedMediaFailed {
            request_id: RequestId(1),
            peer_id: peer,
            filter: SharedMediaFilter::Videos,
            error: tgx_core::api::ApiError::Network("offline".into()),
        });
        assert!(state.tab(SharedMediaFilter::Videos).unwrap().error);
        assert_eq!(
            state.select_tab(peer, SharedMediaFilter::Videos),
            Some(Command::LoadSharedMedia {
                peer_id: peer,
                filter: SharedMediaFilter::Videos,
                offset_id: None,
                limit: SHARED_MEDIA_PAGE_LIMIT,
            })
        );

        let other = PeerId(20);
        let _ = state.select_tab(other, SharedMediaFilter::Photos);
        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Videos,
            SharedMediaPage {
                messages: vec![media_message(1)],
                total: 1,
                next_offset_id: None,
            },
        ));
        assert!(state.tab(SharedMediaFilter::Videos).is_none());
    }

    #[test]
    fn media_events_and_lookup_use_tab_trackers() {
        let mut state = SharedMediaPagesState::default();
        let peer = PeerId(10);
        let _ = state.select_tab(peer, SharedMediaFilter::Photos);
        state.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: vec![media_message(7)],
                total: 1,
                next_offset_id: None,
            },
        ));
        assert!(state.has_message(MessageId(7)));
        assert_eq!(state.message_peer(MessageId(7)), Some(peer));
        state.apply_event(&Event::ThumbnailReady {
            request_id: RequestId(2),
            peer_id: peer,
            message_id: MessageId(7),
            path: "thumb-7.jpg".into(),
        });
        assert_eq!(
            state.media_state(MessageId(7)).unwrap().preview_path(),
            Some("thumb-7.jpg")
        );
        let request_id = RequestId(3);
        state.note_download_request(request_id, MessageId(7));
        assert!(state.media_state(MessageId(7)).unwrap().is_downloading());
        state.apply_event(&Event::DownloadFinished {
            request_id,
            path: Some("photo-7.jpg".into()),
        });
        assert_eq!(
            state.media_state(MessageId(7)).unwrap().thumbnail_path(),
            Some("thumb-7.jpg")
        );
    }

    #[test]
    fn remote_shared_media_messages_resolve_for_actions_and_viewer() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = crate::App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = crate::Screen::Main;
        let peer = PeerId(10);
        app.main.chat_pane.select(peer);
        let _ = app
            .main
            .shared_media
            .pages
            .ensure_loaded(peer, SharedMediaFilter::Photos);
        app.main.shared_media.pages.apply_event(&load_event(
            peer,
            SharedMediaFilter::Photos,
            SharedMediaPage {
                messages: vec![media_message(7), media_message(6)],
                total: 2,
                next_offset_id: None,
            },
        ));
        assert_eq!(app.main.active_message_peer(MessageId(7)), Some(peer));
        assert!(app.main.active_message(MessageId(7)).is_some());
        assert!(app.main.active_media_state(MessageId(7)).is_some());
        assert!(app.open_photo_viewer_for_message(MessageId(7)));
        let viewer = app.viewer().expect("viewer opened");
        assert_eq!(viewer.items.len(), 2);
        assert_eq!(viewer.current().unwrap().message_id, MessageId(7));
    }
}
