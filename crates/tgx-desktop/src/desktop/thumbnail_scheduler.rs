//! Viewport-centered thumbnail scheduling and stale-request cancellation.

use std::collections::HashSet;
use std::time::Instant;

use iced::Task;
use tgx_core::api::{Command, RequestId};
use tgx_core::model::{MediaKind, MessageId, SharedMediaFilter};
use tgx_desktop::main_state::InfoPanel;
use tgx_desktop::message_list::{MediaViewState, MessageListItem};
use tgx_desktop::App;
use tgx_desktop::Screen;

use super::image_cache::PRIORITY_CHAT_BASE;
use super::shared_media_layout::{fallback_viewport_height, visible_grid_message_ids};
use super::shimmer::supports_preview;
use super::{Desktop, InfoTab, Message};

const MAX_THUMBNAIL_REQUESTS_PER_TICK: usize = 4;
const MAX_INFO_THUMBNAIL_CONCURRENT: usize = 3;

#[derive(Clone, Copy)]
enum ThumbnailTrackerScope {
    Active,
    SharedMedia(SharedMediaFilter),
}

fn info_grid_message_ids(state: &Desktop, filter: SharedMediaFilter) -> Vec<MessageId> {
    let Some(app) = state.app.as_ref() else {
        return Vec::new();
    };
    let Some(peer_id) = app.main.chat_pane.peer_id else {
        return Vec::new();
    };
    let Some(tab_state) = app.main.shared_media.pages.tab_for(peer_id, filter) else {
        return Vec::new();
    };
    let fallback = fallback_viewport_height(state.window_height);
    let viewport_height = app
        .main
        .shared_media
        .pages
        .effective_viewport_height(fallback);
    visible_grid_message_ids(
        tab_state,
        filter,
        app.main.shared_media.pages.scroll_offset,
        viewport_height,
    )
}

fn note_thumbnail_request(
    app: &mut App,
    scope: ThumbnailTrackerScope,
    message_id: MessageId,
    request_id: RequestId,
) {
    match scope {
        ThumbnailTrackerScope::Active => app
            .main
            .active_media_tracker()
            .note_thumbnail_request(message_id, request_id),
        ThumbnailTrackerScope::SharedMedia(filter) => {
            if let Some(tab) = app.main.shared_media.pages.active_tab_mut(filter) {
                tab.media.note_thumbnail_request(message_id, request_id);
            }
        }
    }
}

fn cancel_thumbnail_request(app: &mut App, scope: ThumbnailTrackerScope, message_id: MessageId) {
    match scope {
        ThumbnailTrackerScope::Active => {
            app.main
                .active_media_tracker()
                .cancel_thumbnail_request(message_id);
        }
        ThumbnailTrackerScope::SharedMedia(filter) => {
            if let Some(tab) = app.main.shared_media.pages.active_tab_mut(filter) {
                tab.media.cancel_thumbnail_request(message_id);
            }
        }
    }
}

fn fail_thumbnail_request(app: &mut App, scope: ThumbnailTrackerScope, message_id: MessageId) {
    match scope {
        ThumbnailTrackerScope::Active => {
            app.main.active_media_tracker().on_thumbnail_failed(
                message_id,
                None,
                true,
                Instant::now(),
            );
        }
        ThumbnailTrackerScope::SharedMedia(filter) => {
            if let Some(tab) = app.main.shared_media.pages.active_tab_mut(filter) {
                tab.media
                    .on_thumbnail_failed(message_id, None, true, Instant::now());
            }
        }
    }
}

fn needs_thumbnail(media: &MediaViewState) -> bool {
    supports_preview(media.kind) && media.preview_path().is_none()
}

fn order_by_center<T>(entries: Vec<(f32, usize, T)>) -> Vec<T> {
    let mut entries = entries;
    entries.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    entries.into_iter().map(|(_, _, value)| value).collect()
}

/// Collect bubble message ids inside the rendered window ordered nearest the
/// viewport center first. Overscan rows remain included but after visible rows.
fn visible_message_ids_by_center(
    items: &[MessageListItem],
    item_offset: usize,
    mut row_distance: impl FnMut(usize) -> f32,
) -> Vec<MessageId> {
    let mut entries = Vec::new();
    let mut ordinal = 0usize;
    for (local_index, item) in items.iter().enumerate() {
        let index = item_offset + local_index;
        let distance = row_distance(index).max(0.0);
        let mut push_bubble = |bubble: &tgx_desktop::message_list::MessageBubble| {
            entries.push((distance, ordinal, bubble.message_id));
            ordinal += 1;
        };
        match item {
            MessageListItem::Message(bubble) => push_bubble(bubble),
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    push_bubble(bubble);
                }
            }
            MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => {}
        }
    }
    order_by_center(entries)
}

