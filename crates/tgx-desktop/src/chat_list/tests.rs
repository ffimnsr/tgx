use super::*;
use tgx_core::api::{GlobalPeerKind, GlobalSearchFilter, PostsSearchFlood, RequestId};
use tgx_core::model::{
    ChatSendPermissions, FolderRule, Media, MediaId, MediaKind, PeerKind, PeerMembership,
};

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
        comments: None,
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
fn media_and_service_messages_keep_chat_preview_text() {
    let mut list = ChatListState::new();
    list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90)],
        vec![peer(10, "A"), peer(11, "B")],
    );

    let mut photo = message(101, 10, "");
    photo.media = Some(Media {
        id: MediaId("photo:1".to_string()),
        kind: MediaKind::Photo,
        mime_type: None,
        size: None,
        file_name: None,
        width: None,
        height: None,
        duration: None,
        downloadable: true,
        waveform: None,
    });
    assert!(list.apply_event(&Event::MessageUpserted { message: photo }));
    assert_eq!(list.row(PeerId(10)).unwrap().last_message, "Photo");

    let mut service = message(102, 11, "");
    service.service = Some("Ada pinned a message".to_string());
    assert!(list.apply_event(&Event::MessageUpserted { message: service }));
    assert_eq!(
        list.row(PeerId(11)).unwrap().last_message,
        "Ada pinned a message"
    );

    let mut older = message(100, 10, "");
    older.media = Some(Media {
        id: MediaId("photo:2".to_string()),
        kind: MediaKind::Photo,
        mime_type: None,
        size: None,
        file_name: None,
        width: None,
        height: None,
        duration: None,
        downloadable: true,
        waveform: None,
    });
    assert!(!list.apply_event(&Event::MessageUpserted { message: older }));
    assert_eq!(list.row(PeerId(10)).unwrap().last_message, "Photo");
}

#[test]
fn deleting_last_message_restores_fallback_preview() {
    let mut list = ChatListState::new();
    let mut latest = dialog(10, 0, 2);
    latest.last_message_id = Some(MessageId(2));
    list.apply_dialogs_with_previews(
        vec![latest],
        vec![peer(10, "A")],
        vec![(PeerId(10), "ephemeral".to_string())],
    );
    assert!(list.apply_event(&Event::MessageDeleted {
        peer_id: PeerId(10),
        message_id: MessageId(2),
    }));
    assert_eq!(list.row(PeerId(10)).unwrap().last_message, "");

    assert!(list.apply_event(&Event::DialogPreviewUpdated {
        peer_id: PeerId(10),
        preview: "old".to_string(),
    }));
    let mut older = dialog(10, 0, 1);
    older.last_message_id = Some(MessageId(1));
    list.apply_dialogs(vec![older], vec![peer(10, "A")]);
    let row = list.row(PeerId(10)).unwrap();
    assert_eq!(row.last_message, "old");
    assert_eq!(row.last_message_time, Some(format_time(1)));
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
fn all_dialog_peer_ids_ignore_active_folder_and_search_filters() {
    let mut list = ChatListState::new();
    list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90), dialog(12, 0, 80)],
        vec![peer(10, "Alice"), peer(11, "Bob"), peer(12, "Carol")],
    );
    list.apply_folders(vec![folder(2, "Work", &[10])]);
    assert!(list.set_active_folder(Some(FolderId(2))));
    assert!(list.set_query("Bob", Instant::now()));

    assert!(list.peer_ids().is_empty());
    assert_eq!(
        list.all_dialog_peer_ids(),
        vec![PeerId(10), PeerId(11), PeerId(12)]
    );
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
        list.context_action(PeerId(10), ChatContextAction::MarkUnread),
        ContextActionOutcome::Deferred {
            action: ChatContextAction::MarkUnread,
            message: MessageKey::MainActionUnavailable,
        }
    );
    assert_eq!(
        list.context_action(PeerId(10), ChatContextAction::LeaveChat),
        ContextActionOutcome::Command(Command::LeaveChat {
            peer_id: PeerId(10),
        })
    );
    assert_eq!(
        list.context_action(PeerId(99), ChatContextAction::MarkRead),
        ContextActionOutcome::Error {
            message: MessageKey::MainChatNotFound,
        }
    );
}

