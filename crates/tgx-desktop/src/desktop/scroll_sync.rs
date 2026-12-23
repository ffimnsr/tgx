//! Message-list scroll synchronization: virtual geometry, scroll commands,
//! O(1) in-place media/peer patching, prepend height preservation, and actual
//! layout measurements reported by the iced widget tree.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::Task;

use tgx_core::api::HistoryDirection;
use tgx_core::model::{MessageId, PeerId, PeerKind};
use tgx_desktop::chat_list::{avatar_initials, ChatListState};
use tgx_desktop::message_list::{
    append_items, average_row_height, compute_trim_plan, estimated_item_height, partial_page_limit,
    should_preload_newer, should_preload_older, MediaTracker, MessageBubble, MessageListItem,
    VirtualList, DEFAULT_MESSAGE_ESTIMATE,
};

use super::chat_cache::ChatScrollMemory;
use super::{Desktop, Message, MESSAGE_OVERSCAN};

const SCROLL_THUMB_DEBOUNCE: Duration = Duration::from_millis(120);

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
        let changed = self.message_scroll.update_measured_height(index, height);
        if !changed {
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
        let is_programmatic_echo = (offset - self.applied_scroll_offset).abs() <= 1.5;
        let prev_offset = self.applied_scroll_offset;
        self.applied_scroll_offset = offset;
        self.message_scroll.set_scroll_offset(offset);
        if is_programmatic_echo {
            return Task::none();
        }
        self.scroll_thumb_deadline = Some(Instant::now() + SCROLL_THUMB_DEBOUNCE);

        let scrolling_up = offset < prev_offset;
        let scrolling_down = offset > prev_offset;
        let current = self.message_scroll.scroll_offset();
        let max_offset = self.message_scroll.max_scroll_offset();
        let viewport = self.message_scroll.viewport_height();
        let total = self.message_scroll.total_height();
        let page_limit = partial_page_limit(viewport, average_row_height(&self.message_scroll));

        let mut commands = Vec::new();
        if let Some(app) = self.app.as_mut() {
            let at_bottom = !app.main.chat_pane.has_more_newer && current + 24.0 >= max_offset;
            app.main.chat_pane.at_bottom = at_bottom;
            if app.main.chat_pane.history_loaded {
                if scrolling_up
                    && app.main.chat_pane.has_more_older
                    && !app.main.chat_pane.loading_older
                    && should_preload_older(current, viewport)
                {
                    if let Some(cmd) = app
                        .main
                        .chat_pane
                        .history_page_command_with_limit(HistoryDirection::Older, page_limit)
                    {
                        commands.push(cmd);
                    }
                }
                if scrolling_down
                    && app.main.chat_pane.has_more_newer
                    && !app.main.chat_pane.loading_newer
                    && should_preload_newer(current, total, viewport)
                {
                    if let Some(cmd) = app
                        .main
                        .chat_pane
                        .history_page_command_with_limit(HistoryDirection::Newer, page_limit)
                    {
                        commands.push(cmd);
                    }
                }
            }
        }
        if commands.is_empty() {
            Task::none()
        } else {
            Task::batch(
                commands
                    .into_iter()
                    .map(|cmd| self.dispatch_command(cmd))
                    .collect::<Vec<_>>(),
            )
        }
    }

    pub(super) fn sync_message_scroll(&mut self) {
        let (media_updates, peer_updates) = match self.app.as_mut() {
            Some(app) => (
                app.main.chat_pane.take_media_updates(),
                app.main.chat_list.take_peer_updates(),
            ),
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
        let pending_scroll = if chat_changed {
            None
        } else {
            chat.and_then(|peer_id| self.history_cache.pending_scroll(peer_id))
        };

        // Fast path: patch media states and peer avatars/names in place without
        // rebuilding `message_items` or discarding measured row heights.
        if !chat_changed && !render_changed {
            if !media_updates.is_empty() {
                patch_media_updates(
                    &mut self.message_items,
                    &self.message_index,
                    &media_updates,
                    &app.main.chat_pane.media,
                );
            }
            if !peer_updates.is_empty() {
                patch_peer_updates(&mut self.message_items, &peer_updates, &app.main.chat_list);
            }
            self.last_peers_revision = peers_revision;
            self.apply_message_jump();
            return;
        }

        let show_sender = app
            .main
            .chat_list
            .peer(chat.unwrap_or(PeerId(0)))
            .is_some_and(|peer| matches!(peer.kind, PeerKind::Group | PeerKind::Supergroup));
        if chat_changed {
            if let Some(previous_chat) = self.last_chat {
                if let Some(memory) = self.capture_chat_scroll_memory() {
                    self.history_cache.remember_scroll(previous_chat, memory);
                }
            }
            if let Some(peer_id) = chat {
                self.history_cache.mark_scroll_pending(peer_id);
            }
            let pending_scroll =
                chat.and_then(|peer_id| self.history_cache.pending_scroll(peer_id));
            let items = app.main.message_items();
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
            let mut restore_applied = true;
            let mut restore_pending = false;
            if let Some(memory) = pending_scroll {
                restore_applied = apply_scroll_memory(&mut scroll, &items, memory);
                if restore_applied {
                    if let Some(peer_id) = chat {
                        self.history_cache.finish_scroll_restore(peer_id);
                    }
                } else {
                    restore_pending = true;
                }
            }
            if restore_applied && pending_scroll.is_none() {
                scroll.scroll_to_bottom();
            }
            self.last_chat = chat;
            self.message_scroll = scroll;
            self.last_first_message = first_message_id(&items);
            self.message_index = build_message_index(&items);
            self.message_items = items;
            self.cached_message_count = message_count;
            self.last_render_revision = render_revision;
            self.last_non_append_revision = non_append_revision;
            self.last_peers_revision = peers_revision;
            let at_bottom = !restore_pending
                && !app.main.chat_pane.has_more_newer
                && self.message_scroll.is_at_bottom();
            if let Some(app) = self.app.as_mut() {
                app.main.chat_pane.at_bottom = at_bottom;
            }
            self.apply_message_jump();
            return;
        }
        let old_item_count = self.message_items.len();
        if pending_scroll.is_none()
            && render_changed
            && self.last_non_append_revision == non_append_revision
            && self.cached_message_count < message_count
            && append_items(
                &mut self.message_items,
                &app.main.chat_pane,
                &app.main.chat_list,
                self.cached_message_count,
            )
        {
            let was_at_bottom = self.message_scroll.is_at_bottom();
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
            index_items_from(
                &mut self.message_index,
                &self.message_items,
                old_item_count.saturating_sub(1),
            );
            if !media_updates.is_empty() {
                patch_media_updates(
                    &mut self.message_items,
                    &self.message_index,
                    &media_updates,
                    &app.main.chat_pane.media,
                );
            }
            if !peer_updates.is_empty() {
                patch_peer_updates(&mut self.message_items, &peer_updates, &app.main.chat_list);
            }
            if was_at_bottom {
                self.message_scroll.scroll_to_bottom();
            }
            self.cached_message_count = message_count;
            self.last_render_revision = render_revision;
            self.last_non_append_revision = non_append_revision;
            self.last_peers_revision = peers_revision;
            self.last_first_message = first_message_id(&self.message_items);
            let at_bottom =
                !app.main.chat_pane.has_more_newer && self.message_scroll.is_at_bottom();
            if let Some(app) = self.app.as_mut() {
                app.main.chat_pane.at_bottom = at_bottom;
            }
            self.trim_message_window_if_needed();
            self.apply_message_jump();
            return;
        }

        // Structural rebuild (history prepend, edit, delete, reactions):
        // preserve previously measured row heights for unchanged items so
        // scrolling older history never bounces back to rough estimates.
        let items = app.main.message_items();
        let count = items.len();
        let old_count = self.message_scroll.item_count();
        let old_anchor = self.message_scroll.anchor();
        let old_offset = self.message_scroll.scroll_offset();
        let old_at_bottom = self.message_scroll.is_at_bottom();
        let (old_anchor_id, old_anchor_offset) =
            scroll_anchor_row(&self.message_scroll, &self.message_items);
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
        let heights: Vec<f32> = if let Some(shift) = prepended {
            let suffix_aligned = count.saturating_sub(shift) == old_count;
            if suffix_aligned {
                items
                    .iter()
                    .enumerate()
                    .map(|(idx, item)| {
                        if idx >= shift {
                            self.message_scroll.height_for(idx - shift)
                        } else {
                            estimated_item_height(item, show_sender)
                        }
                    })
                    .collect()
            } else {
                let mut existing_by_msg = HashMap::with_capacity(self.message_items.len());
                for (old_idx, old_item) in self.message_items.iter().enumerate() {
                    if let Some(id) = item_primary_id(old_item) {
                        existing_by_msg.insert(id, self.message_scroll.height_for(old_idx));
                    }
                }
                items
                    .iter()
                    .map(|item| {
                        item_primary_id(item)
                            .and_then(|id| existing_by_msg.get(&id).copied())
                            .unwrap_or_else(|| estimated_item_height(item, show_sender))
                    })
                    .collect()
            }
        } else {
            let mut existing_by_msg = HashMap::with_capacity(self.message_items.len());
            for (old_idx, old_item) in self.message_items.iter().enumerate() {
                if let Some(id) = item_primary_id(old_item) {
                    existing_by_msg.insert(id, self.message_scroll.height_for(old_idx));
                }
            }
            items
                .iter()
                .map(|item| {
                    item_primary_id(item)
                        .and_then(|id| existing_by_msg.get(&id).copied())
                        .unwrap_or_else(|| estimated_item_height(item, show_sender))
                })
                .collect()
        };
        let mut scroll = VirtualList::with_heights(
            heights,
            DEFAULT_MESSAGE_ESTIMATE,
            viewport,
            MESSAGE_OVERSCAN,
        );
        let mut restore_pending = false;
        if let Some(memory) = pending_scroll {
            if apply_scroll_memory(&mut scroll, &items, memory) {
                if let Some(peer_id) = chat {
                    self.history_cache.finish_scroll_restore(peer_id);
                }
            } else {
                restore_pending = true;
                scroll.set_scroll_offset(old_offset);
            }
        } else if let Some(shift) = prepended {
            let anchored = old_anchor_id.and_then(|id| {
                items
                    .iter()
                    .position(|item| item.message_ids().contains(&id))
                    .map(|index| scroll.offset_for(index) + old_anchor_offset)
            });
            if let Some(offset) = anchored {
                scroll.set_scroll_offset(offset);
            } else {
                let anchor_index = (old_anchor.index + shift).min(count);
                scroll.set_scroll_offset(scroll.offset_for(anchor_index) + old_anchor.offset);
            }
        } else if count > old_count && old_at_bottom {
            scroll.scroll_to_bottom();
        } else {
            scroll.set_scroll_offset(old_offset);
        }
        self.last_first_message = first_message_id(&items);
        self.message_scroll = scroll;
        self.message_index = build_message_index(&items);
        self.message_items = items;
        self.cached_message_count = message_count;
        self.last_render_revision = render_revision;
        self.last_non_append_revision = non_append_revision;
        self.last_peers_revision = peers_revision;
        let at_bottom = !restore_pending
            && !app.main.chat_pane.has_more_newer
            && self.message_scroll.is_at_bottom();
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.at_bottom = at_bottom;
        }
        self.trim_message_window_if_needed();
        self.apply_message_jump();
    }

    fn capture_chat_scroll_memory(&self) -> Option<ChatScrollMemory> {
        if self.message_items.is_empty() {
            return None;
        }
        let at_bottom = self.message_scroll.is_at_bottom();
        let absolute_offset = self.message_scroll.scroll_offset();
        if at_bottom {
            return Some(ChatScrollMemory {
                anchor_message_id: None,
                anchor_offset: 0.0,
                absolute_offset,
                at_bottom: true,
            });
        }
        let (anchor_message_id, anchor_offset) =
            scroll_anchor_row(&self.message_scroll, &self.message_items);
        Some(ChatScrollMemory {
            anchor_message_id,
            anchor_offset,
            absolute_offset,
            at_bottom: false,
        })
    }

    /// Prune far-away items outside the `6x` viewport sliding window (when total
    /// height exceeds `8x` viewport) in lockstep across `message_items`,
    /// `VirtualList`, `message_index`, and `chat_pane.messages` with zero
    /// rebuilds and exact scroll-offset compensation.
    pub(super) fn trim_message_window_if_needed(&mut self) -> bool {
        let at_bottom = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.chat_pane.at_bottom && !app.main.chat_pane.has_more_newer);
        let mut plan = compute_trim_plan(&self.message_scroll, at_bottom);
        if plan.is_empty() {
            return false;
        }
        let len = self.message_items.len();
        if plan.trim_head + plan.trim_tail >= len {
            return false;
        }
        // Avoid leaving a trailing orphan date separator when trimming the tail.
        while plan.trim_tail > 0
            && len - plan.trim_tail > plan.trim_head + 1
            && matches!(
                self.message_items[len - plan.trim_tail - 1],
                MessageListItem::DateSeparator { .. }
            )
        {
            plan.trim_tail += 1;
        }
        let kept_start = plan.trim_head;
        let kept_end = len - plan.trim_tail;
        let kept = &self.message_items[kept_start..kept_end];
        let min_keep_id = if plan.trim_head > 0 {
            first_message_id(kept)
        } else {
            None
        };
        let max_keep_id = if plan.trim_tail > 0 {
            last_message_id(kept)
        } else {
            None
        };
        if plan.trim_head > 0 && min_keep_id.is_none() {
            return false;
        }
        if plan.trim_tail > 0 && max_keep_id.is_none() {
            return false;
        }

        if plan.trim_tail > 0 {
            self.message_items.truncate(kept_end);
        }
        if plan.trim_head > 0 {
            self.message_items.drain(0..plan.trim_head);
        }
        let _removed_head_px = self
            .message_scroll
            .trim_range(plan.trim_head, plan.trim_tail);
        self.message_index = build_message_index(&self.message_items);
        self.last_first_message = first_message_id(&self.message_items);
        if let Some(app) = self.app.as_mut() {
            app.main
                .chat_pane
                .trim_to_message_bounds(min_keep_id, max_keep_id);
            self.cached_message_count = app.main.chat_pane.messages.len();
            if app.main.chat_pane.has_more_newer {
                app.main.chat_pane.at_bottom = false;
            }
        }
        true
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
        self.emit_message_scroll_to(target)
    }

    /// Re-send the current scroll offset after an overlay replaces and then
    /// remounts the chat scrollable subtree, whose fresh widget state starts at 0.
    pub(crate) fn force_message_scroll_restore(&mut self) -> Task<Message> {
        let target = self.message_scroll.scroll_offset();
        self.emit_message_scroll_to(target)
    }

    fn emit_message_scroll_to(&mut self, target: f32) -> Task<Message> {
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

fn build_message_index(items: &[MessageListItem]) -> HashMap<MessageId, usize> {
    let mut index = HashMap::with_capacity(items.len());
    index_items_from(&mut index, items, 0);
    index
}

fn index_items_from(
    index: &mut HashMap<MessageId, usize>,
    items: &[MessageListItem],
    start: usize,
) {
    for (idx, item) in items.iter().enumerate().skip(start) {
        match item {
            MessageListItem::DateSeparator { .. } => {}
            MessageListItem::Service { message_id, .. } => {
                index.insert(*message_id, idx);
            }
            MessageListItem::Message(bubble) => {
                index.insert(bubble.message_id, idx);
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    index.insert(bubble.message_id, idx);
                }
            }
        }
    }
}

