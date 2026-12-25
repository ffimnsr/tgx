use super::*;

#[test]
fn inline_selectable_bubble_text_and_multi_selection_work() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(77);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.upsert_message(tgx_core::model::Message {
        id: MessageId(101),
        peer_id: peer,
        sender_id: None,
        date: 1_700_000_000,
        edit_date: None,
        text: "Hello selectable world".into(),
        entities: Vec::new(),
        media: None,
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: true,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: tgx_core::model::SendState::Sent,
        local_id: None,
    });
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

    // 1. Right-click opens context menu
    let _ = desktop.update(Message::OpenMessageContextMenu(MessageId(101)));
    assert!(desktop.app().unwrap().main.chat_pane.context_menu.is_some());

    // 2. Selectable bubble text is prepared and ignores edit actions
    desktop.sync_message_scroll();
    {
        let _view = desktop.view();
    }
    assert_eq!(
        desktop
            .selectable_text_content(peer, MessageId(101))
            .expect("selectable text content")
            .text(),
        "Hello selectable world"
    );
    let _ = desktop.update(Message::SelectableTextAction {
        peer_id: peer,
        message_id: MessageId(101),
        action: iced::widget::text_editor::Action::SelectAll,
    });
    assert_eq!(
        desktop
            .selectable_text_content(peer, MessageId(101))
            .and_then(|content| content.selection())
            .as_deref(),
        Some("Hello selectable world")
    );
    let _ = desktop.update(Message::SelectableTextAction {
        peer_id: peer,
        message_id: MessageId(101),
        action: iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert(
            'X',
        )),
    });
    assert_eq!(
        desktop
            .selectable_text_content(peer, MessageId(101))
            .expect("selectable text content")
            .text(),
        "Hello selectable world"
    );

    // 3. Multi-message selection & Copy Selected
    let _ = desktop.update(Message::RunMessageContextAction(
        MessageId(101),
        tgx_desktop::message_list::MessageContextAction::Select,
    ));
    assert!(desktop.app().unwrap().main.chat_pane.selection.active);
    let _ = desktop.update(Message::CopySelectedMessages);
    assert!(!desktop.app().unwrap().main.chat_pane.selection.active);
}
