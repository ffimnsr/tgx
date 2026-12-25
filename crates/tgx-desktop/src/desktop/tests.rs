use super::*;
use iced::widget::button;
use iced::{Background, Color};
use tgx_core::model::MediaKind;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::theme::{ResolvedTheme, ThemeMode, ThemePalette};

#[test]
fn shared_app_slot_is_single_take_and_cloneable() {
    let dir = tempfile::TempDir::new().unwrap();
    let app = App::new_booting(dir.path().join("config.toml"));
    let shared = share(Box::new(app));
    let cloned = shared.clone();
    assert!(take_app(&shared).is_some());
    assert!(take_app(&cloned).is_none());
}

#[test]
fn theme_cycle_matches_persisted_values() {
    assert_eq!(next_theme("system"), "light");
    assert_eq!(next_theme("light"), "dark");
    assert_eq!(next_theme("dark"), "system");
}

#[test]
fn info_tab_load_command_respects_peer_kind_and_tab() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    let channel = PeerId(10);
    let user = PeerId(20);
    app.main.chat_list.apply_dialogs(
        vec![
            tgx_core::model::Dialog {
                peer_id: channel,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 1,
            },
            tgx_core::model::Dialog {
                peer_id: user,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 2,
            },
        ],
        vec![
            tgx_core::model::Peer {
                id: channel,
                kind: tgx_core::model::PeerKind::Supergroup,
                username: None,
                display_name: "Team".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            tgx_core::model::Peer {
                id: user,
                kind: tgx_core::model::PeerKind::User,
                username: None,
                display_name: "Alice".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
        ],
    );

    assert_eq!(
        super::community_actions::load_info_tab_command(&mut app, channel, InfoTab::Stats),
        Some(tgx_core::api::Command::LoadChatStatistics { peer_id: channel })
    );
    assert!(app.main.community.stats_loading);
    assert_eq!(
        super::community_actions::load_info_tab_command(&mut app, user, InfoTab::Stats),
        None
    );
    assert_eq!(
        super::community_actions::load_info_tab_command(&mut app, channel, InfoTab::Members),
        Some(tgx_core::api::Command::LoadChatAdmin { peer_id: channel })
    );
    assert!(app.main.community.admin_loading);
    assert_eq!(
        super::community_actions::load_info_tab_command(&mut app, channel, InfoTab::Media),
        None
    );
}

#[test]
fn ui_overlays_and_escape_stack_unwinds_in_tdesktop_order() {
    let dir = tempfile::TempDir::new().unwrap();
    let app = App::new_booting(dir.path().join("config.toml"));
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
        last_screen: None,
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };

    let _ = desktop.update(Message::ToggleDrawer);
    assert!(desktop.app().unwrap().main.menu.open);
    let _ = desktop.update(Message::ToggleNightMode);
    assert_eq!(desktop.app().unwrap().theme.mode(), ThemeMode::Dark);
    let _ = desktop.update(Message::OpenSettingsHome);
    assert!(!desktop.app().unwrap().main.menu.open);
    assert!(desktop.settings_home());
    assert!(desktop.app().unwrap().main.settings.is_some());

    let _ = desktop.update(Message::OpenSettings(SettingsSection::Appearance));
    assert!(!desktop.settings_home());
    let _ = desktop.update(Message::EscapePressed);
    assert!(desktop.settings_home());
    let _ = desktop.update(Message::EscapePressed);
    assert!(desktop.app().unwrap().main.settings.is_none());

    let _ = desktop.update(Message::ToggleInfoPanel);
    assert!(desktop.app().unwrap().main.info_panel.is_some());
    let _ = desktop.update(Message::EscapePressed);
    assert!(desktop.app().unwrap().main.info_panel.is_none());
}

#[test]
fn splash_screen_uses_rose_red_background() {
    let splash = style::splash_screen();
    assert_eq!(
        splash.background,
        Some(Background::Color(style::color(style::SPLASH_BACKGROUND)))
    );
    assert_eq!(style::SPLASH_BACKGROUND, 0xE11D48);
}

#[test]
fn truncate_line_clamps_multiline_previews() {
    assert_eq!(style::truncate_line("hello\nsecond line", 10), "hello");
    assert_eq!(style::truncate_line("abcdefghij", 6), "abcde…");
}

fn button_background(style: &button::Style) -> Color {
    match style.background {
        Some(Background::Color(color)) => color,
        _ => Color::TRANSPARENT,
    }
}

#[test]
fn bubble_buttons_have_visible_rest_surfaces() {
    for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        let palette = ThemePalette::for_theme(resolved);

        let rest = style::bubble_action_button(&palette, button::Status::Active);
        let hovered = style::bubble_action_button(&palette, button::Status::Hovered);
        let rest_bg = button_background(&rest);
        assert!(
            rest_bg.a > 0.0,
            "action button needs a visible rest surface"
        );
        assert!(
            button_background(&hovered).a > rest_bg.a,
            "hover should strengthen the action button surface"
        );

        let chip = style::bubble_chip_button(&palette, false, button::Status::Active);
        assert!(
            button_background(&chip).a > 0.0,
            "reaction chip needs a visible rest surface"
        );

        let inline = style::bubble_inline_button(&palette, button::Status::Active);
        assert!(
            button_background(&inline).a > 0.0,
            "inline keyboard button needs a visible rest surface"
        );
    }
}

