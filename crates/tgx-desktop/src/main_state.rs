//! Main shell state: responsive panes, navigation, overlays, chat list, and
//! runtime event application.

use std::collections::BTreeSet;

use tgx_core::api::{Command, ConnectionState, Event, HistoryDirection};
use tgx_core::model::{FolderId, Message, MessageId, PeerId};
use tgx_core::session::unix_timestamp;

use crate::banner::ConnectionBanner;
use crate::bots::BotUiState;
use crate::chat_list::{ChatContextAction, ChatListState, ContextActionOutcome};
use crate::community::CommunityState;
use crate::composer::formatting::ScheduledState;
use crate::composer::ComposerState;
use crate::i18n::MessageKey;
use crate::layout::{LayoutMode, LayoutPlan};
use crate::media::{PhotoViewer, ViewerItem};
use crate::menu::{AppMenu, MenuAction, MenuRoute, SettingsSection};
use crate::message_list::{
    ChatHeaderState, HistoryKey, HistoryKeyOutcome, MessageActionOutcome, MessageContextAction,
    MessageListItem, MessageListState,
};
use crate::news::NewsState;
use crate::overlay::{OverlayFocus, OverlayKind, OverlayStack};
use crate::search::MessageSearchState;
use crate::shortcuts::{Shortcut, ShortcutMap};
use crate::tools::ToolsState;
use crate::view_state::{MainPane, MainScreenStates, PaneStatus};