#[test]
fn folder_menu_items_mark_membership_and_toggle_command() {
    let mut list = ChatListState::new();
    list.apply_dialogs(
        vec![dialog(10, 1, 100), dialog(11, 0, 90)],
        vec![peer(10, "Alice"), peer(11, "Bob")],
    );
    list.apply_folders(vec![
        Folder {
            id: FolderId(1),
            title: "Archive".to_string(),
            emoticon: None,
            order: -1,
            rules: Vec::new(),
        },
        folder(2, "Work", &[10]),
    ]);

    let items = list.folder_menu_items(PeerId(10));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].folder_id, FolderId(2));
    assert_eq!(items[0].title, "Work");
    assert!(items[0].checked);
    assert!(!list.folder_menu_items(PeerId(11))[0].checked);

    assert_eq!(
        list.toggle_folder_peer_command(PeerId(10), FolderId(2)),
        Some(Command::SetFolderPeer {
            folder_id: FolderId(2),
            peer_id: PeerId(10),
            include: false,
        })
    );
    assert_eq!(
        list.toggle_folder_peer_command(PeerId(11), FolderId(2)),
        Some(Command::SetFolderPeer {
            folder_id: FolderId(2),
            peer_id: PeerId(11),
            include: true,
        })
    );
    assert_eq!(
        list.toggle_folder_peer_command(PeerId(10), FolderId(1)),
        None
    );
    assert_eq!(
        list.toggle_folder_peer_command(PeerId(99), FolderId(2)),
        None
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

#[test]
fn deep_link_search_filters_chat_and_exposes_message_target() {
    let mut list = ChatListState::new();
    let mut alice = peer(10, "Alice");
    alice.username = Some("AliceLink".to_string());
    list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90)],
        vec![alice, peer(11, "Bob")],
    );
    let now = Instant::now();

    assert!(list.set_query("https://t.me/aliceLink/42", now));
    assert_eq!(list.peer_ids(), &[PeerId(10)]);
    assert_eq!(
        list.search_deep_link_message(PeerId(10)),
        Some(MessageId(42))
    );

    assert!(list.set_query("https://t.me/c/11/7?thread=1", now));
    assert_eq!(list.peer_ids(), &[PeerId(11)]);
    assert_eq!(
        list.search_deep_link_message(PeerId(11)),
        Some(MessageId(7))
    );

    assert!(list.set_query("", now));
    assert_eq!(list.peer_ids(), &[PeerId(10), PeerId(11)]);
    assert_eq!(list.search_deep_link_message(PeerId(10)), None);
}

#[test]
fn chat_joined_updates_channel_membership_state() {
    let mut list = ChatListState::new();
    let mut channel = peer(10, "News");
    channel.kind = PeerKind::Channel;
    channel.send_permissions = Some(ChatSendPermissions {
        membership: PeerMembership {
            joined: false,
            in_news: false,
            join_request: false,
        },
        ..Default::default()
    });
    list.apply_dialogs(vec![dialog(10, 0, 100)], vec![channel]);
    assert!(list.peer(PeerId(10)).unwrap().is_unjoined_channel());

    assert!(list.apply_event(&Event::ChatJoined {
        request_id: tgx_core::model::RequestId(1),
        peer_id: PeerId(10),
        as_news: true,
    }));
    let peer = list.peer(PeerId(10)).unwrap();
    assert!(!peer.membership().joined);
    assert!(peer.membership().in_news);
}

#[test]
fn folder_and_search_changes_reset_scroll_offset() {
    let mut list = ChatListState::new();
    list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90), dialog(12, 0, 80)],
        vec![peer(10, "Alice"), peer(11, "Bob"), peer(12, "Carol")],
    );
    list.apply_folders(vec![folder(2, "Work", &[10])]);

    list.set_scroll_offset(540.0);
    assert!(list.set_active_folder(Some(FolderId(2))));
    assert_eq!(list.scroll_offset, 0.0);

    list.set_scroll_offset(360.0);
    assert!(list.set_query("ali", Instant::now()));
    assert_eq!(list.scroll_offset, 0.0);

    list.set_scroll_offset(120.0);
    assert!(!list.set_query("ali", Instant::now()));
    assert_eq!(list.scroll_offset, 120.0);
}

fn media(kind: MediaKind, downloadable: bool) -> Media {
    Media {
        id: MediaId(format!("media:{kind:?}")),
        kind,
        mime_type: None,
        size: None,
        file_name: None,
        width: None,
        height: None,
        duration: None,
        downloadable,
        waveform: None,
    }
}