fn scroll_anchor_row(scroll: &VirtualList, items: &[MessageListItem]) -> (Option<MessageId>, f32) {
    let anchor = scroll.anchor();
    let mut index = anchor.index;
    let mut offset = anchor.offset;
    while index < items.len() && item_primary_id(&items[index]).is_none() {
        offset -= scroll.height_for(index);
        index += 1;
    }
    (items.get(index).and_then(item_primary_id), offset)
}

fn apply_scroll_memory(
    scroll: &mut VirtualList,
    items: &[MessageListItem],
    memory: ChatScrollMemory,
) -> bool {
    if memory.at_bottom {
        scroll.scroll_to_bottom();
        return true;
    }
    if items.is_empty() {
        return false;
    }
    if let Some(message_id) = memory.anchor_message_id {
        if let Some(index) = items
            .iter()
            .position(|item| item.message_ids().contains(&message_id))
        {
            scroll.set_scroll_offset(scroll.offset_for(index) + memory.anchor_offset);
            return true;
        }
    }
    scroll.set_scroll_offset(memory.absolute_offset);
    true
}

fn item_primary_id(item: &MessageListItem) -> Option<MessageId> {
    match item {
        MessageListItem::DateSeparator { .. } => None,
        MessageListItem::Service { message_id, .. } => Some(*message_id),
        MessageListItem::Message(bubble) => Some(bubble.message_id),
        MessageListItem::Album { bubbles, .. } => bubbles.first().map(|b| b.message_id),
    }
}

