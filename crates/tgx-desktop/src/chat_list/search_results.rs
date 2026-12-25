//! Chat-list search result row assembly, including Telegram Desktop-style
//! global peer/message results appended per search tab.

use tgx_core::api::{Command, GlobalPeerKind, GlobalSearchFilter, RequestId};
use tgx_core::model::{Message, Peer, PeerId};

use crate::chat_list::rows::{message_row_for, peer_search_row_for};
use crate::chat_list::search_tabs::{
    global_peer_kind_for_tab, message_matches_search_tab, ChatSearchTab,
};

use super::*;

impl ChatListState {
    pub(super) fn search_row_count(&self) -> usize {
        if !self.search.is_active() {
            return self.order.len();
        }
        let dialog_count = self.order.len();
        let peer_count = self.global_peer_rows().len();
        match self.search.tab() {
            ChatSearchTab::Chats | ChatSearchTab::Channels => {
                dialog_count + peer_count + self.search_message_rows().len()
            }
            ChatSearchTab::Apps => dialog_count + peer_count,
            _ => self.search_message_rows().len(),
        }
    }

    fn shows_dialog_rows(&self) -> bool {
        self.search.is_active()
            && matches!(
                self.search.tab(),
                ChatSearchTab::Chats | ChatSearchTab::Channels | ChatSearchTab::Apps
            )
    }

    fn shows_search_message_rows(&self) -> bool {
        if !self.search.is_active() {
            return false;
        }
        match self.search.tab() {
            ChatSearchTab::Posts => self.search.posts_search_started(),
            ChatSearchTab::Chats | ChatSearchTab::Channels => true,
            _ => self.search.tab().is_message_tab(),
        }
    }

    fn global_peer_rows(&self) -> Vec<ChatRow> {
        if !self.search.is_active() || self.search.deep_link().is_some() {
            return Vec::new();
        }
        let Some(kind) = global_peer_kind_for_tab(self.search.tab()) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for peer in &self.search.global_peers {
            if !kind.matches(peer) || self.order.contains(&peer.id) {
                continue;
            }
            if rows.iter().any(|row: &ChatRow| row.peer_id == peer.id) {
                continue;
            }
            rows.push(peer_search_row_for(peer));
        }
        rows
    }

    fn combined_search_messages(&self) -> Vec<&Message> {
        let mut messages: Vec<&Message> = Vec::new();
        for message in self
            .search
            .result_messages
            .iter()
            .chain(self.search.global_messages.iter())
        {
            if messages
                .iter()
                .any(|existing| existing.peer_id == message.peer_id && existing.id == message.id)
            {
                continue;
            }
            messages.push(message);
        }
        messages
    }

    fn message_row(&self, message: &Message) -> ChatRow {
        message_row_for(
            self.dialogs.get(&message.peer_id),
            self.peers.get(&message.peer_id),
            message,
        )
    }

    fn search_message_rows(&self) -> Vec<ChatRow> {
        let tab = self.search.tab();
        if tab == ChatSearchTab::Posts {
            return self
                .search
                .global_messages
                .iter()
                .filter(|message| {
                    message_matches_search_tab(tab, message, self.peers.get(&message.peer_id))
                })
                .map(|message| self.message_row(message))
                .collect();
        }
        self.combined_search_messages()
            .into_iter()
            .filter(|message| match tab {
                ChatSearchTab::Chats => true,
                _ => message_matches_search_tab(tab, message, self.peers.get(&message.peer_id)),
            })
            .map(|message| self.message_row(message))
            .collect()
    }

    pub fn rows(&self) -> Vec<ChatRow> {
        if !self.search.is_active() {
            return self
                .order
                .iter()
                .filter_map(|peer_id| self.row(*peer_id))
                .collect();
        }
        if self.shows_dialog_rows() {
            let mut rows: Vec<ChatRow> = self
                .order
                .iter()
                .filter_map(|peer_id| self.row(*peer_id))
                .collect();
            rows.extend(self.global_peer_rows());
            if self.shows_search_message_rows() {
                rows.extend(self.search_message_rows());
            }
            return rows;
        }
        self.search_message_rows()
    }

    /// Bounded visible rows for the current viewport and scroll offset.
    pub fn visible_rows(&self) -> (VisibleRange, Vec<ChatRow>) {
        let total = self.search_row_count();
        let range = visible_range(
            total,
            self.row_height,
            self.viewport_height,
            self.scroll_offset,
            self.overscan,
        );
        if !self.search.is_active() {
            let rows = self.order[range.start..range.end]
                .iter()
                .filter_map(|peer_id| self.row(*peer_id))
                .collect();
            return (range, rows);
        }
        let dialog_count = if self.shows_dialog_rows() {
            self.order.len()
        } else {
            0
        };
        let peer_rows = if self.shows_dialog_rows() {
            self.global_peer_rows()
        } else {
            Vec::new()
        };
        let message_rows = if self.shows_search_message_rows() {
            self.search_message_rows()
        } else {
            Vec::new()
        };
        let mut rows = Vec::with_capacity(range.len());
        for index in range.start..range.end {
            if index < dialog_count {
                if let Some(row) = self.order.get(index).and_then(|id| self.row(*id)) {
                    rows.push(row);
                }
            } else if index < dialog_count + peer_rows.len() {
                if let Some(row) = peer_rows.get(index - dialog_count) {
                    rows.push(row.clone());
                }
            } else if let Some(row) =
                message_rows.get(index.saturating_sub(dialog_count + peer_rows.len()))
            {
                rows.push(row.clone());
            }
        }
        (range, rows)
    }

