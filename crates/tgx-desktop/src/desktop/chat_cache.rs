//! Instant chat-open history cache and background SQLite pre-warming.
//!
//! Keeps recent chats warm in RAM so clicking a chat renders cached messages
//! on the very same frame (matching `tdesktop`), without delaying startup or
//! blocking the iced UI thread on SQLite.

use std::collections::{HashMap, HashSet, VecDeque};

use iced::Task;

use tgx_core::model::{Message as CoreMessage, MessageId, PeerId};
use tgx_desktop::main_shell::message_from_record;
use tgx_desktop::App;

use super::Message;

const PREWARM_CHAT_COUNT: usize = 24;
const PREWARM_MESSAGES_PER_CHAT: usize = 40;
const MAX_CACHED_CHATS: usize = 64;
const MAX_CACHED_MESSAGES_PER_CHAT: usize = 120;

/// Remembered message-list viewport for a chat room. `anchor_message_id` and
/// `anchor_offset` keep the same row at the same viewport offset even after
/// newer messages arrive; `absolute_offset` is a fallback when the anchor row
/// was trimmed or deleted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ChatScrollMemory {
    pub(crate) anchor_message_id: Option<MessageId>,
    pub(crate) anchor_offset: f32,
    pub(crate) absolute_offset: f32,
    pub(crate) at_bottom: bool,
}

/// Bounded LRU cache of recent per-chat message windows for zero-frame chat switching.
#[derive(Default)]
pub(crate) struct DesktopHistoryCache {
    entries: HashMap<PeerId, Vec<CoreMessage>>,
    order: VecDeque<PeerId>,
    scroll_memories: HashMap<PeerId, ChatScrollMemory>,
    scroll_order: VecDeque<PeerId>,
    pending_scroll: HashSet<PeerId>,
}

impl DesktopHistoryCache {
    pub(crate) fn get(&mut self, peer_id: PeerId) -> Option<Vec<CoreMessage>> {
        let messages = self.entries.get(&peer_id)?.clone();
        self.touch(peer_id);
        Some(messages)
    }

    pub(crate) fn contains(&self, peer_id: PeerId) -> bool {
        self.entries.contains_key(&peer_id)
    }

    pub(crate) fn insert(&mut self, peer_id: PeerId, mut messages: Vec<CoreMessage>) {
        if messages.is_empty() {
            return;
        }
        if messages.len() > MAX_CACHED_MESSAGES_PER_CHAT {
            let keep_from = messages.len() - MAX_CACHED_MESSAGES_PER_CHAT;
            messages.drain(..keep_from);
        }
        self.entries.insert(peer_id, messages);
        self.touch(peer_id);
        while self.order.len() > MAX_CACHED_CHATS {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
                self.forget_scroll(evicted);
            }
        }
    }

    pub(crate) fn insert_if_absent(&mut self, peer_id: PeerId, messages: Vec<CoreMessage>) {
        if !self.entries.contains_key(&peer_id) {
            self.insert(peer_id, messages);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.scroll_memories.clear();
        self.scroll_order.clear();
        self.pending_scroll.clear();
    }

    pub(crate) fn remember_scroll(&mut self, peer_id: PeerId, memory: ChatScrollMemory) {
        self.scroll_memories.insert(peer_id, memory);
        self.pending_scroll.remove(&peer_id);
        self.touch_scroll(peer_id);
        while self.scroll_order.len() > MAX_CACHED_CHATS {
            if let Some(evicted) = self.scroll_order.pop_front() {
                self.scroll_memories.remove(&evicted);
                self.pending_scroll.remove(&evicted);
            }
        }
    }

    pub(crate) fn mark_scroll_pending(&mut self, peer_id: PeerId) {
        if self.scroll_memories.contains_key(&peer_id) {
            self.pending_scroll.insert(peer_id);
        }
    }

    pub(crate) fn pending_scroll(&self, peer_id: PeerId) -> Option<ChatScrollMemory> {
        if self.pending_scroll.contains(&peer_id) {
            self.scroll_memories.get(&peer_id).copied()
        } else {
            None
        }
    }

    pub(crate) fn finish_scroll_restore(&mut self, peer_id: PeerId) {
        self.pending_scroll.remove(&peer_id);
    }

    fn forget_scroll(&mut self, peer_id: PeerId) {
        self.scroll_memories.remove(&peer_id);
        self.pending_scroll.remove(&peer_id);
        self.scroll_order.retain(|id| *id != peer_id);
    }

    fn touch_scroll(&mut self, peer_id: PeerId) {
        if let Some(pos) = self.scroll_order.iter().position(|id| *id == peer_id) {
            self.scroll_order.remove(pos);
        }
        self.scroll_order.push_back(peer_id);
    }

    fn touch(&mut self, peer_id: PeerId) {
        if let Some(pos) = self.order.iter().position(|id| *id == peer_id) {
            self.order.remove(pos);
        }
        self.order.push_back(peer_id);
    }
}