fn patch_media_updates(
    items: &mut [MessageListItem],
    message_index: &HashMap<MessageId, usize>,
    message_ids: &[MessageId],
    media: &MediaTracker,
) {
    for &message_id in message_ids {
        let Some(&idx) = message_index.get(&message_id) else {
            continue;
        };
        let Some(item) = items.get_mut(idx) else {
            continue;
        };
        match item {
            MessageListItem::Message(bubble) if bubble.message_id == message_id => {
                patch_bubble_media(bubble, media);
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    if bubble.message_id == message_id {
                        patch_bubble_media(bubble, media);
                    }
                }
            }
            _ => {}
        }
    }
}

fn patch_bubble_media(bubble: &mut MessageBubble, media: &MediaTracker) {
    if bubble.media.is_none() {
        return;
    }
    if let Some(state) = media.get(bubble.message_id) {
        bubble.media = Some(state.clone());
    }
}

fn patch_peer_updates(
    items: &mut [MessageListItem],
    peer_ids: &[PeerId],
    chat_list: &ChatListState,
) {
    if peer_ids.is_empty() {
        return;
    }
    for item in items {
        match item {
            MessageListItem::Message(bubble) => {
                patch_bubble_peer(bubble, peer_ids, chat_list);
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    patch_bubble_peer(bubble, peer_ids, chat_list);
                }
            }
            MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => {}
        }
    }
}

