//! Viewport-centered thumbnail scheduling and stale-request cancellation.

use std::collections::HashSet;
use std::time::Instant;

use iced::Task;
use tgx_core::api::Command;
use tgx_core::model::{MediaKind, MessageId};
use tgx_desktop::message_list::{MediaViewState, MessageListItem};
use tgx_desktop::Screen;

use super::image_cache::PRIORITY_CHAT_BASE;
use super::shimmer::supports_preview;
use super::{Desktop, Message};

const MAX_THUMBNAIL_REQUESTS_PER_TICK: usize = 4;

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

    fn dispatch_thumbnail_commands(&mut self, commands: Vec<Command>) -> Task<Message> {
        if commands.is_empty() {
            return Task::none();
        }
        let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) else {
            if let Some(app) = self.app.as_mut() {
                for command in commands {
                    if let Command::DownloadThumbnail { message_id, .. } = command {
                        app.main
                            .active_media_tracker()
                            .cancel_thumbnail_request(message_id);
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
                        app.main
                            .active_media_tracker()
                            .note_thumbnail_request(message_id, request_id);
                    }
                }
                Err(_) => {
                    if let Some(app) = self.app.as_mut() {
                        app.main.active_media_tracker().on_thumbnail_failed(
                            message_id,
                            None,
                            true,
                            Instant::now(),
                        );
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
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let stale = app
            .main
            .active_media_tracker()
            .take_stale_thumbnail_requests(&keep);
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
        let stale = app
            .main
            .active_media_tracker()
            .take_all_thumbnail_requests();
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
        let commands = self.visible_media_thumbnail_commands();
        self.dispatch_thumbnail_commands(commands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
