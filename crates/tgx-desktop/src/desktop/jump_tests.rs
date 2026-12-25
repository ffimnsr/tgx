use super::*;

#[test]
fn jump_to_message_scrolls_desktop_virtual_list_and_keeps_target_until_user_scroll() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(77);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.set_viewport_height(300.0);
    for id in 1..=40 {
        app.main.chat_pane.upsert_message(tgx_core::model::Message {
            id: MessageId(id),
            peer_id: peer,
            sender_id: None,
            date: 1_700_000_000 + i64::from(id),
            edit_date: None,
            text: format!("message {id}"),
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
    desktop.sync_message_scroll();
    let bottom = desktop.message_scroll.scroll_offset();
    assert!(bottom > 0.0);

    let _ = desktop.update(Message::JumpTo(MessageId(1)));
    assert!(desktop.message_scroll.scroll_offset() < bottom);
    assert_eq!(desktop.message_scroll.visible_range().start, 0);
    assert_eq!(
        desktop.app().unwrap().main.chat_pane.jump_target,
        Some(MessageId(1))
    );

    // A genuine user scroll releases the jump anchor.
    let target = desktop.message_scroll.scroll_offset() + 180.0;
    let _ = desktop.handle_scroll_messages(target);
    assert!(desktop.app().unwrap().main.chat_pane.jump_target.is_none());
}