/// Pre-hydrate the top visible dialogs' latest cached messages from SQLite in
/// one non-blocking WAL reader batch right after boot.
pub(crate) fn prewarm_top_chats_task(app: &App, cache: &DesktopHistoryCache) -> Task<Message> {
    let Some(store) = app.store.clone() else {
        return Task::none();
    };
    let peer_ids: Vec<i64> = app
        .main
        .chat_list
        .peer_ids()
        .iter()
        .copied()
        .filter(|peer_id| !cache.contains(*peer_id))
        .take(PREWARM_CHAT_COUNT)
        .map(|peer_id| peer_id.0)
        .collect();
    if peer_ids.is_empty() {
        return Task::none();
    }
    let self_peer_id = resolve_self_peer_id(app);
    Task::perform(
        async move {
            let rows = store
                .page_messages_batch(peer_ids, PREWARM_MESSAGES_PER_CHAT)
                .await
                .unwrap_or_default();
            rows.into_iter()
                .map(|(peer_id, records)| {
                    let messages: Vec<CoreMessage> = records
                        .into_iter()
                        .map(|record| message_from_record(record, self_peer_id))
                        .collect();
                    (PeerId(peer_id), messages)
                })
                .collect::<Vec<_>>()
        },
        Message::ChatHistoryPrewarmed,
    )
}

pub(crate) fn resolve_self_peer_id(app: &App) -> Option<PeerId> {
    app.self_peer
        .as_ref()
        .map(|peer| peer.id)
        .or(app.main.chat_pane.self_peer_id)
        .or_else(|| {
            app.active_account
                .as_ref()
                .and_then(|id| id.0.parse::<i64>().ok())
                .map(PeerId)
        })
}

/// Placeholder copy inside an active chat when no message rows are rendered yet.
/// Never falls back to "Select a chat to start messaging" once a chat is open.
pub(crate) fn chat_empty_placeholder(app: &App) -> &'static str {
    if app.main.chat_pane.loading_history && !app.main.chat_pane.cached_loaded {
        "Loading messages…"
    } else {
        "No messages here yet"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MessageId, SendState};

    fn sample_msg(peer: i64, id: i32) -> CoreMessage {
        CoreMessage {
            id: MessageId(id),
            peer_id: PeerId(peer),
            sender_id: None,
            date: i64::from(id) * 10,
            edit_date: None,
            text: format!("msg {id}"),
            entities: Vec::new(),
            media: None,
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

    #[test]
    fn desktop_history_cache_evicts_lru_and_caps_messages() {
        let mut cache = DesktopHistoryCache::default();
        let many: Vec<_> = (1..=150).map(|id| sample_msg(1, id)).collect();
        cache.insert(PeerId(1), many);
        let got = cache.get(PeerId(1)).unwrap();
        assert_eq!(got.len(), MAX_CACHED_MESSAGES_PER_CHAT);
        assert_eq!(got.first().unwrap().id, MessageId(31));
        assert_eq!(got.last().unwrap().id, MessageId(150));

        for peer in 2..=(MAX_CACHED_CHATS as i64 + 5) {
            cache.insert(PeerId(peer), vec![sample_msg(peer, 1)]);
        }
        assert!(!cache.contains(PeerId(1)));
        assert!(cache.contains(PeerId(MAX_CACHED_CHATS as i64 + 5)));
    }

    #[test]
    fn chat_empty_placeholder_distinguishes_loading_from_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.main.chat_pane.select(PeerId(42));
        assert_eq!(chat_empty_placeholder(&app), "Loading messages…");

        app.main
            .chat_pane
            .apply_history_page(PeerId(42), Vec::new());
        assert_eq!(chat_empty_placeholder(&app), "No messages here yet");
    }
}