fn visible_message_id_set(items: &[MessageListItem]) -> HashSet<MessageId> {
    let mut ids = HashSet::new();
    for item in items {
        match item {
            MessageListItem::Message(bubble) => {
                ids.insert(bubble.message_id);
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    ids.insert(bubble.message_id);
                }
            }
            MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => {}
        }
    }
    ids
}

fn is_thumbnail_kind(kind: MediaKind) -> bool {
    matches!(
        kind,
        MediaKind::Photo
            | MediaKind::Document
            | MediaKind::Video
            | MediaKind::Animation
            | MediaKind::VideoNote
            | MediaKind::Sticker
    )
}

impl Desktop {
    fn active_info_media_tab(&self) -> Option<SharedMediaFilter> {
        let app = self.app.as_ref()?;
        if app.screen != Screen::Main || app.main.info_panel != Some(InfoPanel::ChatInfo) {
            return None;
        }
        match self.info_tab {
            InfoTab::Media => Some(SharedMediaFilter::Photos),
            InfoTab::Videos => Some(SharedMediaFilter::Videos),
            _ => None,
        }
    }

    fn active_info_grid_message_ids(&self) -> Option<Vec<MessageId>> {
        let filter = self.active_info_media_tab()?;
        Some(info_grid_message_ids(self, filter))
    }

    /// Queue shared-media grid thumbnails with a hard in-flight cap so opening
    /// Photos/Videos never floods the runtime with dozens of parallel downloads.
    fn info_media_thumbnail_commands(&mut self) -> Vec<Command> {
        let Some(filter) = self.active_info_media_tab() else {
            return Vec::new();
        };
        let candidates = info_grid_message_ids(self, filter);
        if candidates.is_empty() {
            return Vec::new();
        }
        let Some(peer_id) = self.app.as_ref().and_then(|app| app.main.chat_pane.peer_id) else {
            return Vec::new();
        };
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let Some(tab) = app.main.shared_media.pages.active_tab_mut(filter) else {
            return Vec::new();
        };
        let pending = candidates
            .iter()
            .filter(|message_id| tab.media.has_pending_thumbnail(**message_id))
            .count();
        if pending >= MAX_INFO_THUMBNAIL_CONCURRENT {
            return Vec::new();
        }
        let mut slots = MAX_INFO_THUMBNAIL_CONCURRENT - pending;
        let now = Instant::now();
        let mut commands = Vec::new();
        for message_id in candidates {
            if slots == 0 {
                break;
            }
            let needs = tab.media.get(message_id).is_some_and(needs_thumbnail);
            if !needs {
                continue;
            }
            if tab.media.request_thumbnail_at(message_id, now) {
                commands.push(Command::DownloadThumbnail {
                    peer_id,
                    message_id,
                });
                slots -= 1;
            }
        }
        commands
    }

    /// Lower priority values decode first. Center-of-viewport rows win over
    /// overscan and stale scroll positions.
    pub(super) fn media_decode_priority(&self, index: usize) -> u64 {
        let scroll = &self.message_scroll;
        let viewport_center = scroll.scroll_offset() + scroll.viewport_height() * 0.5;
        let row_center = scroll.offset_for(index) + scroll.height_for(index) * 0.5;
        let distance = (row_center - viewport_center).abs().round() as u64;
        PRIORITY_CHAT_BASE.saturating_add(distance)
    }

    pub(super) fn visible_media_thumbnail_commands(&mut self) -> Vec<Command> {
        let Some(app) = self.app.as_ref() else {
            return Vec::new();
        };
        if app.screen != Screen::Main {
            return Vec::new();
        }
        let comments_open = app.main.comments.is_some();
        let (range, scroll) = if comments_open {
            (self.comment_scroll.visible_range(), &self.comment_scroll)
        } else {
            (self.message_scroll.visible_range(), &self.message_scroll)
        };
        let items_ref = if comments_open {
            &self.comment_items
        } else {
            &self.message_items
        };
        let Some(items) = items_ref.get(range.start..range.end) else {
            return Vec::new();
        };
        let ordered = {
            let viewport_center = scroll.scroll_offset() + scroll.viewport_height() * 0.5;
            visible_message_ids_by_center(items, range.start, |index| {
                let top = scroll.offset_for(index);
                let height = scroll.height_for(index);
                (top + height * 0.5 - viewport_center).abs()
            })
        };
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let peer_id = if comments_open {
            let Some(thread) = app.main.comments.as_ref() else {
                return Vec::new();
            };
            thread
                .discussion_peer_id
                .or(thread.list.peer_id)
                .or(Some(thread.origin_peer_id))
        } else {
            app.main.chat_pane.peer_id
        };
        let Some(peer_id) = peer_id else {
            return Vec::new();
        };
        let now = Instant::now();
        let mut commands = Vec::new();
        for message_id in ordered {
            if commands.len() >= MAX_THUMBNAIL_REQUESTS_PER_TICK {
                break;
            }
            let needs = app
                .main
                .active_media_state(message_id)
                .is_some_and(|media| is_thumbnail_kind(media.kind) && needs_thumbnail(media));
            if !needs {
                continue;
            }
            if app
                .main
                .active_media_tracker()
                .request_thumbnail_at(message_id, now)
            {
                commands.push(Command::DownloadThumbnail {
                    peer_id,
                    message_id,
                });
            }
        }
        commands
    }

