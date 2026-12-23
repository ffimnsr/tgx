//! Message-list scroll synchronization: virtual geometry, scroll commands, and
//! actual layout measurements reported by the iced widget tree.

use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::Task;

use tgx_core::model::{MessageId, PeerId, PeerKind};
use tgx_desktop::message_list::{
    append_items, estimated_item_height, MediaTracker, MessageBubble, MessageListItem, VirtualList,
    DEFAULT_MESSAGE_ESTIMATE,
};

use super::{Desktop, Message, MESSAGE_OVERSCAN};

const HISTORY_PRELOAD_SCREENS: f32 = 3.0;

impl Desktop {
    pub(super) fn handle_message_row_measured(
        &mut self,
        peer_id: PeerId,
        revision: u64,
        index: usize,
        height: f32,
    ) -> Task<Message> {
        let Some(app) = self.app.as_ref() else {
            return Task::none();
        };
        if app.main.chat_pane.peer_id != Some(peer_id)
            || app.main.chat_pane.render_revision() != revision
            || index >= self.message_items.len()
        {
            return Task::none();
        }
        if !self.message_scroll.update_measured_height(index, height) {
            return Task::none();
        }
        let at_bottom = self.message_scroll.is_at_bottom();
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.at_bottom = at_bottom;
        }
        self.message_scroll_task()
    }

    pub(super) fn handle_message_viewport_measured(&mut self, height: f32) -> Task<Message> {
        if !self.message_scroll.set_measured_viewport(height) {
            return Task::none();
        }
        let at_bottom = self.message_scroll.is_at_bottom();
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.set_viewport_height(height);
            app.main.chat_pane.at_bottom = at_bottom;
        }
        self.message_scroll_task()
    }

    pub(super) fn handle_scroll_messages(&mut self, offset: f32) -> Task<Message> {
        self.applied_scroll_offset = offset;
        self.message_scroll.set_scroll_offset(offset);
        let current = self.message_scroll.scroll_offset();
        let max_offset = self.message_scroll.max_scroll_offset();
        let at_bottom = current + 24.0 >= max_offset;
        let preload_threshold = self.message_scroll.viewport_height() * HISTORY_PRELOAD_SCREENS;

        let mut command = None;
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.at_bottom = at_bottom;
            if app.main.chat_pane.history_loaded
                && app.main.chat_pane.has_more_older
                && !app.main.chat_pane.loading_older
                && current <= preload_threshold
            {
                command = app.main.load_older_history();
            }
        }
        match command {
            Some(command) => self.dispatch_command(command),
            None => Task::none(),
        }
    }

    pub(super) fn sync_message_scroll(&mut self) {
        let media_updates = match self.app.as_mut() {
            Some(app) => app.main.chat_pane.take_media_updates(),
            None => return,
        };
        let Some(app) = self.app.as_ref() else {
            return;
        };
        let viewport = self.message_scroll.viewport_height();
        let chat = app.main.chat_pane.peer_id;
        let render_revision = app.main.chat_pane.render_revision();
        let non_append_revision = app.main.chat_pane.non_append_revision();
        let peers_revision = app.main.chat_list.peers_revision();
        let message_count = app.main.chat_pane.messages.len();
        let chat_changed = self.last_chat != chat;
        let render_changed = self.last_render_revision != render_revision;
        let peers_changed = self.last_peers_revision != peers_revision;
        if !chat_changed && !render_changed && !peers_changed {
            if !media_updates.is_empty() {
                patch_media_updates(
                    &mut self.message_items,
                    &media_updates,
                    &app.main.chat_pane.media,
                );
            }
            self.apply_message_jump();
            return;
        }
        let show_sender = app
            .main
            .chat_list
            .peer(chat.unwrap_or(PeerId(0)))
            .is_some_and(|peer| matches!(peer.kind, PeerKind::Group | PeerKind::Supergroup));
        if chat_changed {
            let items = app.main.message_items();
            let heights: Vec<f32> = items
                .iter()
                .map(|item| estimated_item_height(item, show_sender))
                .collect();
            self.last_chat = chat;
            self.message_scroll = VirtualList::with_heights(
                heights,
                DEFAULT_MESSAGE_ESTIMATE,
                viewport,
                MESSAGE_OVERSCAN,
            );
            self.message_scroll.scroll_to_bottom();
            self.last_first_message = first_message_id(&items);
            self.message_items = items;
            self.cached_message_count = message_count;
            self.last_render_revision = render_revision;
            self.last_non_append_revision = non_append_revision;
            self.last_peers_revision = peers_revision;
            self.apply_message_jump();
            return;
        }
        let old_item_count = self.message_items.len();
        if render_changed
            && !peers_changed
            && self.last_non_append_revision == non_append_revision
            && self.cached_message_count < message_count
            && append_items(
                &mut self.message_items,
                &app.main.chat_pane,
                &app.main.chat_list,
                self.cached_message_count,
            )
        {
            if old_item_count > 0 {
                let index = old_item_count - 1;
                let height = estimated_item_height(&self.message_items[index], show_sender);
                self.message_scroll.update_height(index, height);
            }
            let new_heights: Vec<f32> = self.message_items[old_item_count..]
                .iter()
                .map(|item| estimated_item_height(item, show_sender))
                .collect();
            self.message_scroll.push_heights(&new_heights);
            if self.message_scroll.item_count() != self.message_items.len() {
                let heights: Vec<f32> = self
                    .message_items
                    .iter()
                    .map(|item| estimated_item_height(item, show_sender))
                    .collect();
                self.message_scroll.set_heights(heights);
            }
            if !media_updates.is_empty() {
                patch_media_updates(
                    &mut self.message_items,
                    &media_updates,
                    &app.main.chat_pane.media,
                );
            }
            if app.main.chat_pane.at_bottom {
                self.message_scroll.scroll_to_bottom();
            }
            self.cached_message_count = message_count;
            self.last_render_revision = render_revision;
            self.last_non_append_revision = non_append_revision;
            self.last_peers_revision = peers_revision;
            self.last_first_message = first_message_id(&self.message_items);
            self.apply_message_jump();
            return;
        }
        let items = app.main.message_items();
        let count = items.len();
        let old_count = self.message_scroll.item_count();
        let old_anchor = self.message_scroll.anchor();
        let old_offset = self.message_scroll.scroll_offset();
        let prepended = if count > old_count {
            self.last_first_message.and_then(|id| {
                items
                    .iter()
                    .position(|item| item.message_ids().contains(&id))
                    .filter(|index| *index > 0)
            })
        } else {
            None
        };
        let heights: Vec<f32> = items
            .iter()
            .map(|item| estimated_item_height(item, show_sender))
            .collect();
        let mut scroll = VirtualList::with_heights(
            heights,
            DEFAULT_MESSAGE_ESTIMATE,
            viewport,
            MESSAGE_OVERSCAN,
        );
        if let Some(shift) = prepended {
            let anchor_index = (old_anchor.index + shift).min(count);
            scroll.set_scroll_offset(scroll.offset_for(anchor_index) + old_anchor.offset);
        } else if count > old_count && app.main.chat_pane.at_bottom {
            scroll.scroll_to_bottom();
        } else {
            scroll.set_scroll_offset(old_offset);
        }
        self.last_first_message = first_message_id(&items);
        self.message_scroll = scroll;
        self.message_items = items;
        self.cached_message_count = message_count;
        self.last_render_revision = render_revision;
        self.last_non_append_revision = non_append_revision;
        self.last_peers_revision = peers_revision;
        self.apply_message_jump();
    }

    pub(super) fn chat_viewport(&self) -> f32 {
        (self.window_height.saturating_sub(72)).max(120) as f32
    }

    pub(super) fn message_viewport(&self) -> f32 {
        (self.window_height.saturating_sub(124)).max(120) as f32
    }

    pub(crate) fn message_scroll_task(&mut self) -> Task<Message> {
        let target = self.message_scroll.scroll_offset();
        if (target - self.applied_scroll_offset).abs() <= 0.5 {
            return Task::none();
        }
        self.applied_scroll_offset = target;
        scroll_to::<Message>(
            tgx_desktop::widgets::virtual_list::id(),
            AbsoluteOffset {
                x: None,
                y: Some(target),
            },
        )
    }
}