    pub fn search_phase(&self) -> SearchPhase {
        if !self.search.is_active() {
            return SearchPhase::Idle;
        }
        match self.search.phase {
            SearchPhase::Debouncing => SearchPhase::Debouncing,
            SearchPhase::Searching => SearchPhase::Searching,
            _ => {
                if self.search_row_count() == 0 {
                    if self.search.is_global_loading() {
                        SearchPhase::Searching
                    } else {
                        SearchPhase::NoResults
                    }
                } else {
                    SearchPhase::Results
                }
            }
        }
    }

    pub fn search_tab(&self) -> ChatSearchTab {
        self.search.tab()
    }

    pub fn set_search_tab(&mut self, tab: ChatSearchTab) -> bool {
        if self.search.set_tab(tab) {
            self.rebuild_order();
            self.reset_scroll();
            true
        } else {
            false
        }
    }

    pub fn set_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        if self.search.set_query(query, now) {
            self.rebuild_order();
            self.reset_scroll();
            true
        } else {
            false
        }
    }

    pub fn tick_search(&mut self, now: Instant) -> Option<Command> {
        self.search.tick(now)
    }

    pub fn begin_search_request(&mut self, request_id: RequestId) {
        self.search.begin_request(request_id);
    }

    /// Commands for the active tab's global peer/media search requests.
    pub fn global_search_commands(&mut self) -> Vec<Command> {
        self.search.take_global_commands()
    }

    pub fn needs_global_search_tick(&self) -> bool {
        self.search.needs_global_commands()
    }

    pub fn stop_global_search(&mut self) {
        self.search.stop_global_loading();
    }

    pub fn posts_search_started(&self) -> bool {
        self.search.posts_search_started()
    }

    pub fn posts_flood(&self) -> Option<PostsSearchFlood> {
        self.search.posts_flood()
    }

    pub fn start_posts_search(&mut self) -> bool {
        self.search.start_posts_search()
    }

    pub fn search_dialog_row_count(&self) -> usize {
        if self.shows_dialog_rows() {
            self.order.len()
        } else {
            0
        }
    }

    pub fn global_peer_result_count(&self) -> usize {
        self.global_peer_rows().len()
    }

    pub fn search_message_hit_count(&self) -> usize {
        if self.search.is_active() && !self.shows_search_message_rows() {
            return 0;
        }
        self.search_message_rows().len()
    }

    pub(super) fn on_global_search_results(
        &mut self,
        query: &str,
        filter: GlobalSearchFilter,
        messages: &[Message],
        peers: &[Peer],
    ) -> bool {
        if !self.search.on_global_results(query, filter, messages) {
            return false;
        }
        self.merge_search_peers(peers);
        true
    }

    pub(super) fn on_global_peers(
        &mut self,
        query: &str,
        kind: GlobalPeerKind,
        peers: &[Peer],
    ) -> bool {
        if !self.search.on_global_peers(query, kind, peers) {
            return false;
        }
        self.merge_search_peers(peers);
        true
    }

    pub(super) fn on_global_posts_state(
        &mut self,
        query: &str,
        state: Option<PostsSearchFlood>,
    ) -> bool {
        self.search.on_global_posts_state(query, state)
    }

    fn merge_search_peers(&mut self, peers: &[Peer]) {
        let mut changed = false;
        for peer in peers {
            let merged = merge_peer_avatar(self.peers.get(&peer.id), peer.clone());
            if self.peers.get(&merged.id) != Some(&merged) {
                let peer_id = merged.id;
                self.peers.insert(peer_id, merged);
                self.queue_peer_update(peer_id);
                changed = true;
            }
        }
        if changed {
            self.peers_revision = self.peers_revision.wrapping_add(1);
        }
    }

    pub(super) fn on_search_results(
        &mut self,
        request_id: RequestId,
        query: &str,
        messages: &[Message],
    ) -> bool {
        if self.search.on_results(request_id, query, messages) {
            self.rebuild_order();
            true
        } else {
            false
        }
    }

    pub(super) fn matches_search(&self, peer_id: PeerId) -> bool {
        if !self.search.is_active() {
            return true;
        }
        let tab = self.search.tab();
        if let Some(target) = self.search.deep_link() {
            // A deep link always targets the resolved chat in the Chats tab.
            return tab == ChatSearchTab::Chats && self.matches_deep_link_target(peer_id, target);
        }
        let peer = self.peers.get(&peer_id);
        if !search_tabs::dialog_matches_search_tab(tab, peer) {
            return false;
        }
        let title = peer.map(|peer| peer.display_name.as_str()).unwrap_or("");
        let username = peer.and_then(|peer| peer.username.as_deref());
        let preview = self
            .previews
            .get(&peer_id)
            .map(String::as_str)
            .unwrap_or("");
        self.search
            .matches_fields(peer_id, title, preview, username)
    }
}
