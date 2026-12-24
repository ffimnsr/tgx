//! Local/server message search state with highlighting, paging, and stale
//! result rejection.

use std::time::{Duration, Instant};

use tgx_core::api::{Command, RequestId};
use tgx_core::model::{Message, MessageId, PeerId};

use crate::chat_list::ChatListState;
use crate::i18n::MessageKey;

pub const MESSAGE_SEARCH_DEBOUNCE: Duration = Duration::from_millis(120);
pub const DEFAULT_SEARCH_PAGE_SIZE: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchScope {
    Local,
    Global,
    InChat(PeerId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageSearchPhase {
    Idle,
    Debouncing,
    Searching,
    Results,
    NoResults,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub text: String,
    pub highlighted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResultRow {
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub peer_title: Vec<HighlightSpan>,
    pub snippet: Vec<HighlightSpan>,
    pub date: i64,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSearchState {
    pub query: String,
    pub scope: SearchScope,
    pub phase: MessageSearchPhase,
    pub deadline: Option<Instant>,
    pub pending_request_id: Option<RequestId>,
    pub results: Vec<Message>,
    pub page_size: usize,
    pub page: usize,
    pub selected: usize,
    pub error: Option<MessageKey>,
}

impl Default for MessageSearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            scope: SearchScope::Local,
            phase: MessageSearchPhase::Idle,
            deadline: None,
            pending_request_id: None,
            results: Vec::new(),
            page_size: DEFAULT_SEARCH_PAGE_SIZE,
            page: 0,
            selected: 0,
            error: None,
        }
    }
}

impl MessageSearchState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn set_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        let query = query.into().trim().to_string();
        if query == self.query {
            return false;
        }
        self.query = query;
        self.reset_results();
        if self.query.is_empty() {
            self.phase = MessageSearchPhase::Idle;
            self.deadline = None;
        } else {
            self.phase = MessageSearchPhase::Debouncing;
            self.deadline = Some(now + MESSAGE_SEARCH_DEBOUNCE);
        }
        true
    }

    pub fn set_scope(&mut self, scope: SearchScope, now: Instant) -> bool {
        if self.scope == scope {
            return false;
        }
        self.scope = scope;
        self.reset_results();
        if self.query.is_empty() {
            self.phase = MessageSearchPhase::Idle;
            self.deadline = None;
        } else {
            self.phase = MessageSearchPhase::Debouncing;
            self.deadline = Some(now + MESSAGE_SEARCH_DEBOUNCE);
        }
        true
    }

    pub fn reset_results(&mut self) {
        self.pending_request_id = None;
        self.results.clear();
        self.page = 0;
        self.selected = 0;
        self.error = None;
        if self.phase == MessageSearchPhase::Error {
            self.phase = if self.query.is_empty() {
                MessageSearchPhase::Idle
            } else {
                MessageSearchPhase::Debouncing
            };
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<Command> {
        if self.phase != MessageSearchPhase::Debouncing {
            return None;
        }
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        self.deadline = None;
        self.phase = MessageSearchPhase::Searching;
        let query = self.query.clone();
        Some(match self.scope {
            SearchScope::Local => Command::SearchLocal { query },
            SearchScope::Global => Command::SearchGlobal { query },
            SearchScope::InChat(peer_id) => Command::SearchInChat { peer_id, query },
        })
    }

    pub fn begin_request(&mut self, request_id: RequestId) {
        if self.phase == MessageSearchPhase::Searching {
            self.pending_request_id = Some(request_id);
        }
    }

    /// Accept results only for the current query and request id.
    pub fn on_results(&mut self, request_id: RequestId, query: &str, messages: &[Message]) -> bool {
        if self.phase != MessageSearchPhase::Searching
            || query != self.query
            || self.pending_request_id != Some(request_id)
        {
            return false;
        }
        self.pending_request_id = None;
        self.results = messages.to_vec();
        self.page = 0;
        self.selected = 0;
        self.error = None;
        self.phase = if self.results.is_empty() {
            MessageSearchPhase::NoResults
        } else {
            MessageSearchPhase::Results
        };
        true
    }

    pub fn cancel(&mut self) -> Option<RequestId> {
        let pending = self.pending_request_id.take();
        self.query.clear();
        self.results.clear();
        self.page = 0;
        self.selected = 0;
        self.error = None;
        self.deadline = None;
        self.phase = MessageSearchPhase::Idle;
        pending
    }

    pub fn set_error(&mut self, error: MessageKey) {
        self.pending_request_id = None;
        self.error = Some(error);
        self.phase = MessageSearchPhase::Error;
    }

    pub fn page_count(&self) -> usize {
        if self.results.is_empty() {
            return 0;
        }
        self.results.len().div_ceil(self.page_size.max(1))
    }

    pub fn page_slice(&self) -> &[Message] {
        let size = self.page_size.max(1);
        let page = self.page.min(self.page_count().saturating_sub(1));
        let start = page.saturating_mul(size).min(self.results.len());
        let end = (start + size).min(self.results.len());
        &self.results[start..end]
    }

    pub fn next_page(&mut self) -> bool {
        let count = self.page_count();
        if count == 0 || self.page + 1 >= count {
            return false;
        }
        self.page += 1;
        self.selected = 0;
        true
    }

    pub fn previous_page(&mut self) -> bool {
        if self.page == 0 {
            return false;
        }
        self.page -= 1;
        self.selected = 0;
        true
    }

    pub fn select_next(&mut self) -> bool {
        let len = self.page_slice().len();
        if len == 0 {
            return false;
        }
        if self.selected + 1 < len {
            self.selected += 1;
            return true;
        }
        if self.next_page() {
            self.selected = 0;
            return true;
        }
        false
    }

    pub fn select_previous(&mut self) -> bool {
        let len = self.page_slice().len();
        if len == 0 {
            return false;
        }
        if self.selected > 0 {
            self.selected -= 1;
            return true;
        }
        if self.previous_page() {
            self.selected = self.page_slice().len().saturating_sub(1);
            return true;
        }
        false
    }

    pub fn selected_message(&self) -> Option<&Message> {
        self.page_slice().get(self.selected)
    }

    pub fn rows(&self, chat_list: &ChatListState) -> Vec<SearchResultRow> {
        self.page_slice()
            .iter()
            .enumerate()
            .map(|(index, message)| {
                let title = chat_list
                    .peer(message.peer_id)
                    .map(|peer| peer.display_name.clone())
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| format!("Chat {}", message.peer_id.0));
                SearchResultRow {
                    peer_id: message.peer_id,
                    message_id: message.id,
                    peer_title: highlight_text(&title, &self.query, 80),
                    snippet: highlight_snippet(&message.text, &self.query, 160),
                    date: message.date,
                    selected: index == self.selected,
                }
            })
            .collect()
    }
}