fn patch_bubble_peer(bubble: &mut MessageBubble, peer_ids: &[PeerId], chat_list: &ChatListState) {
    if !peer_ids.contains(&bubble.header.sender_id) {
        return;
    }
    let Some(peer) = chat_list.peer(bubble.header.sender_id) else {
        return;
    };
    if !peer.display_name.trim().is_empty() && bubble.header.sender_name != peer.display_name {
        bubble.header.sender_name = peer.display_name.clone();
        bubble.header.avatar_initials = avatar_initials(&peer.display_name);
    }
    if peer.avatar_ref != bubble.header.avatar_path {
        bubble.header.avatar_path = peer.avatar_ref.clone();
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

fn last_message_id(items: &[MessageListItem]) -> Option<MessageId> {
    for item in items.iter().rev() {
        match item {
            MessageListItem::DateSeparator { .. } => {}
            MessageListItem::Service { message_id, .. } => return Some(*message_id),
            MessageListItem::Message(bubble) => return Some(bubble.message_id),
            MessageListItem::Album { bubbles, .. } => {
                if let Some(bubble) = bubbles.last() {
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
    use tgx_core::model::{Message as CoreMessage, Peer};
    use tgx_desktop::{App, Screen};

    use crate::desktop::{DesktopPaths, InfoTab, INITIAL_WINDOW_HEIGHT};

    fn push_peer_messages(app: &mut App, peer_id: PeerId, ids: std::ops::RangeInclusive<i32>) {
        for id in ids {
            app.main.chat_pane.upsert_message(CoreMessage {
                id: MessageId(id),
                peer_id,
                sender_id: Some(PeerId(500)),
                date: 1_700_000_000 + i64::from(id),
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
    }

    fn desktop_with_messages(peer_id: PeerId, count: usize) -> Desktop {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = Screen::Main;
        app.main.chat_pane.select(peer_id);
        push_peer_messages(&mut app, peer_id, 1..=count as i32);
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
            message_index: HashMap::new(),
            last_render_revision: 0,
            last_non_append_revision: 0,
            last_peers_revision: 0,
            cached_message_count: 0,
            applied_scroll_offset: 0.0,
            scroll_thumb_deadline: None,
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
            history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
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

    #[test]
    fn peer_updated_patches_avatar_in_place_without_wiping_measured_heights() {
        let peer_id = PeerId(77);
        let mut desktop = desktop_with_messages(peer_id, 10);
        desktop.sync_message_scroll();

        let revision = desktop.app().unwrap().main.chat_pane.render_revision();
        let measured_idx = 2;
        let _ = desktop.handle_message_row_measured(peer_id, revision, measured_idx, 185.0);
        assert_eq!(desktop.message_scroll.height_for(measured_idx), 185.0);

        // Background avatar download finishes for sender PeerId(500).
        desktop.app.as_mut().unwrap().main.chat_list.apply_event(
            &tgx_core::api::Event::PeerUpdated {
                peer: Peer {
                    id: PeerId(500),
                    kind: PeerKind::User,
                    display_name: "Alice".to_string(),
                    username: Some("alice".to_string()),
                    phone: None,
                    avatar_ref: Some("avatars/500.jpg".to_string()),
                },
            },
        );
        desktop.sync_message_scroll();

        // Measured height survived (no full rebuild) and bubble header updated in place.
        assert_eq!(desktop.message_scroll.height_for(measured_idx), 185.0);
        let first_bubble = desktop
            .message_items()
            .iter()
            .find_map(|item| match item {
                MessageListItem::Message(bubble) => Some(bubble),
                _ => None,
            })
            .expect("bubble");
        assert_eq!(first_bubble.header.sender_name, "Alice");
        assert_eq!(
            first_bubble.header.avatar_path.as_deref(),
            Some("avatars/500.jpg")
        );
    }

    #[test]
    fn switching_chat_restores_remembered_scroll_anchor_across_new_updates() {
        let peer_a = PeerId(77);
        let peer_b = PeerId(78);
        let mut desktop = desktop_with_messages(peer_a, 60);
        desktop.sync_message_scroll();
        desktop.message_scroll.set_scroll_offset(420.0);
        let before = desktop.message_scroll.anchor();
        let before_id = item_primary_id(&desktop.message_items[before.index]).expect("anchor row");

        desktop.app.as_mut().unwrap().main.chat_pane.select(peer_b);
        push_peer_messages(desktop.app.as_mut().unwrap(), peer_b, 1..=30);
        desktop.sync_message_scroll();
        assert!(desktop.message_scroll.is_at_bottom());

        // Returning to A with newer messages appended keeps the old reading anchor.
        desktop.app.as_mut().unwrap().main.chat_pane.select(peer_a);
        push_peer_messages(desktop.app.as_mut().unwrap(), peer_a, 1..=65);
        desktop.sync_message_scroll();
        let after = desktop.message_scroll.anchor();
        assert_eq!(
            item_primary_id(&desktop.message_items[after.index]),
            Some(before_id)
        );
        assert!((after.offset - before.offset).abs() < 0.01);
        assert!(!desktop.app().unwrap().main.chat_pane.at_bottom);

        // Prepending an older day must not shift the remembered anchor.
        for (id, date) in [(-2, 1_699_000_000_i64), (-1, 1_699_000_001)] {
            desktop
                .app
                .as_mut()
                .unwrap()
                .main
                .chat_pane
                .upsert_message(CoreMessage {
                    id: MessageId(id),
                    peer_id: peer_a,
                    sender_id: Some(PeerId(500)),
                    date,
                    edit_date: None,
                    text: format!("older {id}"),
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
        desktop.sync_message_scroll();
        let after_prepend = desktop.message_scroll.anchor();
        assert_eq!(
            item_primary_id(&desktop.message_items[after_prepend.index]),
            Some(before_id)
        );
        assert!((after_prepend.offset - before.offset).abs() < 0.01);
    }

    #[test]
    fn prepending_older_history_preserves_measured_heights() {
        let peer_id = PeerId(77);
        let mut desktop = desktop_with_messages(peer_id, 10);
        desktop.sync_message_scroll();

        let revision = desktop.app().unwrap().main.chat_pane.render_revision();
        let target_idx = desktop
            .message_items()
            .iter()
            .position(
                |item| matches!(item, MessageListItem::Message(b) if b.message_id == MessageId(5)),
            )
            .expect("msg 5");
        let _ = desktop.handle_message_row_measured(peer_id, revision, target_idx, 212.0);
        assert_eq!(desktop.message_scroll.height_for(target_idx), 212.0);

        // Prepend older messages on an earlier day so new items shift msg 5 down.
        let older = vec![CoreMessage {
            id: MessageId(-1),
            peer_id,
            sender_id: None,
            date: 1_699_000_000,
            edit_date: None,
            text: "older 1".into(),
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
        }];
        desktop
            .app
            .as_mut()
            .unwrap()
            .main
            .chat_pane
            .apply_history_page_has_more(peer_id, older, true);
        desktop.sync_message_scroll();

        let shifted_idx = desktop
            .message_items()
            .iter()
            .position(
                |item| matches!(item, MessageListItem::Message(b) if b.message_id == MessageId(5)),
            )
            .expect("shifted msg 5");
        assert!(shifted_idx > target_idx);
        assert_eq!(desktop.message_scroll.height_for(shifted_idx), 212.0);
    }
}
