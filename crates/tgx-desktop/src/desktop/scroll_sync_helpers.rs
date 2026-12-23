//! Pure helpers for desktop message-list scroll synchronization.

use std::collections::HashMap;

use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::chat_list::{avatar_initials, ChatListState};
use tgx_desktop::message_list::{MediaTracker, MessageBubble, MessageListItem, VirtualList};

use super::chat_cache::ChatScrollMemory;

pub(super) fn build_message_index(items: &[MessageListItem]) -> HashMap<MessageId, usize> {
    let mut index = HashMap::with_capacity(items.len());
    index_items_from(&mut index, items, 0);
    index
}

pub(super) fn index_items_from(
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

pub(super) fn scroll_anchor_row(
    scroll: &VirtualList,
    items: &[MessageListItem],
) -> (Option<MessageId>, f32) {
    let anchor = scroll.anchor();
    let mut index = anchor.index;
    let mut offset = anchor.offset;
    while index < items.len() && item_primary_id(&items[index]).is_none() {
        offset -= scroll.height_for(index);
        index += 1;
    }
    (items.get(index).and_then(item_primary_id), offset)
}

pub(super) fn apply_scroll_memory(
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

pub(super) fn item_primary_id(item: &MessageListItem) -> Option<MessageId> {
    match item {
        MessageListItem::DateSeparator { .. } => None,
        MessageListItem::Service { message_id, .. } => Some(*message_id),
        MessageListItem::Message(bubble) => Some(bubble.message_id),
        MessageListItem::Album { bubbles, .. } => bubbles.first().map(|b| b.message_id),
    }
}

pub(super) fn patch_media_updates(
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

pub(super) fn patch_peer_updates(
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

pub(super) fn first_message_id(items: &[MessageListItem]) -> Option<MessageId> {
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

pub(super) fn last_message_id(items: &[MessageListItem]) -> Option<MessageId> {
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