#[test]
fn boot_with_env_config_skips_config_screen_without_toml() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.complete_boot_with_config(
        Vec::new(),
        false,
        Ok(Some(tgx_core::config::AppConfig {
            telegram_api_id: 123456,
            telegram_api_hash: "0123456789abcdef0123456789abcdef".to_string(),
        })),
    );
    assert_eq!(app.screen, Screen::Intro);
    assert!(app.config.is_some());
}

#[test]
fn connection_changed_before_main_screen_is_preserved() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Intro;
    let _ = iced::futures::executor::block_on(app.handle_event(
        tgx_core::api::Event::ConnectionChanged {
            state: tgx_core::api::ConnectionState::Connected,
        },
    ));
    assert_eq!(
        app.main.banner.connection(),
        tgx_core::api::ConnectionState::Connected
    );
    assert_eq!(app.main.banner.message_key(), None);
}

#[test]
fn switching_chat_keeps_app_mounted_without_splash() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    let _ = desktop.update(Message::OpenChat(PeerId(42)));
    assert!(desktop.app().is_some());
}

#[test]
fn message_context_menu_select_text_and_multi_selection_work() {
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };

    // 1. Right-click opens context menu
    let _ = desktop.update(Message::OpenMessageContextMenu(MessageId(101)));
    assert!(desktop.app().unwrap().main.chat_pane.context_menu.is_some());

    // 2. Select Text opens read-only editor and ignores edit actions
    let _ = desktop.update(Message::OpenSelectText(MessageId(101)));
    assert!(desktop.select_text_editor.is_some());
    let _ = desktop.update(Message::SelectTextEditorAction(
        iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('X')),
    ));
    assert_eq!(
        desktop.select_text_editor.as_ref().unwrap().1.text().trim(),
        "Hello selectable world"
    );
    let _ = desktop.update(Message::EscapePressed);
    assert!(desktop.select_text_editor.is_none());

    // 3. Multi-message selection & Copy Selected
    let _ = desktop.update(Message::RunMessageContextAction(
        MessageId(101),
        tgx_desktop::message_list::MessageContextAction::Select,
    ));
    assert!(desktop.app().unwrap().main.chat_pane.selection.active);
    let _ = desktop.update(Message::CopySelectedMessages);
    assert!(!desktop.app().unwrap().main.chat_pane.selection.active);
}

