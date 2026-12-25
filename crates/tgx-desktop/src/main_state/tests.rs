use super::*;
use crate::chat_list::{ChatListState, ChatRow};
use crate::i18n::MessageKey;
use crate::overlay::OverlayKind;
use crate::shortcuts::{Key, KeyChord, SendBehavior, ShortcutMap};
use tgx_core::model::{ChatSendPermissions, Dialog, Peer, PeerKind};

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
        send_permissions: None,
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
fn channel_and_group_permissions_gate_composer_and_live_updates_refresh_it() {
    let mut state = MainState::new(1400);
    let mut channel = peer(10, "Channel");
    channel.kind = PeerKind::Channel;
    channel.send_permissions = Some(ChatSendPermissions::none());
    let mut group = peer(11, "Group");
    group.kind = PeerKind::Supergroup;
    group.send_permissions = Some(ChatSendPermissions::none());
    state
        .chat_list
        .apply_dialogs(vec![dialog(10), dialog(11)], vec![channel, group]);

    state.open_chat(PeerId(10));
    assert_eq!(state.active_send_permissions(), ChatSendPermissions::none());
    assert_eq!(state.composer.send_permissions, ChatSendPermissions::none());

    state.open_chat(PeerId(11));
    assert_eq!(state.active_send_permissions(), ChatSendPermissions::none());
    let mut allowed_group = peer(11, "Group");
    allowed_group.kind = PeerKind::Supergroup;
    allowed_group.send_permissions = Some(ChatSendPermissions::allow_all());
    state.apply_event(&Event::PeerUpdated {
        peer: allowed_group,
    });
    assert_eq!(
        state.composer.send_permissions,
        ChatSendPermissions::allow_all()
    );

    let mut unknown_channel = peer(12, "Unknown Channel");
    unknown_channel.kind = PeerKind::Channel;
    unknown_channel.send_permissions = None;
    state.chat_list.apply_dialogs(vec![], vec![unknown_channel]);
    state.open_chat(PeerId(12));
    assert_eq!(state.active_send_permissions(), ChatSendPermissions::none());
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
        comments: None,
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
        comments: None,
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
fn link_forward_navigation_builds_and_pops_chat_back_stack() {
    let mut state = state_with_chats(1400);
    state.open_chat(PeerId(10));
    assert_eq!(state.chat_back_target(), None);

    state.open_chat_forward(PeerId(11));
    assert_eq!(state.chat_pane.peer_id, Some(PeerId(11)));
    assert_eq!(state.chat_back_target(), Some(PeerId(10)));

    assert!(state.open_chat_with_mode(PeerId(10), ChatOpenMode::Back));
    assert_eq!(state.chat_pane.peer_id, Some(PeerId(10)));
    assert_eq!(state.chat_back_target(), None);
    assert!(!state.open_chat_with_mode(PeerId(10), ChatOpenMode::Back));

    state.open_chat_forward(PeerId(11));
    assert_eq!(state.chat_back_target(), Some(PeerId(10)));
    state.open_chat(PeerId(11));
    assert_eq!(state.chat_back_target(), None);
}

#[test]
fn forward_navigation_to_stacked_chat_unwinds_to_that_entry() {
    let mut state = state_with_chats(1400);
    state.open_chat(PeerId(10));
    state.open_chat_forward(PeerId(11));
    assert_eq!(state.chat_back_target(), Some(PeerId(10)));

    state.open_chat_forward(PeerId(10));
    assert_eq!(state.chat_pane.peer_id, Some(PeerId(10)));
    assert_eq!(state.chat_back_target(), None);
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