/// Highlight every case-insensitive occurrence of the query terms.
pub fn highlight_text(text: &str, query: &str, max_chars: usize) -> Vec<HighlightSpan> {
    let chars: Vec<char> = text.chars().collect();
    let (start, end, truncated_start, truncated_end) = snippet_window(&chars, query, max_chars);
    let slice = &chars[start..end];
    let terms = query_terms(query);
    let mut marked = vec![false; slice.len()];
    if !terms.is_empty() {
        let lower: Vec<char> = slice
            .iter()
            .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
            .collect();
        for term in &terms {
            let mut index = 0;
            while index + term.len() <= lower.len() {
                if lower[index..index + term.len()] == term[..] {
                    for flag in &mut marked[index..index + term.len()] {
                        *flag = true;
                    }
                    index += term.len();
                } else {
                    index += 1;
                }
            }
        }
    }
    let mut spans: Vec<HighlightSpan> = Vec::new();
    if truncated_start {
        push_span(&mut spans, "…", false);
    }
    let mut current = String::new();
    let mut current_flag: Option<bool> = None;
    for (ch, flag) in slice.iter().zip(marked.iter().copied()) {
        if current_flag != Some(flag) && !current.is_empty() {
            push_span(&mut spans, &current, current_flag.unwrap_or(false));
            current.clear();
        }
        current.push(*ch);
        current_flag = Some(flag);
    }
    if !current.is_empty() {
        push_span(&mut spans, &current, current_flag.unwrap_or(false));
    }
    if truncated_end {
        push_span(&mut spans, "…", false);
    }
    spans
}

/// Highlight a bounded snippet centered near the first match.
pub fn highlight_snippet(text: &str, query: &str, max_chars: usize) -> Vec<HighlightSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    highlight_text(text, query, max_chars)
}

fn push_span(spans: &mut Vec<HighlightSpan>, text: &str, highlighted: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.highlighted == highlighted {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(HighlightSpan {
        text: text.to_string(),
        highlighted,
    });
}

fn query_terms(query: &str) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .map(|term| {
            term.chars()
                .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
                .collect()
        })
        .filter(|term: &Vec<char>| !term.is_empty())
        .collect()
}

