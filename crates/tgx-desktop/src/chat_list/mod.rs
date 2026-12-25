//! Chat list state: folders, search, selection, incremental ordering, and
//! virtualized row rendering.

pub mod rows;
pub mod scroll;
pub mod search;
pub mod search_tabs;
pub mod virtualize;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Instant;

use tgx_core::api::{Command, ConnectionState, Event, RequestId};
use tgx_core::model::{
    is_archive_folder, Dialog, Folder, FolderId, Message, MessageId, Peer, PeerId,
};

use crate::i18n::MessageKey;
use crate::view_state::PaneStatus;

pub use rows::{
    avatar_color, avatar_initials, context_action_outcome, dialog_is_muted, dialog_matches_folder,
    folder_menu_items, format_time, format_unread_count, message_row_for, row_for,
    ChatContextAction, ChatListContextMenu, ChatRow, ContextActionOutcome, FolderMenuItem,
    FolderTab, MAX_UNREAD_DISPLAY,
};
pub use search::{ChatSearch, ChatSearchDeepLink, SearchPhase, SEARCH_DEBOUNCE};
pub use search_tabs::ChatSearchTab;
pub use virtualize::{visible_range, VisibleRange, DEFAULT_OVERSCAN, DEFAULT_ROW_HEIGHT};

#[derive(Debug, Clone, PartialEq)]
pub struct ChatListState {
    dialogs: HashMap<PeerId, Dialog>,
    peers: HashMap<PeerId, Peer>,
    previews: HashMap<PeerId, String>,
    typing: HashMap<PeerId, bool>,
    folders: Vec<Folder>,
    active_folder: Option<FolderId>,
    order: Vec<PeerId>,
    search: ChatSearch,
    connection: ConnectionState,
    loading: bool,
    loaded: bool,
    cached: bool,
    error: Option<MessageKey>,
    scroll_offset: f32,
    viewport_height: f32,
    row_height: f32,
    overscan: usize,
    /// Number of full order rebuilds (initial load, folder switch, search).
    pub full_sorts: u32,
    /// Number of single-row incremental reorders from live events.
    pub incremental_reorders: u32,
    /// Bumped whenever peer metadata used by chat bubbles changes.
    peers_revision: u64,
    /// Peers whose display name or avatar changed since last drained by UI.
    peer_updates: Vec<PeerId>,
    /// Cached folder tab counts so `view()` never scans all dialogs per frame.
    cached_folder_tabs: Vec<FolderTab>,
}

impl Default for ChatListState {
    fn default() -> Self {
        let mut state = Self {
            dialogs: HashMap::new(),
            peers: HashMap::new(),
            previews: HashMap::new(),
            typing: HashMap::new(),
            folders: Vec::new(),
            active_folder: None,
            order: Vec::new(),
            search: ChatSearch::new(),
            connection: ConnectionState::Disconnected,
            loading: true,
            loaded: false,
            cached: false,
            error: None,
            scroll_offset: 0.0,
            viewport_height: 720.0,
            row_height: DEFAULT_ROW_HEIGHT,
            overscan: DEFAULT_OVERSCAN,
            full_sorts: 0,
            incremental_reorders: 0,
            peers_revision: 0,
            peer_updates: Vec::new(),
            cached_folder_tabs: Vec::new(),
        };
        state.rebuild_folder_tabs();
        state
    }
}

fn merge_peer_avatar(existing: Option<&Peer>, mut peer: Peer) -> Peer {
    if let Some(existing) = existing {
        if peer.avatar_ref.is_none() {
            peer.avatar_ref = existing.avatar_ref.clone();
        }
        if peer.send_permissions.is_none() {
            peer.send_permissions = existing.send_permissions;
        }
    }
    peer
}

