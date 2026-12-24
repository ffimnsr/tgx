//! Comment-thread virtual-list synchronization, scroll measurement, and
//! programmatic scroll restoration for the active comments pane.

use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::Task;

use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::message_list::{
    estimated_item_height, MessageListItem, VirtualList, DEFAULT_MESSAGE_ESTIMATE,
};

use super::{Desktop, Message, MESSAGE_OVERSCAN};

impl Desktop {
    pub(super) fn reset_comments_scroll(&mut self) {
        let viewport = self.message_scroll.viewport_height();
        self.comment_scroll =
            VirtualList::estimated(0, DEFAULT_MESSAGE_ESTIMATE, viewport, MESSAGE_OVERSCAN);
        self.comment_items.clear();
        self.last_comment_revision = 0;
        self.last_comment_origin = None;
        self.last_comment_peers_revision = 0;
        self.applied_comment_scroll_offset = 0.0;
        self.comment_scroll_targets.clear();
        self.comment_stick_bottom = true;
    }

    pub(super) fn sync_comments_scroll(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let main = &mut app.main;
        let Some(thread) = main.comments.as_mut() else {
            self.last_comment_origin = None;
            return;
        };

        let origin = (thread.origin_peer_id, thread.origin_message_id);
        let revision = thread.list.render_revision();
        let peers_revision = main.chat_list.peers_revision();
        let media_changed = !thread.list.take_media_updates().is_empty();
        let origin_changed = self.last_comment_origin != Some(origin);
        let render_changed = self.last_comment_revision != revision;
        let peers_changed = self.last_comment_peers_revision != peers_revision;

        if !origin_changed && !render_changed && !peers_changed && !media_changed {
            return;
        }

        let items = thread.list.items(&main.chat_list);
        let heights: Vec<f32> = items
            .iter()
            .map(|item| estimated_item_height(item, true))
            .collect();
        let old_offset = self.comment_scroll.scroll_offset();
        let old_first = first_comment_id(&self.comment_items);
        let old_at_bottom = self.comment_stick_bottom || self.comment_scroll.is_at_bottom();
        let was_empty = self.comment_items.is_empty();
        let viewport = self.comment_scroll.viewport_height();

        let mut scroll = VirtualList::with_heights(
            heights.clone(),
            DEFAULT_MESSAGE_ESTIMATE,
            viewport,
            MESSAGE_OVERSCAN,
        );
        if origin_changed {
            scroll.scroll_to_bottom();
            self.applied_comment_scroll_offset = 0.0;
            self.comment_scroll_targets.clear();
            self.comment_stick_bottom = true;
        } else if was_empty || old_at_bottom {
            scroll.scroll_to_bottom();
        } else if let Some(previous_first) = old_first {
            if let Some(index) = items
                .iter()
                .position(|item| item.message_ids().contains(&previous_first))
            {
                let shift: f32 = heights[..index].iter().sum();
                scroll.set_scroll_offset(old_offset + shift);
            } else {
                scroll.set_scroll_offset(old_offset);
            }
        } else {
            scroll.set_scroll_offset(old_offset);
        }

        self.comment_scroll = scroll;
        self.comment_items = items;
        self.last_comment_revision = revision;
        self.last_comment_origin = Some(origin);
        self.last_comment_peers_revision = peers_revision;
    }

    pub(super) fn handle_comment_row_measured(
        &mut self,
        peer_id: PeerId,
        revision: u64,
        index: usize,
        height: f32,
    ) -> Task<Message> {
        let Some(thread) = self.app.as_ref().and_then(|app| app.main.comments.as_ref()) else {
            return Task::none();
        };
        let comment_peer = thread.discussion_peer_id.unwrap_or(thread.origin_peer_id);
        if comment_peer != peer_id
            || thread.list.render_revision() != revision
            || index >= self.comment_items.len()
        {
            return Task::none();
        }
        if !self.comment_scroll.update_measured_height(index, height) {
            return Task::none();
        }
        if self.comment_stick_bottom {
            self.comment_scroll.scroll_to_bottom();
        }
        self.comment_scroll_task()
    }

    pub(super) fn handle_comment_viewport_measured(&mut self, height: f32) -> Task<Message> {
        if !self.comment_scroll.set_measured_viewport(height) {
            return Task::none();
        }
        if let Some(thread) = self.app.as_mut().and_then(|app| app.main.comments.as_mut()) {
            thread.list.set_viewport_height(height);
        }
        if self.comment_stick_bottom {
            self.comment_scroll.scroll_to_bottom();
        }
        self.comment_scroll_task()
    }

    pub(super) fn handle_scroll_comments(&mut self, offset: f32) -> Task<Message> {
        let stored = self.comment_scroll.scroll_offset();
        // A freshly mounted scrollable reports offset 0 before the programmatic
        // scroll to the newest comment lands; ignore it while pinned to bottom.
        if self.comment_stick_bottom && offset <= 1.0 && stored > 1.0 {
            return self.force_comment_scroll_restore();
        }
        // While pinned to the bottom, layout/row-measure updates move the real
        // bottom faster than the scrollable reports offsets back. Any offset at
        // or past the stored target is a programmatic echo, not a user scroll up.
        if self.comment_stick_bottom && offset + 24.0 >= stored {
            self.applied_comment_scroll_offset = offset;
            return self.comment_scroll_task();
        }
        let is_programmatic_echo = (offset - self.applied_comment_scroll_offset).abs() <= 1.5;
        if !is_programmatic_echo
            && self
                .comment_scroll_targets
                .iter()
                .any(|target| (offset - *target).abs() <= 1.5)
        {
            return Task::none();
        }
        self.applied_comment_scroll_offset = offset;
        self.comment_scroll.set_scroll_offset(offset);
        if is_programmatic_echo {
            return Task::none();
        }
        self.comment_scroll_targets.clear();
        self.comment_stick_bottom = self.comment_scroll.is_at_bottom();
        if offset <= 24.0 {
            if let Some(thread) = self.app.as_mut().and_then(|app| app.main.comments.as_mut()) {
                if let Some(command) = thread.older_command() {
                    return self.dispatch_command(command);
                }
            }
        }
        Task::none()
    }

    pub(super) fn comment_scroll_task(&mut self) -> Task<Message> {
        let target = self.comment_scroll.scroll_offset();
        if (target - self.applied_comment_scroll_offset).abs() <= 0.5 {
            return Task::none();
        }
        self.emit_comment_scroll_to(target)
    }

    pub(super) fn force_comment_scroll_restore(&mut self) -> Task<Message> {
        let target = self.comment_scroll.scroll_offset();
        self.emit_comment_scroll_to(target)
    }

    fn emit_comment_scroll_to(&mut self, target: f32) -> Task<Message> {
        self.applied_comment_scroll_offset = target;
        self.comment_scroll_targets.push(target);
        if self.comment_scroll_targets.len() > 32 {
            self.comment_scroll_targets.remove(0);
        }
        scroll_to::<Message>(
            tgx_desktop::widgets::virtual_list::id(),
            AbsoluteOffset {
                x: None,
                y: Some(target),
            },
        )
    }
}

fn first_comment_id(items: &[MessageListItem]) -> Option<MessageId> {
    items
        .first()
        .and_then(|item| item.message_ids().into_iter().next())
}
