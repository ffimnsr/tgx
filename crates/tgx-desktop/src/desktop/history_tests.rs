//! Long-history windowing and prewarmed-chat UI tests.

use super::*;

#[test]
fn long_chat_sliding_window_trims_far_end_and_jump_to_bottom_resets() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(99);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.set_viewport_height(500.0);
    // Load 160 messages (~10,000px > 8x 500px viewport).
    for id in 1..=160 {
        app.main.chat_pane.upsert_message(tgx_core::model::Message {
            id: MessageId(id),
            peer_id: peer,
            sender_id: None,
            date: 1_700_000_000 + i64::from(id) * 60,
            edit_date: None,
            text: format!("history message {id}"),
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
        });
    }
    app.main.chat_pane.history_loaded = true;
    app.main.chat_pane.has_more_older = true;

    let mut desktop = Desktop {
        app: Some(app),
        paths: DesktopPaths {
            config_path: dir.path().join("config.toml"),
            db_path: dir.path().join("store.db"),
            session_path: dir.path().join("session"),
            cache_root: None,
        },
        message_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            500.0,
            MESSAGE_OVERSCAN,
        ),
        message_items: Vec::new(),
        message_index: HashMap::new(),
        comment_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        comment_items: Vec::new(),
        last_comment_revision: 0,
        last_comment_origin: None,
        last_comment_peers_revision: 0,
        applied_comment_scroll_offset: 0.0,
        comment_scroll_targets: Vec::new(),
        comment_stick_bottom: true,
        last_render_revision: 0,
        last_non_append_revision: 0,
        last_peers_revision: 0,
        cached_message_count: 0,
        applied_scroll_offset: 0.0,
        programmatic_scroll_targets: Vec::new(),
        scroll_thumb_deadline: None,
        shimmer_frame: 0,
        last_chat: None,
        last_first_message: None,
        last_screen: Some(Screen::Main),
        window_height: INITIAL_WINDOW_HEIGHT,
        runtime_starting: false,
        status_error: None,
        closing: false,
        drawer_accounts_open: false,
        settings_home: false,
        info_tab: InfoTab::Media,
        player: tgx_desktop::media::MediaPlaybackController::new(),
        voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
        call_rtc: Default::default(),
        media_viewer_open: false,
        video_frame_handle: None,
        selectable_text: Default::default(),
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    desktop.sync_message_scroll();
    // Simulate scroll_to(bottom) having completed before user scrolls up.
    let bottom = desktop.message_scroll.scroll_offset();
    desktop.applied_scroll_offset = bottom;

    // Programmatic echo at the exact applied offset must be ignored.
    let _ = desktop.handle_scroll_messages(bottom);
    assert!(desktop.scroll_thumb_deadline.is_none());
    assert!(!desktop.app().unwrap().main.chat_pane.loading_older);

    // User scrolls up near the top of the loaded buffer -> arms scroll-settle
    // thumbnail debounce and triggers older partial page load.
    let _ = desktop.handle_scroll_messages(200.0);
    assert!(desktop.scroll_thumb_deadline.is_some());
    assert!(desktop.needs_housekeeping_tick());
    assert!(desktop.app().unwrap().main.chat_pane.loading_older);

    // Trimming while near the top prunes the far newer tail and sets has_more_newer,
    // while keeping a >= 3x viewport deadband so trimming does NOT re-trigger newer preload.
    let before_items = desktop.message_items().len();
    assert!(desktop.trim_message_window_if_needed());
    assert!(desktop.message_items().len() < before_items);
    assert!(desktop.app().unwrap().main.chat_pane.has_more_newer);
    assert!(!desktop.app().unwrap().main.chat_pane.at_bottom);
    assert!(!tgx_desktop::message_list::should_preload_newer(
        desktop.message_scroll.scroll_offset(),
        desktop.message_scroll.total_height(),
        desktop.message_scroll.viewport_height(),
    ));

    // Jump to bottom while viewing trimmed older slice resets window back to live bottom.
    let _ = desktop.update(Message::JumpToBottom);
    assert!(!desktop.app().unwrap().main.chat_pane.has_more_newer);
    assert!(desktop.app().unwrap().main.chat_pane.at_bottom);
}

