use std::time::{Duration, Instant};

use tempfile::TempDir;
use tgx_core::api::{Command, Event, RequestId};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Dialog, FolderId, Message, MessageId, Peer, PeerId, PeerKind, SendState,
};
use tgx_desktop::deep_links::DeepLinkAction;
use tgx_desktop::i18n::{MessageKey, PSEUDO_LOCALE};
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::notifications::NotificationSettings;
use tgx_desktop::platform::Clipboard;
use tgx_desktop::settings::{SettingsRowId, StorageSettings};
use tgx_desktop::theme::{ResolvedTheme, ThemeMode};
use tgx_desktop::toast::ToastAction;
use tgx_desktop::{App, Screen};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig, SessionInfo};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::spawn_store_actor;

fn account(id: i64) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("Account {id}"),
        phone: Some("+15551234567".into()),
        user_id: None,
        is_active: true,
        sort_order: id,
    }
}

fn config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".into(),
    }
}

fn peer(id: i64, username: &str, name: &str) -> Peer {
    Peer {
        id: PeerId(id),
        kind: PeerKind::User,
        username: Some(username.into()),
        display_name: name.into(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    }
}

fn dialog(peer_id: i64) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: Some(FolderId(0)),
        pinned: false,
        unread_count: 0,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: None,
        last_message_date: None,
        mute_until: None,
        sort_key: 1,
    }
}

fn message(peer_id: i64, id: i32, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(peer_id),
        sender_id: Some(PeerId(peer_id)),
        date: 1,
        edit_date: None,
        text: text.into(),
        entities: Vec::new(),
        media: None,
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: false,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    }
}

async fn pump_app(app: &mut App, predicate: impl Fn(&App) -> bool) {
    for _ in 0..300 {
        if predicate(app) {
            return;
        }
        if let Ok(Some(commands)) = app.poll_event().await {
            for command in commands {
                let _ = app.send_command(command).await;
            }
        }
        tokio::task::yield_now().await;
    }
    panic!("condition not reached");
}

#[tokio::test]
async fn settings_navigation_search_appearance_language_notifications_storage_persist() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config(&config_path, &config()).unwrap();
    let mut app = App::boot(config_path.clone(), vec![account(1)], true);

    app.open_settings(SettingsSection::Account);
    app.open_settings(SettingsSection::Appearance);
    app.open_settings(SettingsSection::DataStorage);
    assert_eq!(app.main.settings, Some(SettingsSection::DataStorage));
    assert!(app.settings_back());
    assert_eq!(app.main.settings, Some(SettingsSection::Appearance));
    app.settings_search("accent");
    assert!(app
        .settings_search_results()
        .iter()
        .any(|result| result.row == Some(SettingsRowId::Accent)));

    // Appearance applies live.
    app.set_theme_mode(ThemeMode::Dark).unwrap();
    app.set_accent(Some(0x10B981)).unwrap();
    app.set_wallpaper(Some("waves".into())).unwrap();
    app.set_font_scale_percent(125).unwrap();
    assert_eq!(app.theme.resolved(), ResolvedTheme::Dark);
    assert_eq!(app.theme.palette().colors.accent, 0x10B981);
    assert_eq!(app.theme.wallpaper(), Some("waves"));
    assert!(app.theme.palette().font_body > 14);

    // Language switches live without restart.
    let before = app.label(MessageKey::SettingsAccount);
    assert!(app.set_language(PSEUDO_LOCALE).unwrap());
    let after = app.label(MessageKey::SettingsAccount);
    assert_ne!(before, after);
    assert!(after.contains(&before));
    assert!(!app.set_language("not-a-locale").unwrap());

    // Notifications persist and affect dispatch/preview.
    app.set_notifications_previews(false).unwrap();
    app.set_notifications_sound(false).unwrap();
    app.set_notifications_muted(true).unwrap();
    assert!(app.preview_notification().is_none());
    app.set_notifications_muted(false).unwrap();
    let preview = app.preview_notification().unwrap();
    assert_eq!(preview.body, "New message");
    assert!(!preview.sound);

    // Storage settings clamp and apply.
    app.set_download_dir(dir.path().join("downloads").to_string_lossy())
        .unwrap();
    app.set_cache_retention_days(0).unwrap();
    assert_eq!(app.storage.retention_days, 1);
    app.set_cache_root(dir.path().join("media-cache"));
    app.set_storage_cache_limit(4096).unwrap();
    assert_eq!(app.media_cache().map(|c| c.limit_bytes()), Some(4096));
    app.set_storage_cache_limit(8192).unwrap();
    assert_eq!(app.media_cache().map(|c| c.limit_bytes()), Some(8192));

    // Restart roundtrip.
    let restarted = App::new_booting(config_path);
    assert_eq!(restarted.intro.language, PSEUDO_LOCALE);
    assert_eq!(restarted.appearance.theme_mode(), ThemeMode::Dark);
    assert_eq!(restarted.appearance.accent, Some(0x10B981));
    assert_eq!(restarted.appearance.wallpaper.as_deref(), Some("waves"));
    assert_eq!(restarted.appearance.font_scale_percent, 125);
    assert!(!restarted.notification_settings.previews);
    assert!(!restarted.notification_settings.sound);
    assert_eq!(restarted.storage.retention_days, 1);
    assert_eq!(restarted.storage.cache_limit_bytes, 8192);
    assert_eq!(
        restarted.storage.download_dir,
        dir.path().join("downloads").to_string_lossy()
    );
}