#[test]
fn search_tabs_filter_dialogs_and_message_results() {
    let mut list = ChatListState::new();
    let mut channel = peer(10, "Alice Channel");
    channel.kind = PeerKind::Channel;
    let mut bot = peer(11, "Alice Bot");
    bot.kind = PeerKind::Bot;
    let user = peer(12, "Alice User");
    list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90), dialog(12, 0, 80)],
        vec![channel, bot, user],
    );
    let now = Instant::now();
    assert!(list.set_query("alice", now));
    assert_eq!(list.search_tab(), ChatSearchTab::Chats);
    assert_eq!(list.row_count(), 3);

    assert!(list.set_search_tab(ChatSearchTab::Channels));
    assert_eq!(list.peer_ids(), &[PeerId(10)]);
    assert!(list.set_search_tab(ChatSearchTab::Apps));
    assert_eq!(list.peer_ids(), &[PeerId(11)]);
    assert_eq!(list.search_tab(), ChatSearchTab::Apps);
    assert!(!list.set_search_tab(ChatSearchTab::Apps));

    // Deep links always resolve on the Chats tab, overriding the active tab.
    let mut alice = peer(20, "Alice Link");
    alice.username = Some("AliceLink".to_string());
    list.apply_dialogs(vec![dialog(20, 0, 70)], vec![alice]);
    assert!(list.set_query("https://t.me/AliceLink/42", now));
    assert_eq!(list.search_tab(), ChatSearchTab::Chats);
    assert_eq!(list.peer_ids(), &[PeerId(20)]);
    assert_eq!(
        list.search_deep_link_message(PeerId(20)),
        Some(MessageId(42))
    );

    // Content tabs render filtered message hits as chat-style rows.
    let mut photo = message(1, 10, "alice photo");
    photo.media = Some(media(MediaKind::Photo, true));
    let mut video = message(2, 10, "alice video");
    video.media = Some(media(MediaKind::Video, true));
    assert!(list.set_search_tab(ChatSearchTab::Photos));
    assert!(list.peer_ids().is_empty());
    assert_eq!(list.row_count(), 0);
    assert!(matches!(
        list.status(),
        PaneStatus::Empty {
            message: MessageKey::MainSearchNoResults
        }
    ));

    assert!(list.set_query("alice", now));
    assert!(list.tick_search(now + SEARCH_DEBOUNCE).is_some());
    list.begin_search_request(RequestId(50));
    assert!(list.apply_event(&Event::SearchResults {
        request_id: RequestId(50),
        query: "alice".to_string(),
        messages: vec![photo, video],
    }));
    assert_eq!(list.search_phase(), SearchPhase::Results);
    assert_eq!(list.row_count(), 1);
    let rows = list.rows();
    assert_eq!(rows[0].message_id, Some(MessageId(1)));
    assert_eq!(rows[0].title, "Alice Channel");
    assert_eq!(rows[0].last_message, "alice photo");
    assert!(matches!(list.status(), PaneStatus::Ready));

    assert!(list.set_search_tab(ChatSearchTab::Videos));
    assert_eq!(list.row_count(), 1);
    assert_eq!(list.rows()[0].message_id, Some(MessageId(2)));

    // Chats tab keeps the matching chat rows and appends individual message hits.
    assert!(list.set_search_tab(ChatSearchTab::Chats));
    assert_eq!(list.row_count(), 6);
    let chat_rows = list.rows();
    assert_eq!(chat_rows.len(), 6);
    assert_eq!(chat_rows[4].message_id, Some(MessageId(1)));
    assert_eq!(chat_rows[5].message_id, Some(MessageId(2)));

    assert!(list.set_search_tab(ChatSearchTab::Files));
    assert_eq!(list.row_count(), 0);
    assert_eq!(list.search_phase(), SearchPhase::NoResults);

    // Clearing the search restores the normal chat list and Chats tab.
    assert!(list.set_query("", now));
    assert_eq!(list.search_tab(), ChatSearchTab::Chats);
    assert_eq!(list.row_count(), 4);
}