#[test]
fn prewarmed_chat_opens_instantly_and_reclick_keeps_messages() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer_a = PeerId(10);
    let peer_b = PeerId(20);
    app.main.chat_list.apply_dialogs(
        vec![
            tgx_core::model::Dialog {
                peer_id: peer_a,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: Some(MessageId(1)),
                last_message_date: Some(1_700_000_010),
                mute_until: None,
                sort_key: 1_700_000_010,
            },
            tgx_core::model::Dialog {
                peer_id: peer_b,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: Some(MessageId(2)),
                last_message_date: Some(1_700_000_020),
                mute_until: None,
                sort_key: 1_700_000_020,
            },
        ],
        vec![
            tgx_core::model::Peer {
                id: peer_a,
                kind: tgx_core::model::PeerKind::User,
                username: None,
                display_name: "Alice".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            tgx_core::model::Peer {
                id: peer_b,
                kind: tgx_core::model::PeerKind::User,
                username: None,
                display_name: "Bob".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
        ],
    );

    let mut desktop = Desktop {
        app: Some(app),
        paths: DesktopPaths {
            config_path: dir.path().join("config.toml"),
            db_path: dir.path().join("store.db"),
            session_path: dir.path().join("session"),
            cache_root: None,
        },
        message_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        message_items: Vec::new(),
        message_index: HashMap::new(),
        comment_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        comment_items: Vec::new(),
        last_comment_revision: 0,
        last_comment_origin: None,
        last_comment_peers_revision: 0,
        applied_comment_scroll_offset: 0.0,
        comment_scroll_targets: Vec::new(),
        comment_stick_bottom: true,
        last_render_revision: 0,
        last_non_append_revision: 0,
        last_peers_revision: 0,
        cached_message_count: 0,
        applied_scroll_offset: 0.0,
        programmatic_scroll_targets: Vec::new(),
        scroll_thumb_deadline: None,
        shimmer_frame: 0,
        last_chat: None,
        last_first_message: None,
        last_screen: Some(Screen::Main),
        window_height: INITIAL_WINDOW_HEIGHT,
        runtime_starting: false,
        status_error: None,
        closing: false,
        drawer_accounts_open: false,
        settings_home: false,
        info_tab: InfoTab::Media,
        player: tgx_desktop::media::MediaPlaybackController::new(),
        voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
        call_rtc: Default::default(),
        media_viewer_open: false,
        video_frame_handle: None,
        selectable_text: Default::default(),
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };

    let msg_a = tgx_core::model::Message {
        id: MessageId(1),
        peer_id: peer_a,
        sender_id: Some(peer_a),
        date: 1_700_000_010,
        edit_date: None,
        text: "cached instant hello".into(),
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

    // Simulate background SQLite pre-warm completing before the user clicks Alice.
    let _ = desktop.update(Message::ChatHistoryPrewarmed(vec![(
        peer_a,
        vec![msg_a.clone()],
    )]));

    // Clicking Alice renders her cached messages synchronously on the same frame.
    let _ = desktop.update(Message::OpenChat(peer_a));
    assert_eq!(desktop.app().unwrap().main.chat_pane.peer_id, Some(peer_a));
    assert!(desktop.app().unwrap().main.chat_pane.cached_loaded);
    assert!(desktop.message_items().iter().any(|item| matches!(
        item,
        MessageListItem::Message(bubble) if bubble.message_id == MessageId(1)
    )));

    // Re-clicking the already-open chat preserves its rendered messages.
    let _ = desktop.update(Message::OpenChat(peer_a));
    assert!(desktop.message_items().iter().any(|item| matches!(
        item,
        MessageListItem::Message(bubble) if bubble.message_id == MessageId(1)
    )));

    // Opening an uncached chat (Bob) shows loading state, and an error clears loading.
    let _ = desktop.update(Message::OpenChat(peer_b));
    assert!(desktop.app().unwrap().main.chat_pane.loading_history);
    let _ = desktop.update(Message::RuntimeEvents(vec![tgx_core::api::Event::Error {
        request_id: None,
        error: tgx_core::api::ApiError::Network("offline".into()),
    }]));
    assert!(!desktop.app().unwrap().main.chat_pane.loading_history);
}