#[tokio::test]
async fn profile_sessions_toasts_about_and_deep_links_are_wired() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config(&config_path, &config()).unwrap();
    let store = spawn_store_actor(dir.path().join("store.db"), 16).unwrap();
    store.add_account(account(1)).await.unwrap();
    let fake = FakeBackend::new("1");
    fake.set_authorized(true);
    let runtime = spawn_runtime(
        fake.clone(),
        Some(store.clone()),
        RuntimeConfig::new(AccountId("1".into())),
    );
    let mut app = App::boot(config_path, vec![account(1)], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());
    assert_eq!(app.screen, Screen::Main);

    // Profile update flow.
    fake.push_self(Ok(peer(1, "alice", "Alice Smith")));
    let commands = app.activate_settings_row(SettingsRowId::Profile).unwrap();
    assert_eq!(commands, vec![Command::LoadSelf]);
    app.send_command(Command::LoadSelf).await.unwrap();
    pump_app(&mut app, |app| app.profile.first_name == "Alice").await;
    app.profile.set_first_name("Alicia");
    app.profile.set_bio("Hi");
    let command = app.submit_profile().unwrap();
    assert!(matches!(command, Command::UpdateProfile { .. }));
    fake.push_update_profile(Ok(()));
    fake.push_self(Ok(peer(1, "alice", "Alicia Smith")));
    app.send_command(command).await.unwrap();
    pump_app(&mut app, |app| app.profile.saved).await;
    assert_eq!(app.profile.first_name, "Alicia");

    // Sessions and terminate confirmation.
    fake.push_sessions(Ok(vec![SessionInfo {
        id: "sess-1".into(),
        current: false,
        device: "Desktop".into(),
        platform: "linux".into(),
    }]));
    let commands = app.activate_settings_row(SettingsRowId::Sessions).unwrap();
    assert_eq!(commands, vec![Command::LoadSessions]);
    app.send_command(Command::LoadSessions).await.unwrap();
    pump_app(&mut app, |app| app.sessions == vec!["sess-1".to_string()]).await;
    app.request_terminate_session("sess-1");
    app.cancel_terminate_session();
    assert!(app.confirm_terminate_session().is_err());
    app.request_terminate_session("sess-1");
    let command = app.confirm_terminate_session().unwrap();
    fake.push_terminate(Ok(()));
    fake.push_sessions(Ok(vec![]));
    app.send_command(command).await.unwrap();
    pump_app(&mut app, |app| app.sessions.is_empty()).await;
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::TerminateSession { .. })));

    // Toasts.
    let now = Instant::now();
    let id = app.push_toast(
        MessageKey::SettingsSaved,
        Some(ToastAction::OpenSettings),
        now,
    );
    assert_eq!(app.toast_action(id), Some(ToastAction::OpenSettings));
    let id2 = app.push_toast(MessageKey::MainErrorTitle, None, now);
    assert_eq!(app.tick_toasts(now + Duration::from_secs(5)), vec![id2]);

    // About metadata.
    let about = app.about_info();
    assert_eq!(about.version, env!("CARGO_PKG_VERSION"));
    assert!(!about.known_limitations.is_empty());

    // Deep links: known chat routes, external link asks for confirmation,
    // unsafe/unsupported links never navigate.
    app.handle_event(Event::DialogsLoaded {
        request_id: RequestId(1),
        dialogs: vec![dialog(10)],
        peers: vec![peer(10, "alice", "Alice")],
    })
    .await;
    let route = app.route_deep_link("https://t.me/alice/5");
    assert!(route.navigated);
    assert!(matches!(route.action, DeepLinkAction::OpenMessage { .. }));
    let external = app.route_deep_link("https://example.com/docs");
    assert!(!external.navigated);
    assert!(external.requires_confirmation);
    assert_eq!(
        app.confirm_external_link().as_deref(),
        Some("https://example.com/docs")
    );
    let unsafe_link = app.route_deep_link("javascript:alert(1)");
    assert!(!unsafe_link.navigated);
    assert!(matches!(
        unsafe_link.action,
        DeepLinkAction::Unsupported { .. }
    ));
    assert_eq!(
        app.deep_link_notice,
        Some(MessageKey::SettingsDeepLinkUnsupported)
    );

    // Notifications suppress active chat and respect disabled settings.
    app.main.open_chat(PeerId(10));
    assert!(app
        .dispatch_notification(PeerId(10), MessageId(1), "Alice", "hi", false)
        .is_none());
    app.handle_event(Event::MessageUpserted {
        message: message(20, 2, "hello"),
    })
    .await;
    let shown = app
        .notification_dispatcher
        .backend()
        .shown()
        .last()
        .cloned()
        .unwrap();
    assert_eq!(shown.group_count, 1);
    assert_eq!(app.notification_dispatcher.backend().shown().len(), 1);

    // Platform fake dialog/clipboard boundaries.
    app.queue_file_dialog_picks(vec![dir.path().join("a.png")]);
    assert_eq!(app.pick_attachment_files().unwrap(), 1);
    app.seed_clipboard_text("clip");
    assert!(app.paste_text(Instant::now()));
    app.copy_text("copied");
    assert_eq!(app.platform.clipboard.get_text().as_deref(), Some("copied"));

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
    let _ = StorageSettings::default();
    let _ = NotificationSettings::default();
}