fn snippet_window(chars: &[char], query: &str, max_chars: usize) -> (usize, usize, bool, bool) {
    if max_chars == 0 {
        return (0, 0, false, !chars.is_empty());
    }
    if chars.len() <= max_chars {
        return (0, chars.len(), false, false);
    }
    let terms = query_terms(query);
    let lower: Vec<char> = chars
        .iter()
        .map(|ch| ch.to_lowercase().next().unwrap_or(*ch))
        .collect();
    let first_match = terms
        .iter()
        .filter_map(|term| {
            (0..lower.len().saturating_sub(term.len()))
                .find(|index| lower[*index..*index + term.len()] == term[..])
        })
        .min();
    let start = match first_match {
        Some(index) if index > max_chars / 2 => index
            .saturating_sub(max_chars / 2)
            .min(chars.len() - max_chars),
        _ => 0,
    };
    let end = (start + max_chars).min(chars.len());
    (start, end, start > 0, end < chars.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::SendState;

    fn message(peer_id: i64, id: i32, text: &str) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(peer_id),
            sender_id: None,
            date: i64::from(id),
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
    fn highlighting_handles_case_terms_unicode_and_bounds() {
        let spans = highlight_text("Hello world HELLO", "hello", 100);
        let highlighted: Vec<&str> = spans
            .iter()
            .filter(|span| span.highlighted)
            .map(|span| span.text.as_str())
            .collect();
        assert_eq!(highlighted, vec!["Hello", "HELLO"]);
        assert_eq!(
            spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>(),
            "Hello world HELLO"
        );

        let unicode = highlight_text("😀 find @ada", "ada", 100);
        assert!(unicode
            .iter()
            .any(|span| span.highlighted && span.text == "ada"));

        let long = "prefix ".repeat(50) + "needle" + &" suffix".repeat(50);
        let snippet = highlight_snippet(&long, "needle", 40);
        let plain: String = snippet.iter().map(|span| span.text.as_str()).collect();
        assert!(plain.contains("needle"));
        assert!(plain.chars().count() <= 42);
        assert!(snippet
            .iter()
            .any(|span| span.highlighted && span.text == "needle"));
    }

    #[test]
    fn debounce_cancel_and_stale_results_are_guarded() {
        let mut search = MessageSearchState::new();
        let t0 = Instant::now();
        assert!(search.set_query("alice", t0));
        assert_eq!(search.phase, MessageSearchPhase::Debouncing);
        assert_eq!(search.tick(t0), None);
        assert_eq!(
            search.tick(t0 + MESSAGE_SEARCH_DEBOUNCE),
            Some(Command::SearchLocal {
                query: "alice".to_string()
            })
        );
        search.begin_request(RequestId(1));
        assert_eq!(search.phase, MessageSearchPhase::Searching);

        assert!(search.set_query("bob", t0 + MESSAGE_SEARCH_DEBOUNCE));
        assert!(!search.on_results(RequestId(1), "alice", &[message(1, 1, "alice")]));
        assert_eq!(search.phase, MessageSearchPhase::Debouncing);

        assert!(search.tick(t0 + MESSAGE_SEARCH_DEBOUNCE * 2).is_some());
        search.begin_request(RequestId(2));
        assert!(!search.on_results(RequestId(3), "bob", &[message(1, 2, "bob")]));
        assert!(search.on_results(RequestId(2), "bob", &[message(1, 2, "bob")]));
        assert_eq!(search.phase, MessageSearchPhase::Results);

        search.set_scope(
            SearchScope::InChat(PeerId(7)),
            t0 + MESSAGE_SEARCH_DEBOUNCE * 3,
        );
        assert_eq!(search.phase, MessageSearchPhase::Debouncing);
        assert!(search.results.is_empty());
        assert_eq!(
            search.tick(t0 + MESSAGE_SEARCH_DEBOUNCE * 4),
            Some(Command::SearchInChat {
                peer_id: PeerId(7),
                query: "bob".to_string()
            })
        );
        search.begin_request(RequestId(4));
        assert!(search.on_results(RequestId(4), "bob", &[]));
        assert_eq!(search.phase, MessageSearchPhase::NoResults);

        assert!(search.set_query("", t0 + MESSAGE_SEARCH_DEBOUNCE * 4));
        assert_eq!(search.phase, MessageSearchPhase::Idle);
    }

    #[test]
    fn paging_selection_and_global_scope_work() {
        let mut search = MessageSearchState::new();
        search.page_size = 20;
        search.scope = SearchScope::Global;
        let t0 = Instant::now();
        search.set_query("topic", t0);
        assert_eq!(
            search.tick(t0 + MESSAGE_SEARCH_DEBOUNCE),
            Some(Command::SearchGlobal {
                query: "topic".to_string()
            })
        );
        search.begin_request(RequestId(9));
        let messages: Vec<Message> = (1..=45)
            .map(|id| message(10, id, &format!("topic {id}")))
            .collect();
        assert!(search.on_results(RequestId(9), "topic", &messages));
        assert_eq!(search.page_count(), 3);
        assert_eq!(search.page_slice().len(), 20);
        assert!(search.select_next());
        assert_eq!(search.selected, 1);
        assert!(search.next_page());
        assert_eq!(search.page, 1);
        assert_eq!(search.page_slice().len(), 20);
        assert!(search.next_page());
        assert_eq!(search.page_slice().len(), 5);
        assert!(!search.next_page());
        assert!(search.previous_page());
        assert_eq!(search.page, 1);
        assert!(search.selected_message().is_some());

        let mut list = ChatListState::new();
        list.apply_dialogs(
            vec![tgx_core::model::Dialog {
                peer_id: PeerId(10),
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 0,
            }],
            vec![tgx_core::model::Peer {
                id: PeerId(10),
                kind: tgx_core::model::PeerKind::User,
                username: None,
                display_name: "Alice".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            }],
        );
        let rows = search.rows(&list);
        assert_eq!(rows.len(), 20);
        assert!(rows[0]
            .snippet
            .iter()
            .any(|span| span.highlighted && span.text.eq_ignore_ascii_case("topic")));
    }
}