#[test]
fn global_search_commands_and_results_populate_tabs() {
    let mut list = ChatListState::new();
    list.apply_dialogs(vec![dialog(10, 0, 100)], vec![peer(10, "Asd Local")]);
    let now = Instant::now();
    assert!(list.set_query("asd", now));
    assert!(list.global_search_commands().is_empty());
    assert!(list.tick_search(now + SEARCH_DEBOUNCE).is_some());
    let commands = list.global_search_commands();
    assert!(commands.contains(&Command::SearchGlobalMedia {
        query: "asd".to_string(),
        filter: GlobalSearchFilter::All,
    }));
    assert!(commands.contains(&Command::SearchGlobalPeers {
        query: "asd".to_string(),
        kind: GlobalPeerKind::All,
    }));
    assert!(list.global_search_commands().is_empty());

    let mut global_user = peer(30, "Asd Global");
    global_user.username = Some("asdglobal".to_string());
    assert!(list.apply_event(&Event::GlobalPeersLoaded {
        request_id: RequestId(1),
        query: "asd".to_string(),
        kind: GlobalPeerKind::All,
        peers: vec![global_user.clone()],
    }));
    assert_eq!(list.global_peer_result_count(), 1);
    assert_eq!(list.row_count(), 2);
    assert_eq!(list.rows()[1].title, "Asd Global");

    let mut hit = message(70, 30, "asd global message");
    hit.date = 70;
    assert!(list.apply_event(&Event::GlobalSearchResults {
        request_id: RequestId(2),
        query: "asd".to_string(),
        filter: GlobalSearchFilter::All,
        messages: vec![hit.clone()],
        peers: vec![global_user.clone()],
    }));
    assert_eq!(list.search_message_hit_count(), 1);
    assert_eq!(list.row_count(), 3);
    let rows = list.rows();
    assert_eq!(rows[2].message_id, Some(MessageId(70)));
    assert_eq!(rows[2].title, "Asd Global");

    // Channels tab requests broadcast peers and broadcasts-only posts.
    assert!(list.set_search_tab(ChatSearchTab::Channels));
    let commands = list.global_search_commands();
    assert!(commands.contains(&Command::SearchGlobalMedia {
        query: "asd".to_string(),
        filter: GlobalSearchFilter::BroadcastsOnly,
    }));
    assert!(commands.contains(&Command::SearchGlobalPeers {
        query: "asd".to_string(),
        kind: GlobalPeerKind::Channels,
    }));
    let mut channel = peer(31, "Asd Channel");
    channel.kind = PeerKind::Channel;
    assert!(list.apply_event(&Event::GlobalPeersLoaded {
        request_id: RequestId(3),
        query: "asd".to_string(),
        kind: GlobalPeerKind::Channels,
        peers: vec![channel.clone()],
    }));
    let mut post = message(80, 31, "asd channel post");
    post.date = 80;
    assert!(list.apply_event(&Event::GlobalSearchResults {
        request_id: RequestId(4),
        query: "asd".to_string(),
        filter: GlobalSearchFilter::BroadcastsOnly,
        messages: vec![post],
        peers: vec![channel.clone()],
    }));
    assert_eq!(list.global_peer_result_count(), 1);
    assert_eq!(list.search_message_hit_count(), 1);

    // Photos tab requests the photos filter and renders filtered hits.
    assert!(list.set_search_tab(ChatSearchTab::Photos));
    assert_eq!(
        list.global_search_commands(),
        vec![Command::SearchGlobalMedia {
            query: "asd".to_string(),
            filter: GlobalSearchFilter::Photos,
        }]
    );
    let mut photo = message(90, 31, "asd photo");
    photo.media = Some(media(MediaKind::Photo, true));
    assert!(!list.apply_event(&Event::GlobalSearchResults {
        request_id: RequestId(7),
        query: "asd".to_string(),
        filter: GlobalSearchFilter::All,
        messages: vec![photo.clone()],
        peers: vec![channel.clone()],
    }));
    assert!(list.apply_event(&Event::GlobalSearchResults {
        request_id: RequestId(8),
        query: "asd".to_string(),
        filter: GlobalSearchFilter::Photos,
        messages: vec![photo],
        peers: vec![channel.clone()],
    }));
    assert_eq!(list.row_count(), 1);
    assert_eq!(list.rows()[0].message_id, Some(MessageId(90)));

    // Posts tab checks flood state first and requires explicit Global Search.
    assert!(list.set_search_tab(ChatSearchTab::Posts));
    assert_eq!(
        list.global_search_commands(),
        vec![Command::CheckGlobalPostsSearch {
            query: "asd".to_string(),
        }]
    );
    assert!(list.global_search_commands().is_empty());
    let flood = PostsSearchFlood {
        query_is_free: false,
        total_daily: 10,
        remains: 10,
        wait_till: None,
        stars_amount: 0,
    };
    assert!(list.apply_event(&Event::GlobalPostsSearchState {
        request_id: RequestId(5),
        query: "asd".to_string(),
        state: Some(flood),
    }));
    assert_eq!(list.posts_flood(), Some(flood));
    assert!(!list.posts_search_started());
    assert_eq!(list.row_count(), 0);
    assert!(list.global_search_commands().is_empty());

    assert!(list.start_posts_search());
    assert!(list.posts_search_started());
    assert_eq!(
        list.global_search_commands(),
        vec![Command::SearchGlobalMedia {
            query: "asd".to_string(),
            filter: GlobalSearchFilter::Posts,
        }]
    );
    let mut public_post = message(85, 31, "asd public post");
    public_post.date = 85;
    assert!(list.apply_event(&Event::GlobalSearchResults {
        request_id: RequestId(6),
        query: "asd".to_string(),
        filter: GlobalSearchFilter::Posts,
        messages: vec![public_post],
        peers: vec![channel.clone()],
    }));
    assert_eq!(list.row_count(), 1);
    assert_eq!(list.rows()[0].message_id, Some(MessageId(85)));

    // Apps tab requests bots and renders peer rows without message hits.
    assert!(list.set_search_tab(ChatSearchTab::Apps));
    assert_eq!(
        list.global_search_commands(),
        vec![Command::SearchGlobalPeers {
            query: "asd".to_string(),
            kind: GlobalPeerKind::Bots,
        }]
    );
    let mut bot = peer(32, "Asd Bot");
    bot.kind = PeerKind::Bot;
    assert!(list.apply_event(&Event::GlobalPeersLoaded {
        request_id: RequestId(9),
        query: "asd".to_string(),
        kind: GlobalPeerKind::Bots,
        peers: vec![bot],
    }));
    assert_eq!(list.row_count(), 1);
    assert_eq!(list.rows()[0].title, "Asd Bot");

    // Deep-link queries never issue global server commands.
    assert!(list.set_query("https://t.me/LocalAlice/42", now));
    assert!(list.tick_search(now + SEARCH_DEBOUNCE).is_none());
    assert!(list.global_search_commands().is_empty());
    assert!(!list.needs_global_search_tick());
}