#[test]
fn visible_media_queues_thumbnail_once() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(77);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.upsert_message(tgx_core::model::Message {
        id: MessageId(202),
        peer_id: peer,
        sender_id: None,
        date: 1_700_000_000,
        edit_date: None,
        text: String::new(),
        entities: Vec::new(),
        media: Some(tgx_core::model::Media {
            id: tgx_core::model::MediaId("photo:1".into()),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(1024),
            file_name: None,
            width: Some(640),
            height: Some(480),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    desktop.sync_message_scroll();
    assert_eq!(
        desktop.visible_media_thumbnail_commands(),
        vec![Command::DownloadThumbnail {
            peer_id: peer,
            message_id: MessageId(202),
        }]
    );
    assert!(desktop.visible_media_thumbnail_commands().is_empty());
}

#[test]
fn media_thumbnail_event_patches_bubble_without_full_rebuild() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(77);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.upsert_message(tgx_core::model::Message {
        id: MessageId(203),
        peer_id: peer,
        sender_id: None,
        date: 1_700_000_000,
        edit_date: None,
        text: String::new(),
        entities: Vec::new(),
        media: Some(tgx_core::model::Media {
            id: tgx_core::model::MediaId("photo:2".into()),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(1024),
            file_name: None,
            width: Some(640),
            height: Some(480),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    desktop.sync_message_scroll();
    let render_before = desktop.app().unwrap().main.chat_pane.render_revision();
    let non_append_before = desktop.app().unwrap().main.chat_pane.non_append_revision();

    desktop.app.as_mut().unwrap().main.chat_pane.apply_event(
        &tgx_core::api::Event::ThumbnailReady {
            request_id: tgx_core::api::RequestId(77),
            peer_id: peer,
            message_id: MessageId(203),
            path: "thumb-203.jpg".into(),
        },
    );
    desktop.sync_message_scroll();

    let bubble_media = desktop
        .message_items()
        .iter()
        .find_map(|item| match item {
            MessageListItem::Message(bubble) if bubble.message_id == MessageId(203) => {
                bubble.media.as_ref()
            }
            _ => None,
        })
        .expect("bubble media");
    assert_eq!(bubble_media.thumbnail_path(), Some("thumb-203.jpg"));
    assert_eq!(
        desktop.app().unwrap().main.chat_pane.render_revision(),
        render_before
    );
    assert_eq!(
        desktop.app().unwrap().main.chat_pane.non_append_revision(),
        non_append_before
    );
}

#[test]
fn photo_viewer_uses_and_refreshes_full_downloaded_path() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(77);
    let message_id = MessageId(301);
    app.main.chat_pane.select(peer);
    app.main.chat_pane.upsert_message(tgx_core::model::Message {
        id: message_id,
        peer_id: peer,
        sender_id: None,
        date: 1_700_000_000,
        edit_date: None,
        text: String::new(),
        entities: Vec::new(),
        media: Some(tgx_core::model::Media {
            id: tgx_core::model::MediaId("photo:301".into()),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(1024),
            file_name: Some("photo.jpg".into()),
            width: Some(640),
            height: Some(480),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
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
    app.main
        .chat_pane
        .apply_event(&tgx_core::api::Event::ThumbnailReady {
            request_id: tgx_core::api::RequestId(1),
            peer_id: peer,
            message_id,
            path: "thumb-301.jpg".into(),
        });

    assert!(app.open_photo_viewer_for_message(message_id));
    assert_eq!(
        app.viewer().unwrap().current().unwrap().path.as_deref(),
        Some("thumb-301.jpg")
    );

    app.main
        .chat_pane
        .note_download_request(tgx_core::api::RequestId(9), message_id);
    let effects = app.apply_runtime_event_sync(tgx_core::api::Event::DownloadFinished {
        request_id: tgx_core::api::RequestId(9),
        path: Some("photo-301.jpg".into()),
    });
    assert!(effects
        .invalidated_images
        .contains(&"photo-301.jpg".to_string()));
    assert_eq!(
        app.viewer().unwrap().current().unwrap().path.as_deref(),
        Some("photo-301.jpg")
    );

    app.viewer_close();
    assert!(app.open_photo_viewer_for_message(message_id));
    assert_eq!(
        app.viewer().unwrap().current().unwrap().path.as_deref(),
        Some("photo-301.jpg")
    );
}

#[test]
fn runtime_events_batch_syncs_messages_even_alongside_stream_chunks() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let peer = PeerId(88);
    app.main.chat_pane.select(peer);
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    desktop.sync_message_scroll();
    assert!(!desktop.needs_housekeeping_tick());

    let msg = tgx_core::model::Message {
        id: MessageId(501),
        peer_id: peer,
        sender_id: None,
        date: 1_700_000_500,
        edit_date: None,
        text: "arrived during video stream".into(),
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
    let _ = desktop.update(Message::RuntimeEvents(vec![
        tgx_core::api::Event::MediaChunkLoaded {
            request_id: tgx_core::api::RequestId(1),
            peer_id: peer,
            message_id: MessageId(99),
            offset: 0,
            bytes: vec![0u8; 64],
            total_size: Some(64),
            eof: true,
        },
        tgx_core::api::Event::MessageUpserted { message: msg },
    ]));

    assert!(desktop.message_items().iter().any(|item| matches!(
        item,
        MessageListItem::Message(bubble) if bubble.message_id == MessageId(501)
    )));
}

#[test]
fn link_open_shows_chat_back_and_returns_to_previous_chat() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("missing-config.toml"));
    app.screen = Screen::Main;
    let source = PeerId(10);
    let target = PeerId(20);
    app.main.chat_list.apply_dialogs(
        vec![
            tgx_core::model::Dialog {
                peer_id: source,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 2,
            },
            tgx_core::model::Dialog {
                peer_id: target,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 1,
            },
        ],
        vec![
            tgx_core::model::Peer {
                id: source,
                kind: tgx_core::model::PeerKind::Supergroup,
                username: None,
                display_name: "Source".into(),
                phone: None,
                avatar_ref: None,
                send_permissions: None,
            },
            tgx_core::model::Peer {
                id: target,
                kind: tgx_core::model::PeerKind::Supergroup,
                username: None,
                display_name: "Target".into(),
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
        select_text_editor: None,
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };

    let _ = desktop.update(Message::OpenChat(source));
    assert_eq!(desktop.app().unwrap().main.chat_pane.peer_id, Some(source));
    assert_eq!(desktop.app().unwrap().main.chat_back_target(), None);

    let _ = desktop.open_link_target(tgx_desktop::message_list::LinkTarget::Url(
        "https://t.me/c/20/42".into(),
    ));
    assert_eq!(desktop.app().unwrap().main.chat_pane.peer_id, Some(target));
    assert_eq!(desktop.app().unwrap().main.chat_back_target(), Some(source));

    let _ = desktop.update(Message::ChatBack);
    assert_eq!(desktop.app().unwrap().main.chat_pane.peer_id, Some(source));
    assert_eq!(desktop.app().unwrap().main.chat_back_target(), None);

    // Normal chat-list selection from a link history clears the back button.
    let _ = desktop.open_link_target(tgx_desktop::message_list::LinkTarget::Url(
        "https://t.me/c/20/42".into(),
    ));
    assert_eq!(desktop.app().unwrap().main.chat_back_target(), Some(source));
    let _ = desktop.update(Message::OpenChat(target));
    assert_eq!(desktop.app().unwrap().main.chat_back_target(), None);
}