fn patch_media_updates(
    items: &mut [MessageListItem],
    message_ids: &[MessageId],
    media: &MediaTracker,
) {
    for item in items {
        match item {
            MessageListItem::Message(bubble) => {
                patch_bubble_media(bubble, message_ids, media);
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    patch_bubble_media(bubble, message_ids, media);
                }
            }
            MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => {}
        }
    }
}

fn patch_bubble_media(bubble: &mut MessageBubble, message_ids: &[MessageId], media: &MediaTracker) {
    if bubble.media.is_none() || !message_ids.contains(&bubble.message_id) {
        return;
    }
    if let Some(state) = media.get(bubble.message_id) {
        bubble.media = Some(state.clone());
    }
}

fn first_message_id(items: &[MessageListItem]) -> Option<MessageId> {
    for item in items {
        match item {
            MessageListItem::DateSeparator { .. } => {}
            MessageListItem::Service { message_id, .. } => return Some(*message_id),
            MessageListItem::Message(bubble) => return Some(bubble.message_id),
            MessageListItem::Album { bubbles, .. } => {
                if let Some(bubble) = bubbles.first() {
                    return Some(bubble.message_id);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::Message as CoreMessage;
    use tgx_desktop::{App, Screen};

    use crate::desktop::{DesktopPaths, InfoTab, INITIAL_WINDOW_HEIGHT};

    fn desktop_with_messages(peer_id: PeerId, count: usize) -> Desktop {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = Screen::Main;
        app.main.chat_pane.select(peer_id);
        for id in 1..=count {
            app.main.chat_pane.upsert_message(CoreMessage {
                id: MessageId(id as i32),
                peer_id,
                sender_id: None,
                date: 1_700_000_000 + id as i64,
                edit_date: None,
                text: format!("message {id}"),
                entities: Vec::new(),
                media: None,
                reply_to_message_id: None,
                grouped_id: None,
                forward_from: None,
                outbound: false,
                service: None,
                reactions: Vec::new(),
                send_state: tgx_core::model::SendState::Sent,
                local_id: None,
            });
        }
        Desktop {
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
            last_render_revision: 0,
            last_non_append_revision: 0,
            last_peers_revision: 0,
            cached_message_count: 0,
            applied_scroll_offset: 0.0,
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
            media_viewer_open: false,
            video_frame_handle: None,
            select_text_editor: None,
            forward_message_ids: None,
        }
    }

    #[test]
    fn measured_viewport_and_rows_keep_chat_pinned_to_bottom() {
        let peer_id = PeerId(77);
        let mut desktop = desktop_with_messages(peer_id, 40);
        desktop.sync_message_scroll();
        assert!(desktop.message_scroll.scroll_offset() > 0.0);

        let _ = desktop.handle_message_viewport_measured(300.0);
        assert_eq!(desktop.message_scroll.viewport_height(), 300.0);
        assert!(desktop.message_scroll.is_at_bottom());
        let app = desktop.app().unwrap();
        assert_eq!(app.main.chat_pane.scroll.viewport_height(), 300.0);
        assert!(app.main.chat_pane.at_bottom);

        let revision = desktop.app().unwrap().main.chat_pane.render_revision();
        let index = desktop.message_scroll.visible_range().start;
        let _ = desktop.handle_message_row_measured(peer_id, revision, index, 140.0);
        assert_eq!(desktop.message_scroll.height_for(index), 140.0);
        assert!(desktop.message_scroll.is_at_bottom());

        let before = desktop.message_scroll.height_for(index);
        let _ = desktop.handle_message_row_measured(peer_id, revision + 1, index, 10.0);
        assert_eq!(desktop.message_scroll.height_for(index), before);
    }
}