pub const HISTORY_PAGE_LIMIT: u32 = 50;
const HISTORY_CACHE_CHATS: usize = 8;
const HISTORY_CACHE_MESSAGES: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NarrowPane {
    ChatList,
    Chat,
    Info,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoPanel {
    ChatInfo,
    Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PaneSet {
    pub folder_rail: bool,
    pub chat_list: bool,
    pub chat_pane: bool,
    pub info_panel: bool,
    pub settings: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainFocus {
    ChatList,
    Search,
    Composer,
    Info,
    Settings,
}

impl MainFocus {
    pub(crate) fn overlay_focus(self) -> OverlayFocus {
        match self {
            Self::ChatList => OverlayFocus::List,
            Self::Search => OverlayFocus::Search,
            Self::Composer => OverlayFocus::Content,
            Self::Info | Self::Settings => OverlayFocus::Content,
        }
    }
}

pub type ChatPaneState = MessageListState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutOutcome {
    Handled,
    Send,
    Newline,
    Ignored,
}

/// Queued media stream chunk received from the runtime actor for progressive
/// playback buffering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingStreamChunk {
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub offset: u64,
    pub bytes: Vec<u8>,
    pub total_size: Option<u64>,
    pub eof: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MainState {
    pub width: u32,
    pub layout: LayoutPlan,
    pub folder_id: Option<FolderId>,
    pub chat_list: ChatListState,
    pub chat_pane: ChatPaneState,
    pub community: CommunityState,
    pub history_cache: Vec<(PeerId, Vec<Message>)>,
    pub news: NewsState,
    pub tools: ToolsState,
    pub message_search: MessageSearchState,
    pub pending_search_jump: Option<(PeerId, MessageId)>,
    pub header: ChatHeaderState,
    pub composer: ComposerState,
    pub scheduled: ScheduledState,
    pub bots: BotUiState,
    pub revealed_spoilers: BTreeSet<MessageId>,
    pub incoming_stream_chunks: Vec<IncomingStreamChunk>,
    pub info_panel: Option<InfoPanel>,
    pub settings: Option<SettingsSection>,
    pub viewer: Option<PhotoViewer>,
    pub narrow_stack: Vec<NarrowPane>,
    pub overlays: OverlayStack,
    pub banner: ConnectionBanner,
    pub menu: AppMenu,
    pub shortcuts: ShortcutMap,
    pub focus: MainFocus,
    pub screens: MainScreenStates,
}

impl MainState {
    pub fn new(width: u32) -> Self {
        let mut narrow_stack = Vec::new();
        if LayoutMode::for_width(width) == LayoutMode::Narrow {
            narrow_stack.push(NarrowPane::ChatList);
        }
        let mut state = Self {
            width,
            layout: LayoutPlan::for_width(width),
            folder_id: None,
            chat_list: ChatListState::new(),
            chat_pane: ChatPaneState::default(),
            community: CommunityState::default(),
            history_cache: Vec::new(),
            news: NewsState::default(),
            tools: ToolsState::default(),
            message_search: MessageSearchState::new(),
            pending_search_jump: None,
            header: ChatHeaderState::default(),
            composer: ComposerState::default(),
            scheduled: ScheduledState::default(),
            bots: BotUiState::default(),
            revealed_spoilers: BTreeSet::new(),
            incoming_stream_chunks: Vec::new(),
            info_panel: None,
            settings: None,
            viewer: None,
            narrow_stack,
            overlays: OverlayStack::new(),
            banner: ConnectionBanner::new(),
            menu: AppMenu::default(),
            shortcuts: ShortcutMap::default(),
            focus: MainFocus::ChatList,
            screens: MainScreenStates::default(),
        };
        state.refresh_screens();
        state
    }

    pub fn apply_width(&mut self, width: u32) -> LayoutMode {
        self.width = width;
        self.layout = LayoutPlan::for_width(width);
        if self.layout.mode == LayoutMode::Narrow {
            if self.narrow_stack.is_empty() {
                self.narrow_stack.push(NarrowPane::ChatList);
                if self.chat_pane.peer_id.is_some() {
                    self.narrow_stack.push(NarrowPane::Chat);
                }
                if self.info_panel.is_some() {
                    self.narrow_stack.push(NarrowPane::Info);
                }
                if self.settings.is_some() {
                    self.narrow_stack.push(NarrowPane::Settings);
                }
            }
        } else {
            self.narrow_stack.clear();
        }
        self.layout.mode
    }

    pub fn visible_panes(&self) -> PaneSet {
        match self.layout.mode {
            LayoutMode::Wide => PaneSet {
                folder_rail: true,
                chat_list: true,
                chat_pane: self.chat_pane.peer_id.is_some(),
                info_panel: self.info_panel.is_some(),
                settings: self.settings.is_some(),
            },
            LayoutMode::Medium => PaneSet {
                folder_rail: false,
                chat_list: true,
                chat_pane: self.chat_pane.peer_id.is_some(),
                info_panel: self.info_panel.is_some(),
                settings: self.settings.is_some(),
            },
            LayoutMode::Narrow => {
                let current = self
                    .narrow_stack
                    .last()
                    .copied()
                    .unwrap_or(NarrowPane::ChatList);
                PaneSet {
                    folder_rail: false,
                    chat_list: current == NarrowPane::ChatList,
                    chat_pane: current == NarrowPane::Chat,
                    info_panel: current == NarrowPane::Info,
                    settings: current == NarrowPane::Settings,
                }
            }
        }
    }

    pub fn open_chat(&mut self, peer_id: PeerId) {
        if self
            .chat_pane
            .peer_id
            .is_some_and(|current| current != peer_id)
        {
            self.cache_current_history();
        }
        let peer = self.chat_list.peer(peer_id).cloned();
        let dialog = self.chat_list.dialog(peer_id).cloned();
        self.chat_pane.select(peer_id);
        if let Some(dialog) = &dialog {
            self.chat_pane.set_unread_count(dialog.unread_count);
        }
        if let Some(cached) = self
            .history_cache
            .iter()
            .find(|(cached_peer, _)| *cached_peer == peer_id)
            .map(|(_, messages)| messages.clone())
        {
            self.chat_pane.apply_cached(peer_id, cached);
        }
        self.header.load(peer_id, peer.as_ref(), dialog.as_ref());
        self.composer.select_peer(peer_id);
        self.tools.autocomplete.clear();
        self.tools.close_picker();
        self.focus = MainFocus::Composer;
        if self.layout.mode == LayoutMode::Narrow {
            self.narrow_stack.retain(|pane| *pane != NarrowPane::Chat);
            self.narrow_stack.push(NarrowPane::Chat);
        }
        self.refresh_screens();
    }

    pub fn cache_current_history(&mut self) {
        let Some(peer_id) = self.chat_pane.peer_id else {
            return;
        };
        if self.chat_pane.messages.is_empty() {
            return;
        }
        let mut messages = self.chat_pane.messages.clone();
        if messages.len() > HISTORY_CACHE_MESSAGES {
            let keep_from = messages.len() - HISTORY_CACHE_MESSAGES;
            messages.drain(..keep_from);
        }
        self.history_cache.retain(|(cached, _)| *cached != peer_id);
        self.history_cache.push((peer_id, messages));
        if self.history_cache.len() > HISTORY_CACHE_CHATS {
            self.history_cache.remove(0);
        }
    }

    pub fn mark_read_command(&self, peer_id: PeerId) -> Option<Command> {
        let dialog = self.chat_list.dialog(peer_id)?;
        let up_to_message_id = dialog.last_message_id?;
        Some(Command::MarkRead {
            peer_id,
            up_to_message_id,
        })
    }

    pub fn load_history_command(&self, peer_id: PeerId) -> Command {
        Command::LoadHistory {
            peer_id,
            anchor: None,
            limit: HISTORY_PAGE_LIMIT,
            direction: HistoryDirection::Older,
        }
    }

    pub fn open_info(&mut self, panel: InfoPanel) {
        self.info_panel = Some(panel);
        self.focus = MainFocus::Info;
        if self.layout.mode == LayoutMode::Narrow {
            self.push_narrow(NarrowPane::Info);
        }
        self.refresh_screens();
    }

    pub fn open_settings(&mut self, section: SettingsSection) {
        self.settings = Some(section);
        self.focus = MainFocus::Settings;
        if self.layout.mode == LayoutMode::Narrow {
            self.push_narrow(NarrowPane::Settings);
        }
        self.refresh_screens();
    }

    pub fn select_folder(&mut self, folder_id: Option<FolderId>) -> bool {
        self.folder_id = folder_id;
        let changed = self.chat_list.set_active_folder(folder_id);
        self.refresh_screens();
        changed
    }

    /// Update the local chat-list search query and refresh pane states.
    pub fn set_search_query(&mut self, query: impl Into<String>, now: std::time::Instant) -> bool {
        let changed = self.chat_list.set_query(query, now);
        self.refresh_screens();
        changed
    }

    pub fn back(&mut self) -> bool {
        if self.layout.mode == LayoutMode::Narrow {
            if self.narrow_stack.len() > 1 {
                self.narrow_stack.pop();
                self.refresh_screens();
                return true;
            }
            return false;
        }
        if self.info_panel.take().is_some() {
            self.refresh_screens();
            return true;
        }
        if self.settings.take().is_some() {
            self.refresh_screens();
            return true;
        }
        if self.chat_pane.peer_id.take().is_some() {
            self.chat_pane = ChatPaneState::default();
            self.header = ChatHeaderState::default();
            self.composer.clear_peer();
            self.refresh_screens();
            return true;
        }
        false
    }

    fn push_narrow(&mut self, pane: NarrowPane) {
        self.narrow_stack.retain(|existing| *existing != pane);
        self.narrow_stack.push(pane);
    }

    pub fn open_menu(&mut self) {
        self.menu.open();
    }

    pub fn close_menu(&mut self) {
        self.menu.close();
    }

    pub fn activate_menu(&mut self, action: MenuAction) -> MenuRoute {
        let route = self.menu.activate(action);
        match route {
            MenuRoute::Overlay(kind) => {
                let opener = self.focus.overlay_focus();
                self.overlays.push(kind, opener);
            }
            MenuRoute::Settings(section) => self.open_settings(section),
            MenuRoute::LogoutPrompt => {}
        }
        route
    }

    pub fn open_photo_viewer(&mut self, items: Vec<ViewerItem>, index: usize) -> bool {
        if items.is_empty() {
            return false;
        }
        self.viewer = Some(PhotoViewer::open(items, index));
        let opener = self.focus.overlay_focus();
        self.overlays.push(OverlayKind::ImageViewer, opener);
        true
    }

    pub fn close_photo_viewer(&mut self) {
        self.viewer = None;
        if self
            .overlays
            .top()
            .is_some_and(|entry| entry.kind == OverlayKind::ImageViewer)
        {
            self.overlays.close_top();
        }
    }

    pub fn close_top_overlay(&mut self) -> Option<crate::overlay::OverlayEntry> {
        let closed = self.overlays.close_top();
        if closed
            .as_ref()
            .is_some_and(|entry| entry.kind == OverlayKind::ImageViewer)
        {
            self.viewer = None;
        }
        closed
    }

    pub fn apply_shortcut(&mut self, shortcut: Shortcut) -> ShortcutOutcome {
        match shortcut {
            Shortcut::FocusSearch => {
                self.focus = MainFocus::Search;
                ShortcutOutcome::Handled
            }
            Shortcut::OpenSettings => {
                self.open_settings(SettingsSection::Account);
                ShortcutOutcome::Handled
            }
            Shortcut::NextChat => self.cycle_chat(1),
            Shortcut::PreviousChat => self.cycle_chat(-1),
            Shortcut::CloseOverlay => {
                if self.overlays.close_top().is_some() {
                    return ShortcutOutcome::Handled;
                }
                if self.menu.open {
                    self.menu.close();
                    return ShortcutOutcome::Handled;
                }
                if self.info_panel.is_some() || self.settings.is_some() {
                    self.info_panel = None;
                    self.settings = None;
                    if self.layout.mode == LayoutMode::Narrow {
                        self.narrow_stack.retain(|pane| {
                            *pane != NarrowPane::Info && *pane != NarrowPane::Settings
                        });
                    }
                    self.refresh_screens();
                    return ShortcutOutcome::Handled;
                }
                if self.back() {
                    ShortcutOutcome::Handled
                } else {
                    ShortcutOutcome::Ignored
                }
            }
            Shortcut::Send => ShortcutOutcome::Send,
            Shortcut::Newline => ShortcutOutcome::Newline,
        }
    }

    fn cycle_chat(&mut self, delta: i32) -> ShortcutOutcome {
        let ids = self.chat_list.peer_ids();
        if ids.is_empty() {
            return ShortcutOutcome::Ignored;
        }
        let current = self.chat_pane.peer_id;
        let index = current
            .and_then(|peer_id| ids.iter().position(|id| *id == peer_id))
            .map(|index| index as i32)
            .unwrap_or(if delta > 0 { -1 } else { 0 });
        let next = (index + delta).rem_euclid(ids.len() as i32) as usize;
        let peer_id = ids[next];
        self.open_chat(peer_id);
        ShortcutOutcome::Handled
    }

    pub fn apply_event(&mut self, event: &Event) -> Vec<Command> {
        self.banner.apply_event(event);
        self.chat_list.apply_event(event);
        self.header.apply_event(event);
        self.composer.apply_upload_event(event);
        self.bots.apply_event(event);
        self.tools.apply_event(event);
        self.community.apply_event(event);
        if matches!(
            event,
            Event::BotCommandsLoaded { .. } | Event::DialogsLoaded { .. }
        ) {
            self.refresh_autocomplete();
        }
        if let Event::SearchResults {
            request_id,
            query,
            messages,
        } = event
        {
            self.message_search.on_results(*request_id, query, messages);
        }
        let mut commands = self.chat_pane.apply_event(event);
        match event {
            Event::NewsFeedLoaded { page, .. } => {
                self.news.apply_page(page);
                if self.news.open {
                    if let Some(position) = self.news.read_frontier_command(page) {
                        commands.push(Command::ReadNewsFeed { position });
                    }
                }
            }
            Event::NewsReadMarked { position, .. } => {
                self.news.apply_read_marked(position);
            }
            Event::NewsFeedFailed { error, .. } => {
                if crate::news::news_error_is_unavailable(error) {
                    self.news.mark_unavailable();
                } else {
                    self.news.mark_failed();
                }
            }
            Event::DialogsLoaded { dialogs, peers, .. } => {
                self.chat_list.apply_dialogs(dialogs.clone(), peers.clone());
                if let Some(peer_id) = self.chat_pane.peer_id {
                    let peer = self.chat_list.peer(peer_id).cloned();
                    let dialog = self.chat_list.dialog(peer_id).cloned();
                    self.header.load(peer_id, peer.as_ref(), dialog.as_ref());
                }
            }
            Event::FolderListLoaded { folders, .. } => {
                self.chat_list.apply_folders(folders.clone());
            }
            Event::ConnectionChanged { state } => self.chat_list.set_connection(*state),
            Event::Reconnected { .. } => {
                self.chat_list.set_connection(ConnectionState::Connected);
                commands.push(Command::RefreshDialogs);
            }
            Event::ScheduledMessagesLoaded {
                peer_id, messages, ..
            } => {
                if messages.len() == 1 && !self.scheduled.messages(*peer_id).is_empty() {
                    self.scheduled.upsert_for_peer(*peer_id, messages.clone());
                } else {
                    self.scheduled.set_for_peer(*peer_id, messages.clone());
                }
            }
            Event::ScheduledMessagesDeleted {
                peer_id,
                message_ids,
                ..
            } => {
                self.scheduled.remove_ids(*peer_id, message_ids);
            }
            Event::MediaChunkLoaded {
                peer_id,
                message_id,
                offset,
                bytes,
                total_size,
                eof,
                ..
            } => {
                self.incoming_stream_chunks.push(IncomingStreamChunk {
                    peer_id: *peer_id,
                    message_id: *message_id,
                    offset: *offset,
                    bytes: bytes.clone(),
                    total_size: *total_size,
                    eof: *eof,
                });
            }
            Event::ChatLeft { .. } => {
                self.info_panel = None;
                self.community.close_reaction_picker();
                commands.push(Command::RefreshDialogs);
            }
            Event::ChatCreated { .. } | Event::InviteLinkJoined { .. } => {
                commands.push(Command::RefreshDialogs);
            }
            _ => {}
        }
        self.resolve_pending_search_jump();
        self.refresh_screens();
        commands
    }

    pub fn refresh_screens(&mut self) {
        self.screens.chat_list = self.chat_list.status();
        self.screens.folder_rail = PaneStatus::Ready;
        self.screens.chat_pane = match self.chat_pane.peer_id {
            None => PaneStatus::empty(MessageKey::MainChatEmpty),
            Some(_) if self.chat_pane.loading_history && !self.chat_pane.cached_loaded => {
                PaneStatus::loading(4)
            }
            Some(_) => PaneStatus::Ready,
        };
        self.screens.info_panel = if self.info_panel.is_some() {
            PaneStatus::Ready
        } else {
            PaneStatus::empty(MessageKey::MainInfoEmpty)
        };
        self.screens.settings = PaneStatus::Ready;
    }

    pub fn pane_status(&self, pane: MainPane) -> &PaneStatus {
        self.screens.get(pane)
    }

    pub fn context_action(
        &mut self,
        peer_id: PeerId,
        action: ChatContextAction,
    ) -> ContextActionOutcome {
        self.chat_list.context_action(peer_id, action)
    }

    pub fn current_timestamp() -> i64 {
        unix_timestamp() as i64
    }

    pub fn apply_cached_history(&mut self, peer_id: PeerId, messages: Vec<Message>) {
        self.chat_pane.apply_cached(peer_id, messages);
        self.refresh_screens();
    }

    pub fn load_older_history(&mut self) -> Option<Command> {
        self.chat_pane.history_page_command(HistoryDirection::Older)
    }

    pub fn load_newer_history(&mut self) -> Option<Command> {
        self.chat_pane.history_page_command(HistoryDirection::Newer)
    }

    pub fn recover_history_gap(&mut self) -> Option<Command> {
        self.chat_pane.recover_gap_command()
    }

    pub fn update_visible_read(&mut self, now: std::time::Instant) -> bool {
        self.chat_pane.update_visible_read(now)
    }

    pub fn tick_read(&mut self, now: std::time::Instant) -> Option<Command> {
        self.chat_pane.tick_read(now)
    }

    pub fn perform_message_action(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        action: MessageContextAction,
        forward_to: Option<PeerId>,
    ) -> MessageActionOutcome {
        self.chat_pane
            .perform_action(peer_id, message_id, action, forward_to)
    }

    pub fn confirm_pending_delete(&mut self) -> Option<Command> {
        self.chat_pane.confirm_pending_delete()
    }

    pub fn cancel_pending_delete(&mut self) {
        self.chat_pane.cancel_pending_delete();
    }

    pub fn handle_history_key(&mut self, key: HistoryKey) -> HistoryKeyOutcome {
        self.chat_pane.handle_history_key(key)
    }

    pub fn message_items(&self) -> Vec<MessageListItem> {
        self.chat_pane.items(&self.chat_list)
    }

    pub fn toggle_header_search(&mut self) -> bool {
        self.header.toggle_search()
    }

    pub fn toggle_header_menu(&mut self) -> bool {
        self.header.toggle_menu()
    }

    pub fn jump_to_bottom(&mut self) -> Option<MessageId> {
        self.chat_pane.jump_to_bottom()
    }

    pub fn jump_to_message(&mut self, message_id: MessageId) -> bool {
        self.chat_pane.jump_to_message(message_id)
    }

    /// Jump immediately when the target is loaded, otherwise remember the
    /// target so the next matching history/message event can complete it.
    pub fn request_jump_to_message(&mut self, peer_id: PeerId, message_id: MessageId) -> bool {
        if self.chat_pane.peer_id == Some(peer_id) && self.chat_pane.jump_to_message(message_id) {
            self.pending_search_jump = None;
            true
        } else {
            self.pending_search_jump = Some((peer_id, message_id));
            false
        }
    }

    fn resolve_pending_search_jump(&mut self) {
        let Some((peer_id, message_id)) = self.pending_search_jump else {
            return;
        };
        if self.chat_pane.peer_id == Some(peer_id) && self.chat_pane.jump_to_message(message_id) {
            self.pending_search_jump = None;
        }
    }

    pub fn jump_to_unread(&mut self) -> Option<MessageId> {
        self.chat_pane.jump_to_unread()
    }

    pub fn last_message_id(&self, peer_id: PeerId) -> Option<MessageId> {
        self.chat_list
            .dialog(peer_id)
            .and_then(|dialog| dialog.last_message_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_list::{ChatListState, ChatRow};
    use crate::i18n::MessageKey;
    use crate::overlay::OverlayKind;
    use crate::shortcuts::{Key, KeyChord, SendBehavior, ShortcutMap};
    use tgx_core::model::{Dialog, Peer, PeerKind};

    fn dialog(id: i64) -> Dialog {
        Dialog {
            peer_id: PeerId(id),
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(id as i32)),
            last_message_date: Some(100),
            mute_until: None,
            sort_key: 100,
        }
    }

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

    fn state_with_chats(width: u32) -> MainState {
        let mut state = MainState::new(width);
        state.chat_list.apply_dialogs(
            vec![dialog(10), dialog(11)],
            vec![peer(10, "A"), peer(11, "B")],
        );
        state.refresh_screens();
        state
    }

    #[test]
    fn resize_selects_expected_panes_for_each_layout_mode() {
        let mut state = state_with_chats(1400);
        state.open_chat(PeerId(10));
        let wide = state.visible_panes();
        assert!(wide.folder_rail && wide.chat_list && wide.chat_pane);

        assert_eq!(state.apply_width(900), LayoutMode::Medium);
        let medium = state.visible_panes();
        assert!(!medium.folder_rail && medium.chat_list && medium.chat_pane);
        state.open_info(InfoPanel::ChatInfo);
        assert!(state.visible_panes().info_panel);

        assert_eq!(state.apply_width(600), LayoutMode::Narrow);
        let narrow = state.visible_panes();
        assert!(!narrow.folder_rail && !narrow.chat_list && narrow.info_panel);
        assert_eq!(state.narrow_stack.last(), Some(&NarrowPane::Info));
        assert!(state.back());
        assert!(state.visible_panes().chat_pane);
        assert_eq!(state.narrow_stack.last(), Some(&NarrowPane::Chat));
    }

    #[test]
    fn narrow_back_stack_transitions_between_panes() {
        let mut state = state_with_chats(600);
        assert!(state.visible_panes().chat_list);
        state.open_chat(PeerId(10));
        assert!(state.visible_panes().chat_pane);
        state.open_info(InfoPanel::ChatInfo);
        assert!(state.visible_panes().info_panel);
        assert!(state.back());
        assert!(state.visible_panes().chat_pane);
        assert!(state.back());
        assert!(state.visible_panes().chat_list);
        assert!(!state.back());
    }

    #[test]
    fn wide_and_medium_info_panel_and_back_behavior() {
        let mut state = state_with_chats(1400);
        state.open_chat(PeerId(10));
        state.open_info(InfoPanel::Profile);
        assert!(state.visible_panes().info_panel);
        assert!(state.back());
        assert!(state.visible_panes().chat_pane);
        assert!(state.back());
        assert!(!state.visible_panes().chat_pane);
        assert!(!state.back());
    }

    #[test]
    fn overlay_stack_esc_closes_top_before_background() {
        let mut state = state_with_chats(1400);
        state.open_chat(PeerId(10));
        state.open_info(InfoPanel::ChatInfo);
        let route = state.activate_menu(MenuAction::Profile);
        assert_eq!(route, MenuRoute::Overlay(OverlayKind::ProfileEditor));
        assert_eq!(state.overlays.len(), 1);
        assert_eq!(
            state.apply_shortcut(Shortcut::CloseOverlay),
            ShortcutOutcome::Handled
        );
        assert!(state.overlays.is_empty());
        assert!(state.info_panel.is_some());
        assert_eq!(
            state.apply_shortcut(Shortcut::CloseOverlay),
            ShortcutOutcome::Handled
        );
        assert!(state.info_panel.is_none());
    }

    #[test]
    fn shortcuts_cycle_chats_and_focus_search_and_settings() {
        let mut state = state_with_chats(1400);
        assert_eq!(
            state.apply_shortcut(Shortcut::FocusSearch),
            ShortcutOutcome::Handled
        );
        assert_eq!(state.focus, MainFocus::Search);
        assert_eq!(
            state.apply_shortcut(Shortcut::NextChat),
            ShortcutOutcome::Handled
        );
        assert_eq!(state.chat_pane.peer_id, Some(PeerId(10)));
        assert_eq!(
            state.apply_shortcut(Shortcut::NextChat),
            ShortcutOutcome::Handled
        );
        assert_eq!(state.chat_pane.peer_id, Some(PeerId(11)));
        assert_eq!(
            state.apply_shortcut(Shortcut::PreviousChat),
            ShortcutOutcome::Handled
        );
        assert_eq!(state.chat_pane.peer_id, Some(PeerId(10)));
        assert_eq!(
            state.apply_shortcut(Shortcut::OpenSettings),
            ShortcutOutcome::Handled
        );
        assert_eq!(state.settings, Some(SettingsSection::Account));

        let map = ShortcutMap::new(SendBehavior::EnterSends);
        assert_eq!(
            map.resolve(KeyChord::plain(Key::Enter)),
            Some(Shortcut::Send)
        );
        assert_eq!(
            map.resolve(KeyChord::ctrl_or_cmd(Key::Enter)),
            Some(Shortcut::Newline)
        );
    }

    #[test]
    fn menu_routes_open_settings_and_overlays() {
        let mut state = state_with_chats(1400);
        state.open_menu();
        assert!(state.menu.open);
        assert_eq!(
            state.activate_menu(MenuAction::Settings),
            MenuRoute::Settings(SettingsSection::Account)
        );
        assert_eq!(state.settings, Some(SettingsSection::Account));
        assert_eq!(
            state.activate_menu(MenuAction::Accounts),
            MenuRoute::Overlay(OverlayKind::AccountSwitcher)
        );
        assert_eq!(state.overlays.len(), 1);
        assert_eq!(
            state.activate_menu(MenuAction::Logout),
            MenuRoute::LogoutPrompt
        );
    }

    #[test]
    fn connection_events_update_banner_and_refresh_on_reconnect() {
        let mut state = state_with_chats(1400);
        assert_eq!(state.banner.message_key(), Some(MessageKey::Offline));
        state.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Reconnecting,
        });
        assert_eq!(
            state.banner.message_key(),
            Some(MessageKey::MainReconnectingBanner)
        );
        state.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Connected,
        });
        assert!(!state.banner.visible());
        state.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Reconnecting,
        });
        let commands = state.apply_event(&Event::Reconnected {
            request_id: tgx_core::api::RequestId(1),
        });
        assert_eq!(commands, vec![Command::RefreshDialogs]);
        assert!(!state.banner.visible());
    }

    #[test]
    fn switching_chats_restores_in_memory_history() {
        let mut state = state_with_chats(1400);
        state.open_chat(PeerId(10));
        let cached = Message {
            id: MessageId(1),
            peer_id: PeerId(10),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: "cached".into(),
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
        };
        state.apply_cached_history(PeerId(10), vec![cached.clone()]);
        state.open_chat(PeerId(11));
        state.open_chat(PeerId(10));
        assert!(state.chat_pane.cached_loaded);
        assert_eq!(state.chat_pane.messages, vec![cached]);
    }

    #[test]
    fn selection_prepares_cached_and_live_history_and_mark_read() {
        let mut state = state_with_chats(1400);
        state.open_chat(PeerId(10));
        assert_eq!(
            state.mark_read_command(PeerId(10)),
            Some(Command::MarkRead {
                peer_id: PeerId(10),
                up_to_message_id: MessageId(10),
            })
        );
        assert_eq!(
            state.load_history_command(PeerId(10)),
            Command::LoadHistory {
                peer_id: PeerId(10),
                anchor: None,
                limit: HISTORY_PAGE_LIMIT,
                direction: HistoryDirection::Older,
            }
        );
        let cached = Message {
            id: MessageId(1),
            peer_id: PeerId(10),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: "cached".into(),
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
        };
        state.apply_cached_history(PeerId(10), vec![cached.clone()]);
        assert!(state.chat_pane.cached_loaded);
        assert_eq!(state.chat_pane.messages, vec![cached]);
        assert!(state.chat_pane.loading_history);
        state.apply_event(&Event::HistoryPageLoaded {
            request_id: tgx_core::api::RequestId(2),
            peer_id: PeerId(10),
            messages: Vec::new(),
            has_more: false,
        });
        assert!(!state.chat_pane.loading_history);
        assert!(state.chat_pane.history_loaded);
        assert_eq!(state.chat_pane.messages.len(), 1);
    }

    #[test]
    fn helper_row_and_context_action_are_reachable() {
        let mut state = state_with_chats(1400);
        assert_eq!(
            state.context_action(PeerId(10), ChatContextAction::MarkRead),
            ContextActionOutcome::Command(Command::MarkRead {
                peer_id: PeerId(10),
                up_to_message_id: MessageId(10),
            })
        );
        let rows: Vec<ChatRow> = state.chat_list.rows();
        assert_eq!(rows.len(), 2);
        let _ = ChatListState::new();
        let _ = state.last_message_id(PeerId(10));
    }
}
