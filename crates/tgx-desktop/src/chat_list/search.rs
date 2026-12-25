//! Local chat-list search with debounce, cancellation, and stale-result guards.

use std::time::{Duration, Instant};

use tgx_core::api::{Command, RequestId};
use tgx_core::model::{Message, MessageId, PeerId};

use crate::chat_list::search_tabs::ChatSearchTab;
use crate::deep_links::{parse_deep_link, DeepLinkAction};

pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPhase {
    Idle,
    Debouncing,
    Searching,
    Results,
    NoResults,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSearchDeepLink {
    pub username: Option<String>,
    pub peer_id: Option<PeerId>,
    pub message_id: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSearch {
    pub query: String,
    pub phase: SearchPhase,
    pub deadline: Option<Instant>,
    pub pending_request_id: Option<RequestId>,
    pub result_peers: Vec<PeerId>,
    pub result_messages: Vec<Message>,
    pub tab: ChatSearchTab,
    pub deep_link: Option<ChatSearchDeepLink>,
}

impl Default for ChatSearch {
    fn default() -> Self {
        Self {
            query: String::new(),
            phase: SearchPhase::Idle,
            deadline: None,
            pending_request_id: None,
            result_peers: Vec::new(),
            result_messages: Vec::new(),
            tab: ChatSearchTab::Chats,
            deep_link: None,
        }
    }
}

impl ChatSearch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    /// Update the query text. Empty input resets to `Idle`; non-empty input
    /// cancels any pending request and restarts the debounce timer.
    pub fn set_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        let query = query.into().trim().to_string();
        if query == self.query {
            return false;
        }
        self.query = query;
        self.deep_link = parse_chat_search_deep_link(&self.query);
        self.pending_request_id = None;
        self.result_peers.clear();
        self.result_messages.clear();
        if self.query.is_empty() {
            self.phase = SearchPhase::Idle;
            self.deadline = None;
            self.tab = ChatSearchTab::Chats;
        } else {
            if self.deep_link.is_some() {
                // Deep links always resolve to the target chat row.
                self.tab = ChatSearchTab::Chats;
            }
            self.phase = SearchPhase::Debouncing;
            self.deadline = Some(now + SEARCH_DEBOUNCE);
        }
        true
    }

    pub fn tab(&self) -> ChatSearchTab {
        self.tab
    }

    /// Select a search category tab. The query and in-flight request keep
    /// running; only the result filter changes.
    pub fn set_tab(&mut self, tab: ChatSearchTab) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab;
        true
    }

    /// Advance the debounce timer. Returns `Some(Command::SearchLocal)` once
    /// the debounce elapsed and the request has not been issued yet.
    pub fn tick(&mut self, now: Instant) -> Option<Command> {
        if self.phase != SearchPhase::Debouncing {
            return None;
        }
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        self.deadline = None;
        self.phase = SearchPhase::Searching;
        Some(Command::SearchLocal {
            query: self.query.clone(),
        })
    }

    /// Record the request id returned by the runtime for the in-flight query.
    pub fn begin_request(&mut self, request_id: RequestId) {
        if self.phase == SearchPhase::Searching {
            self.pending_request_id = Some(request_id);
        }
    }

    /// Accept results only for the current query and request id. Stale or
    /// cancelled responses are ignored and return false.
    pub fn on_results(&mut self, request_id: RequestId, query: &str, messages: &[Message]) -> bool {
        if self.phase != SearchPhase::Searching
            || query != self.query
            || self.pending_request_id != Some(request_id)
        {
            return false;
        }
        self.pending_request_id = None;
        self.result_peers = messages.iter().map(|message| message.peer_id).collect();
        self.result_messages = messages.to_vec();
        self.phase = if self.result_peers.is_empty() {
            SearchPhase::NoResults
        } else {
            SearchPhase::Results
        };
        true
    }

    /// Parsed Telegram deep-link target for the active query, if any.
    pub fn deep_link(&self) -> Option<&ChatSearchDeepLink> {
        self.deep_link.as_ref()
    }

    /// Local text match plus runtime result peers.
    pub fn matches(&self, peer_id: PeerId, title: &str, preview: &str) -> bool {
        self.matches_fields(peer_id, title, preview, None)
    }

    /// Local match across chat title, last-message preview, and username.
    pub fn matches_fields(
        &self,
        peer_id: PeerId,
        title: &str,
        preview: &str,
        username: Option<&str>,
    ) -> bool {
        if self.query.is_empty() {
            return true;
        }
        if self.result_peers.contains(&peer_id) {
            return true;
        }
        let needle = self.query.trim().trim_start_matches('@').to_lowercase();
        if needle.is_empty() {
            return false;
        }
        title.to_lowercase().contains(&needle)
            || preview.to_lowercase().contains(&needle)
            || username.is_some_and(|value| value.to_lowercase().contains(&needle))
    }
}