    fn dispatch_thumbnail_commands_for(
        &mut self,
        commands: Vec<Command>,
        scope: ThumbnailTrackerScope,
    ) -> Task<Message> {
        if commands.is_empty() {
            return Task::none();
        }
        let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) else {
            if let Some(app) = self.app.as_mut() {
                for command in commands {
                    if let Command::DownloadThumbnail { message_id, .. } = command {
                        cancel_thumbnail_request(app, scope, message_id);
                    }
                }
            }
            return Task::none();
        };
        for command in commands {
            let Command::DownloadThumbnail { message_id, .. } = &command else {
                continue;
            };
            let message_id = *message_id;
            match runtime.try_send(command) {
                Ok(request_id) => {
                    if let Some(app) = self.app.as_mut() {
                        note_thumbnail_request(app, scope, message_id, request_id);
                    }
                }
                Err(_) => {
                    if let Some(app) = self.app.as_mut() {
                        fail_thumbnail_request(app, scope, message_id);
                    }
                }
            }
        }
        Task::none()
    }

    pub(super) fn cancel_stale_thumbnail_requests(&mut self) {
        let comments_open = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.comments.is_some());
        let (range, items_ref) = if comments_open {
            (self.comment_scroll.visible_range(), &self.comment_items)
        } else {
            (self.message_scroll.visible_range(), &self.message_items)
        };
        let keep = items_ref
            .get(range.start..range.end)
            .map(visible_message_id_set)
            .unwrap_or_default();
        let shared_filter = self.active_info_media_tab();
        let shared_keep: HashSet<MessageId> = self
            .active_info_grid_message_ids()
            .map(|ids| ids.into_iter().collect())
            .unwrap_or_default();
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let mut stale = app
            .main
            .active_media_tracker()
            .take_stale_thumbnail_requests(&keep);
        stale.extend(
            app.main
                .shared_media
                .pages
                .take_stale_thumbnail_requests(shared_filter, &shared_keep),
        );
        if stale.is_empty() {
            return;
        }
        let Some(runtime) = app.runtime.clone() else {
            return;
        };
        for (_, request_id) in stale {
            if let Some(request_id) = request_id {
                let _ = runtime.try_send(Command::CancelDownload { request_id });
            }
        }
    }

    pub(super) fn cancel_all_thumbnail_requests(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let mut stale = app
            .main
            .active_media_tracker()
            .take_all_thumbnail_requests();
        stale.extend(app.main.shared_media.pages.take_all_thumbnail_requests());
        if stale.is_empty() {
            return;
        }
        let Some(runtime) = app.runtime.clone() else {
            return;
        };
        for (_, request_id) in stale {
            if let Some(request_id) = request_id {
                let _ = runtime.try_send(Command::CancelDownload { request_id });
            }
        }
    }

    pub(super) fn media_thumbnail_task(&mut self) -> Task<Message> {
        self.cancel_stale_thumbnail_requests();
        let visible = self.visible_media_thumbnail_commands();
        let visible_task =
            self.dispatch_thumbnail_commands_for(visible, ThumbnailTrackerScope::Active);
        let info_filter = self.active_info_media_tab();
        let info = self.info_media_thumbnail_commands();
        let info_task = match info_filter {
            Some(filter) => self
                .dispatch_thumbnail_commands_for(info, ThumbnailTrackerScope::SharedMedia(filter)),
            None => Task::none(),
        };
        Task::batch([visible_task, info_task])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use tgx_core::api::{Event, RequestId};
    use tgx_core::model::{Media, MediaId, Message as CoreMessage, PeerId, SendState};
    use tgx_desktop::message_list::{VirtualList, DEFAULT_MESSAGE_ESTIMATE};
    use tgx_desktop::App;

    use super::*;
    use crate::desktop::chat_cache::DesktopHistoryCache;
    use crate::desktop::{DesktopPaths, InfoTab, INITIAL_WINDOW_HEIGHT, MESSAGE_OVERSCAN};

    fn desktop_with_media(kinds: &[MediaKind]) -> (tempfile::TempDir, Desktop) {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = Screen::Main;
        let peer = PeerId(77);
        app.main.chat_pane.select(peer);
        app.main.info_panel = Some(InfoPanel::ChatInfo);
        let mut messages = Vec::new();
        for (index, kind) in kinds.iter().enumerate() {
            let id = MessageId(index as i32 + 1);
            messages.push(CoreMessage {
                id,
                peer_id: peer,
                sender_id: None,
                date: 1_700_000_000 + index as i64,
                edit_date: None,
                text: String::new(),
                entities: Vec::new(),
                media: Some(Media {
                    id: MediaId(format!("media-{index}")),
                    kind: *kind,
                    mime_type: Some("application/octet-stream".into()),
                    size: Some(1024),
                    file_name: None,
                    width: None,
                    height: None,
                    duration: Some(5),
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
            });
        }
        messages.sort_by_key(|message| message.date);
        messages.reverse();
        for filter in [SharedMediaFilter::Photos, SharedMediaFilter::Videos] {
            let _ = app.main.shared_media.pages.ensure_loaded(peer, filter);
            app.main
                .shared_media
                .pages
                .apply_event(&tgx_core::api::Event::SharedMediaLoaded {
                    request_id: RequestId(0),
                    peer_id: peer,
                    filter,
                    page: tgx_core::model::SharedMediaPage {
                        total: messages.len() as u32,
                        messages: messages.clone(),
                        next_offset_id: None,
                    },
                });
        }
        let mut desktop = Desktop {
            app: Some(app),
            paths: DesktopPaths {
                config_path: dir.path().join("config.toml"),
                db_path: dir.path().join("store.db"),
                session_path: dir.path().join("session"),
                cache_root: None,
            },
            message_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            message_index: HashMap::new(),
            comment_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            comment_items: Vec::new(),
            last_comment_revision: 0,
            last_comment_origin: None,
            last_comment_peers_revision: 0,
            applied_comment_scroll_offset: 0.0,
            comment_scroll_targets: Vec::new(),
            comment_stick_bottom: true,
            last_render_revision: 0,
            last_non_append_revision: 0,
            last_peers_revision: 0,
            cached_message_count: 0,
            applied_scroll_offset: 0.0,
            programmatic_scroll_targets: Vec::new(),
            scroll_thumb_deadline: None,
            shimmer_frame: 0,
            last_chat: None,
            last_first_message: None,
            last_screen: Some(Screen::Main),
            window_height: INITIAL_WINDOW_HEIGHT,
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Media,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
            call_rtc: Default::default(),
            media_viewer_open: false,
            video_frame_handle: None,
            selectable_text: Default::default(),
            forward_message_ids: None,
            history_cache: DesktopHistoryCache::default(),
        };
        desktop.sync_message_scroll();
        (dir, desktop)
    }

    fn command_message_ids(commands: &[Command]) -> Vec<MessageId> {
        commands
            .iter()
            .map(|command| match command {
                Command::DownloadThumbnail { message_id, .. } => *message_id,
                _ => panic!("unexpected command"),
            })
            .collect()
    }

    fn pending_thumbnails(desktop: &Desktop, max_id: i32) -> usize {
        let pages = &desktop.app.as_ref().unwrap().main.shared_media.pages;
        pages
            .tabs
            .values()
            .map(|tab| {
                (1..=max_id)
                    .map(MessageId)
                    .filter(|message_id| tab.media.has_pending_thumbnail(*message_id))
                    .count()
            })
            .sum()
    }

    fn deliver_thumbnail(desktop: &mut Desktop, peer_id: PeerId, message_id: MessageId) {
        desktop
            .app
            .as_mut()
            .unwrap()
            .main
            .shared_media
            .pages
            .apply_event(&Event::ThumbnailReady {
                request_id: RequestId(0),
                peer_id,
                message_id,
                path: format!("thumb-{}.jpg", message_id.0),
            });
    }

    #[test]
    fn center_nearest_ids_are_ordered_first() {
        let ordered = order_by_center(vec![
            (240.0, 0, MessageId(1)),
            (12.0, 1, MessageId(2)),
            (12.0, 2, MessageId(3)),
            (90.0, 3, MessageId(4)),
        ]);
        assert_eq!(
            ordered,
            vec![MessageId(2), MessageId(3), MessageId(4), MessageId(1)]
        );
    }

    #[test]
    fn thumbnail_kinds_include_documents_but_not_audio() {
        assert!(is_thumbnail_kind(MediaKind::Photo));
        assert!(is_thumbnail_kind(MediaKind::Document));
        assert!(is_thumbnail_kind(MediaKind::Sticker));
        assert!(!is_thumbnail_kind(MediaKind::Audio));
        assert!(!is_thumbnail_kind(MediaKind::Voice));
    }

    #[test]
    fn info_media_thumbnails_queue_three_at_a_time_and_refill() {
        let (_dir, mut desktop) = desktop_with_media(&[MediaKind::Photo; 7]);
        let peer = PeerId(77);

        let first = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&first),
            vec![MessageId(7), MessageId(6), MessageId(5)]
        );
        assert!(desktop.info_media_thumbnail_commands().is_empty());
        assert_eq!(pending_thumbnails(&desktop, 7), 3);

        deliver_thumbnail(&mut desktop, peer, MessageId(7));
        deliver_thumbnail(&mut desktop, peer, MessageId(6));
        let refill = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&refill),
            vec![MessageId(4), MessageId(3)]
        );
        assert!(desktop.info_media_thumbnail_commands().is_empty());
        assert_eq!(pending_thumbnails(&desktop, 7), 3);

        for message_id in [MessageId(5), MessageId(4), MessageId(3)] {
            deliver_thumbnail(&mut desktop, peer, message_id);
        }
        let tail = desktop.info_media_thumbnail_commands();
        assert_eq!(command_message_ids(&tail), vec![MessageId(2), MessageId(1)]);
    }

    #[test]
    fn failed_info_thumbnail_frees_slot_for_next_item() {
        let (_dir, mut desktop) = desktop_with_media(&[MediaKind::Photo; 4]);
        let peer = PeerId(77);
        let first = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&first),
            vec![MessageId(4), MessageId(3), MessageId(2)]
        );

        desktop
            .app
            .as_mut()
            .unwrap()
            .main
            .shared_media
            .pages
            .apply_event(&Event::ThumbnailFailed {
                request_id: RequestId(0),
                peer_id: peer,
                message_id: MessageId(4),
                retryable: true,
            });

        let refill = desktop.info_media_thumbnail_commands();
        assert_eq!(command_message_ids(&refill), vec![MessageId(1)]);
        assert_eq!(pending_thumbnails(&desktop, 4), 3);
    }

    #[test]
    fn info_grid_thumbnails_survive_stale_cancel_while_tab_visible() {
        let (_dir, mut desktop) = desktop_with_media(&[MediaKind::Photo; 40]);
        let first = desktop.info_media_thumbnail_commands();
        assert_eq!(first.len(), 3);

        desktop.message_scroll.set_scroll_offset(0.0);
        desktop.cancel_stale_thumbnail_requests();
        assert_eq!(pending_thumbnails(&desktop, 40), 3);

        desktop.info_tab = InfoTab::Files;
        desktop.cancel_stale_thumbnail_requests();
        assert_eq!(pending_thumbnails(&desktop, 40), 0);
    }

    #[test]
    fn info_grid_requests_follow_photos_and_videos_tabs() {
        let (_dir, mut desktop) = desktop_with_media(&[
            MediaKind::Photo,
            MediaKind::Video,
            MediaKind::Photo,
            MediaKind::Animation,
        ]);
        let peer = PeerId(77);

        let photos = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&photos),
            vec![MessageId(3), MessageId(1)]
        );
        deliver_thumbnail(&mut desktop, peer, MessageId(3));
        deliver_thumbnail(&mut desktop, peer, MessageId(1));

        desktop.info_tab = InfoTab::Videos;
        let videos = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&videos),
            vec![MessageId(4), MessageId(2)]
        );
    }

    #[test]
    fn info_grid_thumbnails_only_cover_visible_rows() {
        let (_dir, mut desktop) = desktop_with_media(&[MediaKind::Photo; 30]);
        let first = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&first),
            vec![MessageId(30), MessageId(29), MessageId(28)]
        );

        let pages = &mut desktop.app.as_mut().unwrap().main.shared_media.pages;
        pages.scroll_offset = 730.0;
        pages.viewport_height = 99.0 * 2.0;
        desktop.cancel_stale_thumbnail_requests();
        assert_eq!(pending_thumbnails(&desktop, 30), 0);
        desktop.info_tab = InfoTab::Media;
        let scrolled = desktop.info_media_thumbnail_commands();
        assert_eq!(
            command_message_ids(&scrolled),
            vec![MessageId(12), MessageId(11), MessageId(10)]
        );
    }
}