impl ChatListState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_dialogs(&mut self, dialogs: Vec<Dialog>, peers: Vec<Peer>) {
        self.apply_dialogs_with_previews(dialogs, peers, Vec::new());
    }

    pub fn apply_dialogs_with_previews(
        &mut self,
        dialogs: Vec<Dialog>,
        peers: Vec<Peer>,
        previews: Vec<(PeerId, String)>,
    ) {
        let mut peers_changed = false;
        for peer in peers {
            let peer = merge_peer_avatar(self.peers.get(&peer.id), peer);
            if self.peers.get(&peer.id) != Some(&peer) {
                let peer_id = peer.id;
                self.peers.insert(peer_id, peer);
                self.queue_peer_update(peer_id);
                peers_changed = true;
            }
        }
        if peers_changed {
            self.peers_revision = self.peers_revision.wrapping_add(1);
        }
        for (peer_id, preview) in previews {
            self.previews.insert(peer_id, preview);
        }
        for dialog in dialogs {
            self.dialogs.insert(dialog.peer_id, dialog);
        }
        self.loaded = true;
        self.loading = false;
        self.error = None;
        self.rebuild_order();
    }

    /// Hydrate the list from the local cache for offline startup.
    pub fn apply_cached(
        &mut self,
        dialogs: Vec<Dialog>,
        peers: Vec<Peer>,
        previews: Vec<(PeerId, String)>,
    ) {
        self.apply_dialogs_with_previews(dialogs, peers, previews);
        self.cached = true;
    }

    pub fn apply_folders(&mut self, mut folders: Vec<Folder>) {
        folders.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        self.folders = folders;
        self.rebuild_order();
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn active_folder(&self) -> Option<FolderId> {
        self.active_folder
    }

    pub fn set_active_folder(&mut self, folder_id: Option<FolderId>) -> bool {
        if self.active_folder == folder_id {
            return false;
        }
        self.active_folder = folder_id;
        self.rebuild_order();
        self.reset_scroll();
        true
    }

    pub fn folder_tabs(&self) -> Vec<FolderTab> {
        self.cached_folder_tabs.clone()
    }

    /// Borrow precomputed folder tabs without scanning all dialogs per frame.
    pub fn folder_tabs_cached(&self) -> &[FolderTab] {
        &self.cached_folder_tabs
    }

    fn rebuild_folder_tabs(&mut self) {
        let mut tabs = Vec::with_capacity(self.folders.len() + 1);
        let all_unread: u32 = self
            .dialogs
            .values()
            .map(|dialog| dialog.unread_count)
            .sum();
        tabs.push(FolderTab {
            folder_id: None,
            title: MessageKey::MainFoldersAll.english().to_string(),
            chat_count: self.dialogs.len(),
            unread_count: all_unread,
            active: self.active_folder.is_none(),
        });
        for folder in &self.folders {
            let mut chat_count = 0usize;
            let mut unread_count = 0u32;
            for dialog in self.dialogs.values() {
                if dialog_matches_folder(dialog, self.peers.get(&dialog.peer_id), folder) {
                    chat_count += 1;
                    unread_count = unread_count.saturating_add(dialog.unread_count);
                }
            }
            tabs.push(FolderTab {
                folder_id: Some(folder.id),
                title: folder.title.clone(),
                chat_count,
                unread_count,
                active: self.active_folder == Some(folder.id),
            });
        }
        self.cached_folder_tabs = tabs;
    }

    pub fn set_connection(&mut self, state: ConnectionState) {
        self.connection = state;
    }

    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    pub fn is_offline(&self) -> bool {
        self.connection != ConnectionState::Connected
    }

    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    pub fn set_error(&mut self, error: Option<MessageKey>) {
        self.error = error;
    }

    pub fn error(&self) -> Option<MessageKey> {
        self.error
    }

    pub fn is_cached(&self) -> bool {
        self.cached
    }

    /// Offline cached startup must not show a blocking spinner over cached rows.
    pub fn shows_blocking_spinner(&self) -> bool {
        self.loading && self.order.is_empty() && !self.cached
    }

    pub fn status(&self) -> PaneStatus {
        if self.shows_blocking_spinner() {
            return PaneStatus::loading(8);
        }
        if let Some(error) = self.error {
            return PaneStatus::error(error, true);
        }
        if self.search.is_active() {
            if self.search_row_count() == 0 {
                return PaneStatus::empty(MessageKey::MainSearchNoResults);
            }
            return PaneStatus::Ready;
        }
        if self.order.is_empty() {
            return PaneStatus::empty(MessageKey::MainNoChats);
        }
        PaneStatus::Ready
    }

    pub fn refresh_affordance(&self) -> Option<MessageKey> {
        if self.is_offline() || self.error.is_some() {
            Some(MessageKey::Retry)
        } else {
            None
        }
    }

    pub fn refresh_command(&self) -> Result<Command, MessageKey> {
        if self.is_offline() {
            Err(MessageKey::Offline)
        } else {
            Ok(Command::RefreshDialogs)
        }
    }

    pub fn set_viewport(&mut self, viewport_height: f32) {
        if viewport_height.is_finite() && viewport_height > 0.0 {
            self.viewport_height = viewport_height;
        }
    }

    pub fn set_scroll_offset(&mut self, offset: f32) {
        self.scroll_offset = if offset.is_finite() {
            offset.max(0.0)
        } else {
            0.0
        };
    }

    pub fn set_row_height(&mut self, row_height: f32) {
        if row_height.is_finite() && row_height > 0.0 {
            self.row_height = row_height;
        }
    }

    pub fn row_count(&self) -> usize {
        self.search_row_count()
    }

    /// Number of rows rendered for the active search tab (dialog rows or
    /// filtered message hits), or the full dialog list when not searching.
    fn search_row_count(&self) -> usize {
        if !self.search.is_active() {
            return self.order.len();
        }
        match self.search.tab() {
            ChatSearchTab::Chats => self.order.len() + self.search.result_messages.len(),
            ChatSearchTab::Channels | ChatSearchTab::Apps => self.order.len(),
            tab => self
                .search
                .result_messages
                .iter()
                .filter(|message| {
                    search_tabs::message_matches_search_tab(
                        tab,
                        message,
                        self.peers.get(&message.peer_id),
                    )
                })
                .count(),
        }
    }

    fn shows_search_message_rows(&self) -> bool {
        self.search.is_active() && self.search.tab().is_message_tab()
    }

    fn shows_chat_with_message_rows(&self) -> bool {
        self.search.is_active() && self.search.tab() == ChatSearchTab::Chats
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
        self.search
            .result_messages
            .iter()
            .filter(|message| {
                search_tabs::message_matches_search_tab(
                    tab,
                    message,
                    self.peers.get(&message.peer_id),
                )
            })
            .map(|message| self.message_row(message))
            .collect()
    }

    pub fn peer_ids(&self) -> &[PeerId] {
        &self.order
    }

    pub fn dialog(&self, peer_id: PeerId) -> Option<&Dialog> {
        self.dialogs.get(&peer_id)
    }

    pub fn peer(&self, peer_id: PeerId) -> Option<&Peer> {
        self.peers.get(&peer_id)
    }

    pub fn peer_by_username(&self, username: &str) -> Option<PeerId> {
        let username = username.trim().trim_start_matches('@');
        if username.is_empty() {
            return None;
        }
        self.peers
            .values()
            .find(|peer| {
                peer.username
                    .as_deref()
                    .is_some_and(|value| value.eq_ignore_ascii_case(username))
            })
            .map(|peer| peer.id)
    }

    pub fn set_peers(&mut self, peers: Vec<Peer>) {
        for peer in peers {
            let peer_id = peer.id;
            self.peers.insert(peer_id, peer);
            self.queue_peer_update(peer_id);
        }
        self.peers_revision = self.peers_revision.wrapping_add(1);
        if !self.folders.is_empty() {
            self.rebuild_folder_tabs();
        }
    }

    pub fn peers_revision(&self) -> u64 {
        self.peers_revision
    }

    fn queue_peer_update(&mut self, peer_id: PeerId) {
        if !self.peer_updates.contains(&peer_id) {
            self.peer_updates.push(peer_id);
        }
    }

    /// Drain peer ids whose metadata/avatar changed so active chat bubbles
    /// can be patched in place without rebuilding the virtual list.
    pub fn take_peer_updates(&mut self) -> Vec<PeerId> {
        std::mem::take(&mut self.peer_updates)
    }

    pub fn row(&self, peer_id: PeerId) -> Option<ChatRow> {
        let dialog = self.dialogs.get(&peer_id)?;
        let peer = self.peers.get(&peer_id);
        let preview = self.previews.get(&peer_id).map(String::as_str);
        let typing = self.typing.get(&peer_id).copied().unwrap_or(false);
        Some(row_for(dialog, peer, preview, typing))
    }

    pub fn rows(&self) -> Vec<ChatRow> {
        if self.shows_search_message_rows() {
            return self.search_message_rows();
        }
        let mut rows: Vec<ChatRow> = self
            .order
            .iter()
            .filter_map(|peer_id| self.row(*peer_id))
            .collect();
        if self.shows_chat_with_message_rows() {
            rows.extend(
                self.search
                    .result_messages
                    .iter()
                    .map(|message| self.message_row(message)),
            );
        }
        rows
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
        let rows = if self.shows_search_message_rows() {
            self.search_message_rows()
                .into_iter()
                .skip(range.start)
                .take(range.len())
                .collect()
        } else if self.shows_chat_with_message_rows() {
            let dialog_count = self.order.len();
            let mut rows = Vec::new();
            for index in range.start..range.end {
                if index < dialog_count {
                    if let Some(row) = self.row(self.order[index]) {
                        rows.push(row);
                    }
                } else if let Some(message) = self
                    .search
                    .result_messages
                    .get(index.saturating_sub(dialog_count))
                {
                    rows.push(self.message_row(message));
                }
            }
            rows
        } else {
            self.order[range.start..range.end]
                .iter()
                .filter_map(|peer_id| self.row(*peer_id))
                .collect()
        };
        (range, rows)
    }

    pub fn search(&self) -> &ChatSearch {
        &self.search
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
                    SearchPhase::NoResults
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

    pub fn context_action(
        &self,
        peer_id: PeerId,
        action: ChatContextAction,
    ) -> ContextActionOutcome {
        context_action_outcome(peer_id, action, self.dialogs.get(&peer_id))
    }

    pub fn folder_menu_items(&self, peer_id: PeerId) -> Vec<FolderMenuItem> {
        rows::folder_menu_items(
            self.dialogs.get(&peer_id),
            self.peers.get(&peer_id),
            &self.folders,
        )
    }

    /// Command that adds or removes `peer_id` from an existing dialog folder.
    pub fn toggle_folder_peer_command(
        &self,
        peer_id: PeerId,
        folder_id: FolderId,
    ) -> Option<Command> {
        if is_archive_folder(folder_id) {
            return None;
        }
        let dialog = self.dialogs.get(&peer_id)?;
        let folder = self.folders.iter().find(|folder| folder.id == folder_id)?;
        let include = !dialog_matches_folder(dialog, self.peers.get(&peer_id), folder);
        Some(Command::SetFolderPeer {
            folder_id,
            peer_id,
            include,
        })
    }

    /// Apply one live runtime event without a full rebuild for ordering
    /// updates.
    pub fn apply_event(&mut self, event: &Event) -> bool {
        match event {
            Event::MessageUpserted { message } | Event::MessageSendAcked { message, .. } => {
                self.on_message_upserted(message)
            }
            Event::MessageEdited { message } => self.on_message_edited(message),
            Event::MessageDeleted {
                peer_id,
                message_id,
            } => self.on_message_deleted(*peer_id, *message_id),
            Event::UnreadChanged {
                peer_id,
                unread_count,
            } => self.on_unread_changed(*peer_id, *unread_count),
            Event::TypingChanged { peer_id, typing } => self.on_typing_changed(*peer_id, *typing),
            Event::ReadReceiptChanged {
                peer_id,
                up_to_message_id,
            } => self.on_read_receipt_changed(*peer_id, *up_to_message_id),
            Event::SearchResults {
                request_id,
                query,
                messages,
            } => self.on_search_results(*request_id, query, messages),
            Event::PeerUpdated { peer } => self.apply_peer_updated(peer.clone()),
            Event::ChatJoined {
                peer_id, as_news, ..
            } => {
                let Some(mut peer) = self.peers.get(peer_id).cloned() else {
                    return false;
                };
                peer.apply_channel_join(*as_news);
                self.apply_peer_updated(peer)
            }
            Event::ChatLeft { peer_id, .. } => {
                let Some(mut peer) = self.peers.get(peer_id).cloned() else {
                    return false;
                };
                let mut membership = peer.membership();
                membership.joined = false;
                membership.in_news = false;
                let mut permissions = peer.effective_send_permissions();
                permissions.membership = membership;
                peer.send_permissions = Some(permissions);
                self.apply_peer_updated(peer)
            }
            Event::DialogPreviewUpdated { peer_id, preview } => {
                let changed = self
                    .previews
                    .get(peer_id)
                    .map(|existing| existing != preview)
                    .unwrap_or(true);
                if changed {
                    self.previews.insert(*peer_id, preview.clone());
                }
                changed
            }
            _ => false,
        }
    }

    fn apply_peer_updated(&mut self, peer: Peer) -> bool {
        let peer = merge_peer_avatar(self.peers.get(&peer.id), peer);
        let changed = self.peers.get(&peer.id) != Some(&peer);
        if changed {
            let peer_id = peer.id;
            self.peers.insert(peer_id, peer);
            self.queue_peer_update(peer_id);
            self.peers_revision = self.peers_revision.wrapping_add(1);
        }
        changed
    }

    fn on_search_results(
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

    fn on_message_upserted(&mut self, message: &Message) -> bool {
        let Some(dialog) = self.dialogs.get_mut(&message.peer_id) else {
            return false;
        };
        let mut changed = false;
        let mut reorder = false;
        let mut is_latest = message.id.0 <= 0;
        if message.id.0 > 0 {
            let newer = dialog
                .last_message_id
                .map(|id| message.id >= id)
                .unwrap_or(true);
            if newer {
                is_latest = true;
                if dialog.last_message_id != Some(message.id) {
                    dialog.last_message_id = Some(message.id);
                    changed = true;
                }
                if dialog.last_message_date != Some(message.date) {
                    dialog.last_message_date = Some(message.date);
                    changed = true;
                }
                if dialog.sort_key != message.date {
                    dialog.sort_key = message.date;
                    changed = true;
                    reorder = true;
                }
            }
        }
        if is_latest {
            let preview = message.preview_line().unwrap_or_default();
            let preview_changed = self
                .previews
                .get(&message.peer_id)
                .map(|existing| existing != &preview)
                .unwrap_or(true);
            if preview_changed {
                self.previews.insert(message.peer_id, preview);
                changed = true;
            }
        }
        if reorder {
            self.reorder_peer(message.peer_id);
        }
        changed
    }

    fn on_message_edited(&mut self, message: &Message) -> bool {
        let is_last = self
            .dialogs
            .get(&message.peer_id)
            .and_then(|dialog| dialog.last_message_id)
            == Some(message.id);
        if !is_last {
            return false;
        }
        let preview = message.preview_line().unwrap_or_default();
        if self.previews.get(&message.peer_id) == Some(&preview) {
            return false;
        }
        self.previews.insert(message.peer_id, preview);
        true
    }

    fn on_message_deleted(&mut self, peer_id: PeerId, message_id: MessageId) -> bool {
        let Some(dialog) = self.dialogs.get_mut(&peer_id) else {
            return false;
        };
        if dialog.last_message_id != Some(message_id) {
            return false;
        }
        dialog.last_message_id = None;
        self.previews.remove(&peer_id);
        true
    }

    fn on_unread_changed(&mut self, peer_id: PeerId, unread_count: u32) -> bool {
        let Some(dialog) = self.dialogs.get_mut(&peer_id) else {
            return false;
        };
        if dialog.unread_count == unread_count {
            return false;
        }
        dialog.unread_count = unread_count;
        self.rebuild_folder_tabs();
        true
    }

    fn on_typing_changed(&mut self, peer_id: PeerId, typing: bool) -> bool {
        if !self.dialogs.contains_key(&peer_id) {
            return false;
        }
        let previous = self.typing.insert(peer_id, typing);
        previous != Some(typing)
    }

    fn on_read_receipt_changed(&mut self, peer_id: PeerId, up_to: MessageId) -> bool {
        let Some(dialog) = self.dialogs.get_mut(&peer_id) else {
            return false;
        };
        let mut changed = false;
        if dialog.read_inbox_max_id != up_to.0 {
            dialog.read_inbox_max_id = up_to.0;
            changed = true;
        }
        let last_read = dialog
            .last_message_id
            .map(|last| last <= up_to)
            .unwrap_or(true);
        let mut unread_cleared = false;
        if last_read && dialog.unread_count != 0 {
            dialog.unread_count = 0;
            changed = true;
            unread_cleared = true;
        }
        if unread_cleared {
            self.rebuild_folder_tabs();
        }
        changed
    }

    fn matches_active_folder(&self, dialog: &Dialog) -> bool {
        let Some(folder_id) = self.active_folder else {
            return true;
        };
        self.folders
            .iter()
            .find(|folder| folder.id == folder_id)
            .map(|folder| dialog_matches_folder(dialog, self.peers.get(&dialog.peer_id), folder))
            .unwrap_or(false)
    }

    fn matches_deep_link_target(&self, peer_id: PeerId, target: &ChatSearchDeepLink) -> bool {
        if target.peer_id == Some(peer_id) {
            return true;
        }
        let Some(username) = target.username.as_deref() else {
            return false;
        };
        let Some(peer) = self.peers.get(&peer_id) else {
            return false;
        };
        peer.username
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(username))
            || peer.display_name.trim().eq_ignore_ascii_case(username)
    }

    fn matches_search(&self, peer_id: PeerId) -> bool {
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

    /// Message id targeted by an active deep-link search for `peer_id`.
    pub fn search_deep_link_message(&self, peer_id: PeerId) -> Option<MessageId> {
        let target = self.search.deep_link()?;
        if !self.matches_deep_link_target(peer_id, target) {
            return None;
        }
        target.message_id
    }

    fn matches_filters(&self, peer_id: PeerId) -> bool {
        let Some(dialog) = self.dialogs.get(&peer_id) else {
            return false;
        };
        self.matches_active_folder(dialog) && self.matches_search(peer_id)
    }

    fn compare(&self, a: PeerId, b: PeerId) -> Ordering {
        let Some(da) = self.dialogs.get(&a) else {
            return Ordering::Equal;
        };
        let Some(db) = self.dialogs.get(&b) else {
            return Ordering::Equal;
        };
        db.pinned
            .cmp(&da.pinned)
            .then_with(|| db.sort_key.cmp(&da.sort_key))
            .then_with(|| a.cmp(&b))
    }

    fn rebuild_order(&mut self) {
        let mut order: Vec<PeerId> = self
            .dialogs
            .keys()
            .copied()
            .filter(|peer_id| self.matches_filters(*peer_id))
            .collect();
        order.sort_by(|a, b| self.compare(*a, *b));
        self.order = order;
        self.full_sorts += 1;
        self.rebuild_folder_tabs();
    }

    fn reorder_peer(&mut self, peer_id: PeerId) -> bool {
        if !self.dialogs.contains_key(&peer_id) {
            return false;
        }
        self.order.retain(|existing| *existing != peer_id);
        if !self.matches_filters(peer_id) {
            return true;
        }
        let position = self
            .order
            .iter()
            .position(|existing| self.compare(peer_id, *existing) == Ordering::Less)
            .unwrap_or(self.order.len());
        self.order.insert(position, peer_id);
        self.incremental_reorders += 1;
        true
    }
}

#[cfg(test)]
mod tests;