fn parse_chat_search_deep_link(query: &str) -> Option<ChatSearchDeepLink> {
    if query.is_empty() {
        return None;
    }
    match parse_deep_link(query) {
        DeepLinkAction::OpenChat { username, peer_id } => Some(ChatSearchDeepLink {
            username,
            peer_id,
            message_id: None,
        }),
        DeepLinkAction::OpenMessage {
            username,
            peer_id,
            message_id,
        } => Some(ChatSearchDeepLink {
            username,
            peer_id,
            message_id: Some(message_id),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MessageId, SendState};

    fn message(peer_id: i64, text: &str) -> Message {
        Message {
            id: MessageId(1),
            peer_id: PeerId(peer_id),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: text.to_string(),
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
    fn debounce_cancellation_and_empty_states() {
        let mut search = ChatSearch::new();
        let t0 = Instant::now();
        assert!(search.set_query("alice", t0));
        assert_eq!(search.phase, SearchPhase::Debouncing);
        assert_eq!(search.tick(t0), None);
        assert_eq!(
            search.tick(t0 + SEARCH_DEBOUNCE),
            Some(Command::SearchLocal {
                query: "alice".to_string()
            })
        );
        assert_eq!(search.phase, SearchPhase::Searching);

        // Changing query cancels the pending request and restarts debounce.
        assert!(search.set_query("bob", t0 + SEARCH_DEBOUNCE));
        assert_eq!(search.pending_request_id, None);
        assert_eq!(search.phase, SearchPhase::Debouncing);
        assert!(search.set_query("", t0 + SEARCH_DEBOUNCE));
        assert_eq!(search.phase, SearchPhase::Idle);
        assert!(search.matches(PeerId(1), "Alice", "hi"));
    }

    #[test]
    fn deep_link_query_exposes_target_chat_and_message() {
        let mut search = ChatSearch::new();
        let now = Instant::now();
        assert!(search.set_query("https://t.me/AliceLink/42?single", now));
        let target = search.deep_link().expect("deep link target");
        assert_eq!(target.username.as_deref(), Some("AliceLink"));
        assert_eq!(target.peer_id, None);
        assert_eq!(target.message_id, Some(MessageId(42)));

        assert!(search.set_query("tg://resolve?domain=alice&post=7", now));
        let target = search.deep_link().expect("resolve target");
        assert_eq!(target.username.as_deref(), Some("alice"));
        assert_eq!(target.message_id, Some(MessageId(7)));

        assert!(search.set_query("https://example.com", now));
        assert!(search.deep_link().is_none());
    }

    #[test]
    fn deep_link_forces_chats_tab_and_clearing_resets_tab() {
        let mut search = ChatSearch::new();
        let now = Instant::now();
        assert!(search.set_tab(ChatSearchTab::Photos));
        assert_eq!(search.tab(), ChatSearchTab::Photos);
        assert!(!search.set_tab(ChatSearchTab::Photos));

        assert!(search.set_query("https://t.me/aliceLink/42", now));
        assert_eq!(search.tab(), ChatSearchTab::Chats);

        assert!(search.set_tab(ChatSearchTab::Videos));
        assert!(search.set_query("", now));
        assert_eq!(search.tab(), ChatSearchTab::Chats);
    }

    #[test]
    fn username_and_at_prefixed_queries_match_chat_fields() {
        let mut search = ChatSearch::new();
        let now = Instant::now();
        search.set_query("@AliceLink", now);
        assert!(search.matches_fields(PeerId(1), "Alice", "hi", Some("alicelink")));
        assert!(search.matches(PeerId(1), "AliceLink", "hi"));
        assert!(!search.matches_fields(PeerId(1), "Bob", "hi", Some("bob")));
        assert!(search.matches_fields(PeerId(1), "Alice", "hi", Some("alicelink")));
        assert!(!search.matches_fields(PeerId(1), "Bob", "hi", Some("alice_other")));

        search.set_query("@", now);
        assert!(!search.matches_fields(PeerId(1), "Alice", "hi", Some("alice")));
    }

    #[test]
    fn stale_query_results_are_ignored() {
        let mut search = ChatSearch::new();
        let t0 = Instant::now();
        search.set_query("alice", t0);
        assert!(search.tick(t0 + SEARCH_DEBOUNCE).is_some());
        search.begin_request(RequestId(7));
        assert_eq!(search.phase, SearchPhase::Searching);

        // New query cancels request 7; result for 7 must be ignored.
        search.set_query("bob", t0 + SEARCH_DEBOUNCE);
        assert!(!search.on_results(RequestId(7), "alice", &[message(1, "alice")]));
        assert_eq!(search.phase, SearchPhase::Debouncing);

        assert!(search.tick(t0 + SEARCH_DEBOUNCE * 2).is_some());
        search.begin_request(RequestId(8));
        assert!(!search.on_results(RequestId(9), "bob", &[message(1, "bob")]));
        assert!(search.on_results(RequestId(8), "bob", &[message(1, "bob")]));
        assert_eq!(search.phase, SearchPhase::Results);
        assert!(search.matches(PeerId(1), "Other", "nothing"));

        // Empty result set yields the no-results state.
        search.set_query("carol", t0 + SEARCH_DEBOUNCE * 2);
        assert!(search.tick(t0 + SEARCH_DEBOUNCE * 3).is_some());
        search.begin_request(RequestId(10));
        assert!(search.on_results(RequestId(10), "carol", &[]));
        assert_eq!(search.phase, SearchPhase::NoResults);
    }
}
