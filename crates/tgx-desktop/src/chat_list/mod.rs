//! Chat list state: folders, search, selection, incremental ordering, and
//! virtualized row rendering.

pub mod rows;
pub mod search;
pub mod virtualize;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Instant;

use tgx_core::api::{Command, ConnectionState, Event, RequestId};
use tgx_core::model::{Dialog, Folder, FolderId, Message, MessageId, Peer, PeerId};

use crate::i18n::MessageKey;
use crate::view_state::PaneStatus;

pub use rows::{
    avatar_color, avatar_initials, context_action_outcome, dialog_matches_folder, format_time,
    format_unread_count, row_for, ChatContextAction, ChatRow, ContextActionOutcome, FolderTab,
    MAX_UNREAD_DISPLAY,
};
pub use search::{ChatSearch, SearchPhase, SEARCH_DEBOUNCE};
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
    if peer.avatar_ref.is_none() {
        peer.avatar_ref = existing.and_then(|existing| existing.avatar_ref.clone());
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
        if self.search.is_active() && self.search_phase() == SearchPhase::NoResults {
            return PaneStatus::empty(MessageKey::MainSearchNoResults);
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
        self.order.len()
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
        self.order
            .iter()
            .filter_map(|peer_id| self.row(*peer_id))
            .collect()
    }

    /// Bounded visible rows for the current viewport and scroll offset.
    pub fn visible_rows(&self) -> (VisibleRange, Vec<ChatRow>) {
        let range = visible_range(
            self.order.len(),
            self.row_height,
            self.viewport_height,
            self.scroll_offset,
            self.overscan,
        );
        let rows = self.order[range.start..range.end]
            .iter()
            .filter_map(|peer_id| self.row(*peer_id))
            .collect();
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
                if self.order.is_empty() {
                    SearchPhase::NoResults
                } else {
                    SearchPhase::Results
                }
            }
        }
    }

    pub fn set_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        if self.search.set_query(query, now) {
            self.rebuild_order();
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
            Event::PeerUpdated { peer } => {
                let peer = merge_peer_avatar(self.peers.get(&peer.id), peer.clone());
                let changed = self.peers.get(&peer.id) != Some(&peer);
                if changed {
                    let peer_id = peer.id;
                    self.peers.insert(peer_id, peer);
                    self.queue_peer_update(peer_id);
                    self.peers_revision = self.peers_revision.wrapping_add(1);
                }
                changed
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
        if message.id.0 > 0 {
            let newer = dialog
                .last_message_id
                .map(|id| message.id >= id)
                .unwrap_or(true);
            if newer {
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
        let preview_changed = self
            .previews
            .get(&message.peer_id)
            .map(|preview| preview != &message.text)
            .unwrap_or(true);
        if preview_changed {
            self.previews.insert(message.peer_id, message.text.clone());
            changed = true;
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
        if self.previews.get(&message.peer_id) == Some(&message.text) {
            return false;
        }
        self.previews.insert(message.peer_id, message.text.clone());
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

    fn matches_search(&self, peer_id: PeerId) -> bool {
        if !self.search.is_active() {
            return true;
        }
        let title = self
            .peers
            .get(&peer_id)
            .map(|peer| peer.display_name.as_str())
            .unwrap_or("");
        let preview = self
            .previews
            .get(&peer_id)
            .map(String::as_str)
            .unwrap_or("");
        self.search.matches(peer_id, title, preview)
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
mod tests {
    use super::*;
    use tgx_core::model::{FolderRule, PeerKind};

    fn peer(id: i64, name: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::User,
            username: None,
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
        }
    }

    fn dialog(id: i64, unread: u32, sort_key: i64) -> Dialog {
        Dialog {
            peer_id: PeerId(id),
            folder_id: None,
            pinned: false,
            unread_count: unread,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(sort_key as i32)),
            last_message_date: Some(sort_key),
            mute_until: None,
            sort_key,
        }
    }

    fn message(id: i64, peer_id: i64, text: &str) -> Message {
        Message {
            id: MessageId(id as i32),
            peer_id: PeerId(peer_id),
            sender_id: None,
            date: id,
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
            send_state: tgx_core::model::SendState::Sent,
            local_id: None,
        }
    }

    fn folder(id: i32, title: &str, peers: &[i64]) -> Folder {
        Folder {
            id: FolderId(id),
            title: title.to_string(),
            emoticon: None,
            order: 0,
            rules: peers
                .iter()
                .map(|peer| FolderRule {
                    kind: "peer".to_string(),
                    value: peer.to_string(),
                    include: true,
                })
                .collect(),
        }
    }

    #[test]
    fn event_driven_ordering_updates_without_full_rebuild() {
        let mut list = ChatListState::new();
        list.apply_dialogs(
            vec![dialog(10, 0, 100), dialog(11, 0, 90), dialog(12, 0, 80)],
            vec![peer(10, "A"), peer(11, "B"), peer(12, "C")],
        );
        assert_eq!(list.peer_ids(), &[PeerId(10), PeerId(11), PeerId(12)]);
        assert_eq!(list.full_sorts, 1);
        assert_eq!(list.incremental_reorders, 0);

        // New message in chat C bumps it to the top with one incremental move.
        let mut incoming = message(90, 12, "hello");
        incoming.date = 200;
        assert!(list.apply_event(&Event::MessageUpserted { message: incoming }));
        assert_eq!(list.peer_ids(), &[PeerId(12), PeerId(10), PeerId(11)]);
        assert_eq!(list.full_sorts, 1);
        assert_eq!(list.incremental_reorders, 1);
        assert_eq!(list.row(PeerId(12)).unwrap().last_message, "hello");

        // Edit updates preview for the last message only.
        let mut edited = message(90, 12, "edited");
        edited.date = 200;
        assert!(list.apply_event(&Event::MessageEdited { message: edited }));
        assert_eq!(list.row(PeerId(12)).unwrap().last_message, "edited");

        // Unread/typing/read receipt updates don't rebuild ordering.
        assert!(list.apply_event(&Event::UnreadChanged {
            peer_id: PeerId(11),
            unread_count: 3,
        }));
        assert!(list.apply_event(&Event::TypingChanged {
            peer_id: PeerId(11),
            typing: true,
        }));
        assert_eq!(list.row(PeerId(11)).unwrap().unread_count, 3);
        assert!(list.row(PeerId(11)).unwrap().typing);
        assert_eq!(list.full_sorts, 1);
        assert!(list.apply_event(&Event::ReadReceiptChanged {
            peer_id: PeerId(11),
            up_to_message_id: MessageId(90),
        }));
        assert_eq!(list.row(PeerId(11)).unwrap().unread_count, 0);
        assert_eq!(list.full_sorts, 1);
    }

    #[test]
    fn folders_filter_rows_and_report_counts() {
        let mut list = ChatListState::new();
        list.apply_dialogs(
            vec![dialog(10, 2, 100), dialog(11, 1, 90)],
            vec![peer(10, "Alice"), peer(11, "Bob")],
        );
        list.apply_folders(vec![folder(2, "Work", &[10])]);
        let tabs = list.folder_tabs();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].folder_id, None);
        assert_eq!(tabs[0].chat_count, 2);
        assert_eq!(tabs[0].unread_count, 3);
        assert!(tabs[0].active);
        assert_eq!(tabs[1].folder_id, Some(FolderId(2)));
        assert_eq!(tabs[1].chat_count, 1);
        assert_eq!(tabs[1].unread_count, 2);

        assert!(list.set_active_folder(Some(FolderId(2))));
        assert_eq!(list.peer_ids(), &[PeerId(10)]);
        assert!(list.folder_tabs()[1].active);
        assert!(!list.set_active_folder(Some(FolderId(2))));
        assert!(list.set_active_folder(None));
        assert_eq!(list.row_count(), 2);
    }

    #[test]
    fn folder_type_rules_match_groups_and_broadcasts() {
        let mut list = ChatListState::new();
        let mut group_peer = peer(10, "Group");
        group_peer.kind = PeerKind::Supergroup;
        let mut channel_peer = peer(11, "Channel");
        channel_peer.kind = PeerKind::Channel;
        list.apply_dialogs(
            vec![dialog(10, 3, 100), dialog(11, 5, 90)],
            vec![group_peer, channel_peer],
        );
        let groups = Folder {
            id: FolderId(2),
            title: "Groups".to_string(),
            emoticon: None,
            order: 0,
            rules: vec![FolderRule {
                kind: "groups".to_string(),
                value: "true".to_string(),
                include: true,
            }],
        };
        let broadcasts = Folder {
            id: FolderId(3),
            title: "Channels".to_string(),
            emoticon: None,
            order: 1,
            rules: vec![FolderRule {
                kind: "broadcasts".to_string(),
                value: "true".to_string(),
                include: true,
            }],
        };
        list.apply_folders(vec![groups, broadcasts]);
        let tabs = list.folder_tabs();
        assert_eq!(tabs[1].chat_count, 1);
        assert_eq!(tabs[1].unread_count, 3);
        assert_eq!(tabs[2].chat_count, 1);
        assert_eq!(tabs[2].unread_count, 5);

        assert!(list.set_active_folder(Some(FolderId(3))));
        assert_eq!(list.peer_ids(), &[PeerId(11)]);
    }

    #[test]
    fn offline_cached_state_has_rows_banner_and_no_spinner() {
        let mut list = ChatListState::new();
        list.set_connection(ConnectionState::Disconnected);
        list.apply_cached(
            vec![dialog(10, 1, 100)],
            vec![peer(10, "Alice")],
            vec![(PeerId(10), "hi".to_string())],
        );
        assert!(list.is_cached());
        assert!(list.is_offline());
        assert!(!list.shows_blocking_spinner());
        assert_eq!(list.row_count(), 1);
        assert_eq!(list.refresh_affordance(), Some(MessageKey::Retry));
        assert_eq!(list.refresh_command(), Err(MessageKey::Offline));
        assert!(matches!(list.status(), PaneStatus::Ready));

        list.set_connection(ConnectionState::Connected);
        assert_eq!(list.refresh_affordance(), None);
        assert_eq!(list.refresh_command(), Ok(Command::RefreshDialogs));
    }

    #[test]
    fn context_actions_route_mark_read_and_defer_unsupported() {
        let mut list = ChatListState::new();
        list.apply_dialogs(vec![dialog(10, 2, 100)], vec![peer(10, "Alice")]);
        assert_eq!(
            list.context_action(PeerId(10), ChatContextAction::MarkRead),
            ContextActionOutcome::Command(Command::MarkRead {
                peer_id: PeerId(10),
                up_to_message_id: MessageId(100),
            })
        );
        assert_eq!(
            list.context_action(PeerId(10), ChatContextAction::Pin),
            ContextActionOutcome::Deferred {
                action: ChatContextAction::Pin,
                message: MessageKey::MainActionUnavailable,
            }
        );
        assert_eq!(
            list.context_action(PeerId(99), ChatContextAction::MarkRead),
            ContextActionOutcome::Error {
                message: MessageKey::MainChatNotFound,
            }
        );
    }

    #[test]
    fn row_view_model_includes_avatar_name_time_unread_pin_mute_typing() {
        let mut list = ChatListState::new();
        let mut pinned = dialog(10, 4, 100);
        pinned.pinned = true;
        pinned.mute_until = Some(i64::MAX);
        list.apply_dialogs_with_previews(
            vec![pinned],
            vec![peer(10, "Ada Lovelace")],
            vec![(PeerId(10), "preview".to_string())],
        );
        list.apply_event(&Event::TypingChanged {
            peer_id: PeerId(10),
            typing: true,
        });
        let row = list.row(PeerId(10)).unwrap();
        assert_eq!(row.title, "Ada Lovelace");
        assert_eq!(row.avatar_initials, "AL");
        assert_eq!(row.avatar_color, avatar_color(PeerId(10)));
        assert_eq!(row.last_message, "preview");
        assert_eq!(row.last_message_time, Some(format_time(100)));
        assert_eq!(row.unread_count, 4);
        assert!(row.pinned);
        assert!(row.muted);
        assert!(row.typing);
    }

    #[test]
    fn peer_updated_and_dialog_preview_events_refresh_row() {
        let mut list = ChatListState::new();
        list.apply_dialogs(vec![dialog(10, 0, 100)], vec![peer(10, "Ada")]);
        let mut updated_peer = peer(10, "Ada");
        updated_peer.avatar_ref = Some("/tmp/peer_10_1.jpg".to_string());
        assert!(list.apply_event(&Event::PeerUpdated { peer: updated_peer }));
        assert!(list.apply_event(&Event::DialogPreviewUpdated {
            peer_id: PeerId(10),
            preview: "Hello from Telegram".to_string(),
        }));
        let row = list.row(PeerId(10)).unwrap();
        assert_eq!(row.avatar_path.as_deref(), Some("/tmp/peer_10_1.jpg"));
        assert_eq!(row.last_message, "Hello from Telegram");

        list.apply_dialogs(vec![dialog(10, 0, 100)], vec![peer(10, "Ada")]);
        assert_eq!(
            list.row(PeerId(10)).unwrap().avatar_path.as_deref(),
            Some("/tmp/peer_10_1.jpg")
        );

        assert!(!list.apply_event(&Event::PeerUpdated {
            peer: peer(10, "Ada")
        }));
        assert_eq!(
            list.row(PeerId(10)).unwrap().avatar_path.as_deref(),
            Some("/tmp/peer_10_1.jpg")
        );
    }
}
