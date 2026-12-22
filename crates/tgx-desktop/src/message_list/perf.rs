//! Deterministic 10k-message performance fixture for message-list building.

use std::time::{Duration, Instant};

use tgx_core::model::Message;

use crate::chat_list::ChatListState;
use crate::message_list::{MessageListItem, MessageListState};

pub const PERF_MESSAGE_COUNT: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MessageListPerfFixture {
    pub message_count: usize,
    pub visible_items: usize,
    pub estimated_bytes: usize,
    pub build_duration: Duration,
}

pub fn measure_fixture(
    messages: &[Message],
    peers: &ChatListState,
    viewport_height: f32,
) -> MessageListPerfFixture {
    let peer_id = messages
        .first()
        .map(|message| message.peer_id)
        .unwrap_or(tgx_core::model::PeerId(0));
    let start = Instant::now();
    let mut state = MessageListState::new();
    state.select(peer_id);
    state.set_viewport_height(viewport_height);
    state.apply_cached(peer_id, messages.to_vec());
    let items = state.items(peers);
    let build_duration = start.elapsed();
    let visible_items = state.visible_range().len();
    let estimated_bytes = messages
        .iter()
        .map(|message| {
            std::mem::size_of::<Message>()
                + message.text.len()
                + message.entities.len() * std::mem::size_of::<tgx_core::model::MessageEntity>()
        })
        .sum::<usize>()
        + items.len() * std::mem::size_of::<MessageListItem>();
    MessageListPerfFixture {
        message_count: messages.len(),
        visible_items,
        estimated_bytes,
        build_duration,
    }
}