#[test]
fn local_folders_render_nonjoined_rows_and_indicator_tabs() {
    use crate::local_folders::{LocalFolder, LocalFolderEntry, LocalFolderId};

    let mut list = ChatListState::new();
    list.apply_dialogs(vec![dialog(10, 2, 100)], vec![peer(10, "Alice")]);
    let local_id = LocalFolderId(5);
    let channel = Peer {
        id: PeerId(20),
        kind: PeerKind::Channel,
        username: Some("public".into()),
        display_name: "Public Channel".into(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    };
    list.apply_local_folders(vec![LocalFolder {
        id: local_id,
        name: "Reading".into(),
        entries: vec![
            LocalFolderEntry {
                peer: peer(10, "Alice"),
                added_at: 1,
            },
            LocalFolderEntry {
                peer: channel,
                added_at: 2,
            },
        ],
        created_at: 1,
    }]);

    let tabs = list.folder_tabs();
    assert_eq!(tabs.len(), 2);
    assert!(tabs[0].is_all());
    assert!(tabs[1].is_local());
    assert_eq!(tabs[1].folder_id, None);
    assert_eq!(tabs[1].local_folder_id, Some(local_id));
    assert_eq!(tabs[1].title, "Reading");
    assert_eq!(tabs[1].chat_count, 2);
    assert_eq!(tabs[1].unread_count, 2);
    assert_eq!(tabs[1].title_key(), None);
    assert_eq!(tabs[0].title_key(), Some(MessageKey::MainFoldersAll));

    assert!(list.set_active_local_folder(Some(local_id)));
    assert_eq!(list.active_local_folder(), Some(local_id));
    assert_eq!(list.active_folder(), None);
    assert_eq!(list.peer_ids(), &[PeerId(10), PeerId(20)]);
    assert_eq!(list.row_count(), 2);
    assert!(list
        .row(PeerId(20))
        .unwrap()
        .last_message
        .contains("Not joined"));
    assert!(list.is_local_only_peer(PeerId(20)));
    assert!(!list.is_local_only_peer(PeerId(10)));
    assert!(list.folder_tabs()[1].active);
    assert!(!list.folder_tabs()[0].active);
    let (_, rows) = list.visible_rows();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.title == "Public Channel"));

    // A negative persisted FolderId restores the local folder selection.
    assert!(list.set_active_folder(None));
    assert_eq!(list.active_local_folder(), None);
    assert_eq!(list.peer_ids(), &[PeerId(10)]);
    assert!(list.set_active_folder(Some(FolderId(-5))));
    assert_eq!(list.active_local_folder(), Some(local_id));
    assert_eq!(list.peer_ids(), &[PeerId(10), PeerId(20)]);

    // Search filters entries while the local folder stays selected.
    assert!(list.set_query("public", Instant::now()));
    assert_eq!(list.peer_ids(), &[PeerId(20)]);
    assert!(list.set_query(String::new(), Instant::now()));
    assert_eq!(list.peer_ids(), &[PeerId(10), PeerId(20)]);
}
