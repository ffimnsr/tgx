use std::path::Path;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use tgx_core::api::{Command, ConnectionState, Event, RequestId};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{
    AccountId, Dialog, Folder, FolderId, Message, MessageId, Peer, PeerId, PeerKind, SendState,
};
use tgx_desktop::chat_list::{ChatContextAction, SearchPhase, SEARCH_DEBOUNCE};
use tgx_desktop::error_boundary::{RecoveryAction, RecoveryOutcome, StartupFailure};
use tgx_desktop::menu::{MenuAction, MenuRoute};
use tgx_desktop::shortcuts::{Key, KeyChord};
use tgx_desktop::theme::SystemTheme;
use tgx_desktop::view_state::PaneStatus;
use tgx_desktop::window::{DisplayBounds, WindowState};
use tgx_desktop::{App, LayoutMode, MessageKey, OverlayKind, Screen, SettingsSection};
use tgx_runtime::{
    spawn_runtime, BackendUpdate, DialogPage, FakeBackend, FakeCall, HistoryPage, RuntimeConfig,
    UpdateEnvelope,
};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::{spawn_store_actor, StoreHandle};
use tgx_store::chats::{DialogRecord, FolderRecord, PeerRecord};
use tgx_store::messages::NewMessage;

fn test_config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".to_string(),
    }
}

fn write_config_file(path: &Path) {
    write_config(path, &test_config()).unwrap();
}

fn account(id: i64, active: bool) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("Account {id}"),
        phone: Some("+15551234567".to_string()),
        user_id: None,
        is_active: active,
        sort_order: id,
    }
}

async fn store_with_account(dir: &TempDir, record: AccountRecord) -> StoreHandle {
    let store = spawn_store_actor(dir.path().join("store.db"), 16).unwrap();
    store.add_account(record).await.unwrap();
    store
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

fn dialog(peer_id: i64, unread: u32, sort_key: i64) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: None,
        pinned: false,
        unread_count: unread,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: Some(MessageId(sort_key as i32)),
        last_message_date: Some(100),
        mute_until: None,
        sort_key,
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
            .map(|peer_id| tgx_core::model::FolderRule {
                kind: "peer".to_string(),
                value: peer_id.to_string(),
                include: true,
            })
            .collect(),
    }
}

fn message(peer_id: i64, id: i32, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(peer_id),
        sender_id: Some(PeerId(peer_id)),
        date: i64::from(id),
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
        send_state: SendState::Sent,
        local_id: None,
    }
}

async fn pump_until(app: &mut App, predicate: impl Fn(&App) -> bool) {
    for _ in 0..600 {
        if predicate(app) {
            return;
        }
        let runtime = app.runtime.clone().expect("runtime attached");
        if let Ok(Some(event)) = runtime.try_recv_event().await {
            let commands = app.handle_event(event).await;
            for command in commands {
                let _ = app.send_command(command).await;
            }
        } else {
            tokio::task::yield_now().await;
        }
    }
    panic!(
        "condition not reached; screen={:?} rows={} banner={:?}",
        app.screen,
        app.main.chat_list.row_count(),
        app.main.banner.message_key()
    );
}

async fn seed_cached_store(store: &StoreHandle) {
    store
        .upsert_peer(PeerRecord {
            peer_id: 10,
            kind: "user".into(),
            access_hash: None,
            username: Some("alice".into()),
            title: Some("Alice".into()),
            phone: None,
        })
        .await
        .unwrap();
    store
        .upsert_peer(PeerRecord {
            peer_id: 11,
            kind: "user".into(),
            access_hash: None,
            username: Some("bob".into()),
            title: Some("Bob".into()),
            phone: None,
        })
        .await
        .unwrap();
    store
        .upsert_dialog(DialogRecord {
            peer_id: 10,
            folder_id: 0,
            pinned: true,
            order_key: 100,
            unread_count: 2,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(5),
            last_message_preview: Some("hi there".into()),
        })
        .await
        .unwrap();
    store
        .upsert_dialog(DialogRecord {
            peer_id: 11,
            folder_id: 0,
            pinned: false,
            order_key: 90,
            unread_count: 0,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(4),
            last_message_preview: Some("hello".into()),
        })
        .await
        .unwrap();
    store
        .upsert_folder(FolderRecord {
            folder_id: 2,
            title: "Work".into(),
            kind: "custom".into(),
            sort_order: 1,
            rules_json: "[{\"kind\":\"peer\",\"value\":\"10\",\"include\":true}]".into(),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn offline_cached_chat_list_derives_missing_preview_from_cached_message() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    seed_cached_store(&store).await;
    store
        .upsert_dialog(DialogRecord {
            peer_id: 10,
            folder_id: 0,
            pinned: true,
            order_key: 100,
            unread_count: 2,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(5),
            last_message_preview: None,
        })
        .await
        .unwrap();
    store
        .upsert_message(NewMessage {
            peer_id: 10,
            message_id: 5,
            sender_id: Some(10),
            date: 100,
            edited_at: None,
            text: "recovered preview\nsecond line".into(),
            service: None,
            grouped_id: None,
            entities_json: "[]".into(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        })
        .await
        .unwrap();

    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.load_cached_chat_list().await.unwrap();
    assert_eq!(
        app.main.chat_list.row(PeerId(10)).unwrap().last_message,
        "recovered preview"
    );
    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn offline_cached_chat_list_shows_rows_banner_refresh_and_folder_persistence() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    seed_cached_store(&store).await;

    let mut app = App::boot(config_path.clone(), vec![account(1, true)], true);
    app.attach_store(store.clone());
    assert_eq!(app.screen, Screen::Main);
    app.load_cached_chat_list().await.unwrap();

    assert_eq!(app.main.chat_list.row_count(), 2);
    let rows = app.main.chat_list.rows();
    assert_eq!(rows[0].title, "Alice");
    assert_eq!(rows[0].last_message, "hi there");
    assert_eq!(rows[0].unread_count, 2);
    assert!(rows[0].pinned);
    assert_eq!(rows[0].avatar_initials, "A");
    assert!(app.main.chat_list.is_cached());
    assert!(!app.main.chat_list.shows_blocking_spinner());
    assert_eq!(app.main.banner.message_key(), Some(MessageKey::Offline));
    assert_eq!(app.main.banner.message_key(), Some(MessageKey::Offline));
    assert_eq!(
        app.main.chat_list.refresh_affordance(),
        Some(MessageKey::Retry)
    );
    assert_eq!(app.refresh_chat_list().await, Err(MessageKey::Offline));
    assert!(matches!(
        app.main.pane_status(tgx_desktop::MainPane::ChatList),
        PaneStatus::Ready
    ));

    let tabs = app.main.chat_list.folder_tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[1].title, "Work");
    assert_eq!(tabs[1].chat_count, 1);

    let command = app.select_folder(Some(FolderId(2))).await.unwrap();
    assert_eq!(
        command,
        Command::LoadDialogs {
            folder_id: Some(FolderId(2))
        }
    );
    assert_eq!(app.main.chat_list.row_count(), 1);
    assert_eq!(app.main.chat_list.peer_ids(), &[PeerId(10)]);
    let (stored, _) = store
        .get_setting_json("chat_list.active_folder")
        .await
        .unwrap()
        .expect("folder persisted");
    assert_eq!(stored, "2");

    // Restart restores the persisted active folder.
    let mut restarted = App::boot(config_path, vec![account(1, true)], true);
    restarted.attach_store(store.clone());
    restarted.load_cached_chat_list().await.unwrap();
    assert_eq!(restarted.main.chat_list.active_folder(), Some(FolderId(2)));
    assert_eq!(restarted.main.chat_list.row_count(), 1);

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn runtime_events_populate_chat_list_folders_typing_and_reconnect_refresh() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;

    let fake = FakeBackend::new("1");
    fake.push_folders(Ok(vec![folder(2, "Work", &[10])]));
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 2, 5), dialog(11, 0, 4)],
        peers: vec![peer(10, "Alice"), peer(11, "Bob")],
        next_cursor: None,
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: Vec::new(),
        has_more: false,
    }));
    let runtime = spawn_runtime(
        fake.clone(),
        Some(store.clone()),
        RuntimeConfig::new(AccountId("1".to_string())),
    );

    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());

    let commands = app.initialize_main();
    assert_eq!(
        commands,
        vec![
            Command::LoadFolders,
            Command::LoadDialogs { folder_id: None }
        ]
    );
    for command in commands {
        app.send_command(command).await.unwrap();
    }
    pump_until(&mut app, |app| app.main.chat_list.row_count() == 2).await;

    let rows = app.main.chat_list.rows();
    assert_eq!(rows[0].title, "Alice");
    assert_eq!(rows[1].title, "Bob");
    let tabs = app.main.chat_list.folder_tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[1].title, "Work");

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Connection(ConnectionState::Connected),
    })
    .await
    .unwrap();
    pump_until(&mut app, |app| !app.main.banner.visible()).await;
    assert!(!app.main.chat_list.is_offline());

    // Select active peer for typing, then deliver a typing update.
    app.main.open_chat(PeerId(10));
    app.send_command(Command::LoadHistory {
        peer_id: PeerId(10),
        anchor: None,
        limit: 20,
        direction: tgx_core::api::HistoryDirection::Older,
    })
    .await
    .unwrap();
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Typing {
            peer_id: PeerId(10),
            typing: true,
        },
    })
    .await
    .unwrap();
    pump_until(&mut app, |app| {
        app.main
            .chat_list
            .row(PeerId(10))
            .map(|row| row.typing)
            .unwrap_or(false)
    })
    .await;

    // Reconnect triggers the main shell refresh command automatically.
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 0, 5), dialog(11, 0, 4)],
        peers: vec![peer(10, "Alice"), peer(11, "Bob")],
        next_cursor: None,
        has_more: false,
    }));
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Connection(ConnectionState::Reconnecting),
    })
    .await
    .unwrap();
    pump_until(&mut app, |app| {
        app.main
            .chat_list
            .row(PeerId(10))
            .map(|row| row.unread_count == 0)
            .unwrap_or(false)
    })
    .await;
    assert!(!app.main.banner.visible());
    let calls = fake.calls();
    assert!(calls
        .iter()
        .any(|call| matches!(call, FakeCall::LoadDialogs { .. })));

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
}

#[tokio::test]
async fn selection_loads_cached_history_marks_read_focuses_composer_and_refreshes() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    seed_cached_store(&store).await;
    store
        .upsert_message(NewMessage {
            peer_id: 10,
            message_id: 1,
            sender_id: Some(10),
            date: 1,
            edited_at: None,
            text: "cached hello".into(),
            service: None,
            grouped_id: None,
            entities_json: "[]".into(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        })
        .await
        .unwrap();

    let fake = FakeBackend::new("1");
    fake.push_history(Ok(HistoryPage {
        messages: vec![message(10, 2, "live hello")],
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![message(11, 5, "live other")],
        has_more: false,
    }));
    let runtime = spawn_runtime(
        fake.clone(),
        Some(store.clone()),
        RuntimeConfig::new(AccountId("1".to_string())),
    );

    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());
    app.load_cached_chat_list().await.unwrap();

    let commands = app.select_chat(PeerId(10)).await.unwrap();
    assert_eq!(app.main.chat_pane.peer_id, Some(PeerId(10)));
    assert_eq!(app.main.focus, tgx_desktop::MainFocus::Composer);
    assert!(app.main.chat_pane.cached_loaded);
    assert_eq!(
        app.main.chat_pane.messages[0].text, "cached hello",
        "cached history must be visible immediately"
    );
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::LoadHistory {
            peer_id: PeerId(10),
            ..
        }
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::MarkRead {
            peer_id: PeerId(10),
            up_to_message_id: MessageId(5),
        }
    )));
    for command in commands {
        app.send_command(command).await.unwrap();
    }
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;
    assert_eq!(app.main.chat_pane.messages.len(), 2);
    assert_eq!(app.main.chat_pane.messages[1].text, "live hello");

    // Uncached chat: empty pane until the live history page arrives.
    let commands = app.select_chat(PeerId(11)).await.unwrap();
    assert!(!app.main.chat_pane.cached_loaded);
    assert!(app.main.chat_pane.messages.is_empty());
    assert!(app.main.chat_pane.loading_history);
    for command in commands {
        app.send_command(command).await.unwrap();
    }
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;
    assert_eq!(app.main.chat_pane.messages[0].text, "live other");

    assert_eq!(
        app.select_chat(PeerId(99)).await,
        Err(MessageKey::MainChatNotFound)
    );

    runtime.shutdown().await.unwrap();
    let _ = store.shutdown().await;
}

#[tokio::test]
async fn local_search_debounce_cancels_stale_results_and_reports_no_results() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let fake = FakeBackend::new("1");
    let mut cfg = RuntimeConfig::new(AccountId("1".to_string()));
    cfg.search_debounce = Duration::ZERO;
    let runtime = spawn_runtime(fake, None, cfg);
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_runtime(runtime.clone());
    app.main.chat_list.apply_dialogs(
        vec![dialog(10, 0, 100), dialog(11, 0, 90)],
        vec![peer(10, "Alice"), peer(11, "Bob")],
    );

    let t0 = Instant::now();
    assert!(app.set_search_query("alice", t0));
    assert_eq!(
        app.search_tick_command(t0 + SEARCH_DEBOUNCE),
        Some(Command::SearchLocal {
            query: "alice".to_string()
        })
    );
    let stale_request = RequestId(1);
    app.note_search_request(stale_request);

    // New query cancels the in-flight search; stale results are ignored.
    assert!(app.set_search_query("bob", t0 + SEARCH_DEBOUNCE));
    app.handle_event(Event::SearchResults {
        request_id: stale_request,
        query: "alice".to_string(),
        messages: vec![message(10, 1, "alice")],
    })
    .await;
    assert_eq!(app.main.chat_list.search_phase(), SearchPhase::Debouncing);
    assert!(app.main.chat_list.search().result_peers.is_empty());

    // Debounced query with no matches reaches the explicit no-results state.
    let t1 = t0 + SEARCH_DEBOUNCE * 2;
    assert!(app.set_search_query("zzz", t1));
    let request_id = app.run_search_tick(t1 + SEARCH_DEBOUNCE).await.unwrap();
    assert!(request_id.is_some());
    pump_until(&mut app, |app| {
        app.main.chat_list.search_phase() == SearchPhase::NoResults
    })
    .await;
    assert!(matches!(
        app.main.chat_list.status(),
        PaneStatus::Empty {
            message: MessageKey::MainSearchNoResults
        }
    ));

    // Clearing the query restores the full list.
    assert!(app.set_search_query("", t1 + SEARCH_DEBOUNCE * 2));
    assert_eq!(app.main.chat_list.search_phase(), SearchPhase::Idle);
    assert_eq!(app.main.chat_list.row_count(), 2);

    runtime.shutdown().await.unwrap();
}

#[test]
fn window_theme_menu_overlay_and_recovery_wiring() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    assert_eq!(app.screen, Screen::Main);

    // Window restore clamps off-screen geometry and applies breakpoints.
    let clamped = app.restore_window(&[DisplayBounds {
        x: 0,
        y: 0,
        width: 1280,
        height: 800,
    }]);
    assert!(clamped.x >= 0 && clamped.y >= 0);
    assert!(clamped.width <= 1280 && clamped.height <= 800);
    app.set_window_state(WindowState {
        x: 10,
        y: 20,
        width: 600,
        height: 500,
        maximized: false,
    });
    assert_eq!(app.main.layout.mode, LayoutMode::Narrow);
    app.save_window_state().unwrap();
    assert_eq!(WindowState::load(&app.window_state_path), app.window);

    // Live theme switching from quick settings and OS events.
    app.set_quick_settings("en", "dark");
    assert_eq!(
        app.theme.resolved(),
        tgx_desktop::theme::ResolvedTheme::Dark
    );
    app.set_quick_settings("en", "system");
    assert!(app.on_os_theme_changed(SystemTheme::Dark));
    assert_eq!(
        app.theme.resolved(),
        tgx_desktop::theme::ResolvedTheme::Dark
    );
    let dark_bg = app.theme.palette().colors.background;
    assert!(app.on_os_theme_changed(SystemTheme::Light));
    assert_ne!(app.theme.palette().colors.background, dark_bg);

    // Menu routes to settings, overlays, and logout prompt.
    app.open_app_menu();
    assert_eq!(
        app.activate_menu_action(MenuAction::Settings),
        MenuRoute::Settings(SettingsSection::Account)
    );
    assert_eq!(app.main.settings, Some(SettingsSection::Account));
    assert_eq!(
        app.activate_menu_action(MenuAction::Profile),
        MenuRoute::Overlay(OverlayKind::ProfileEditor)
    );
    assert_eq!(app.main.overlays.len(), 1);
    // Esc closes the overlay and focus stays trapped while open.
    assert!(app.main.overlays.focus_trapped());
    assert_eq!(
        app.handle_shortcut(KeyChord::plain(Key::Escape)),
        tgx_desktop::ShortcutOutcome::Handled
    );
    assert!(app.main.overlays.is_empty());
    assert_eq!(
        app.handle_shortcut(KeyChord::ctrl_or_cmd(Key::Char('k'))),
        tgx_desktop::ShortcutOutcome::Handled
    );
    assert_eq!(app.main.focus, tgx_desktop::MainFocus::Search);
    assert_eq!(
        app.handle_shortcut(KeyChord::ctrl_or_cmd(Key::Char(','))),
        tgx_desktop::ShortcutOutcome::Handled
    );
    assert_eq!(app.main.settings, Some(SettingsSection::Account));

    app.activate_menu_action(MenuAction::Logout);
    assert!(app.logout.visible);
    app.cancel_logout();

    // Recovery boundary: failed runtime start and corrupt store both offer
    // retry/quit/clear-cache.
    app.enter_recovery(StartupFailure::RuntimeStart {
        detail: "bind failed".into(),
    });
    assert_eq!(app.screen, Screen::Recovery);
    let view = app.view_model();
    assert_eq!(view.title, MessageKey::MainErrorTitle);
    assert_eq!(view.error, Some(MessageKey::MainRecoveryRuntimeStart));
    assert_eq!(view.labels.len(), 3);
}

#[tokio::test]
async fn recovery_actions_retry_quit_and_clear_cache_with_corrupt_store() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    let cache_root = dir.path().join("media");
    std::fs::create_dir_all(&cache_root).unwrap();
    let cached_file = cache_root.join("stale.bin");
    std::fs::write(&cached_file, b"cache").unwrap();

    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.set_cache_root(cache_root.clone());

    let corrupt_path = dir.path().join("corrupt.db");
    std::fs::write(&corrupt_path, b"not a sqlite database").unwrap();
    let detail = tgx_store::recovery::detect_corruption(&corrupt_path)
        .unwrap()
        .expect("corruption detected");
    assert!(!detail.is_empty());
    app.enter_recovery(StartupFailure::StoreCorrupt {
        backup_path: Some(corrupt_path),
    });
    assert_eq!(app.screen, Screen::Recovery);
    assert_eq!(
        app.view_model().error,
        Some(MessageKey::MainRecoveryStoreCorrupt)
    );

    let outcome = app.recover(RecoveryAction::ClearCache).await.unwrap();
    assert_eq!(outcome, RecoveryOutcome::ClearCacheRequested);
    assert!(
        !cached_file.exists(),
        "clear-cache recovery must remove files"
    );

    let outcome = app.recover(RecoveryAction::Retry).await.unwrap();
    assert_eq!(outcome, RecoveryOutcome::Retry);
    assert_eq!(app.screen, Screen::Boot);

    app.enter_recovery(StartupFailure::StoreOpen {
        detail: "permission denied".into(),
    });
    let outcome = app.recover(RecoveryAction::Quit).await.unwrap();
    assert_eq!(outcome, RecoveryOutcome::Quit);
    assert!(app.should_quit);

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn chat_list_virtualizes_ten_thousand_dialogs_and_context_actions_route() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let fake = FakeBackend::new("1");
    let runtime = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    );
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_runtime(runtime.clone());

    let dialogs: Vec<Dialog> = (1..=10_000).map(|id| dialog(id, 0, 10_000 - id)).collect();
    let peers: Vec<Peer> = (1..=10_000)
        .map(|id| peer(id, &format!("Chat {id}")))
        .collect();
    app.main.chat_list.apply_dialogs(dialogs, peers);
    let (range, rows) = app.main.chat_list.visible_rows();
    assert_eq!(range.start, 0);
    assert!(range.len() <= 20);
    assert_eq!(rows.len(), range.len());
    assert_eq!(rows[0].peer_id, PeerId(1));

    app.main.chat_list.set_scroll_offset(72.0 * 5000.0);
    let (range, rows) = app.main.chat_list.visible_rows();
    assert_eq!(range.start, 4996);
    assert!(rows.len() <= 20);
    assert_eq!(rows[0].peer_id, PeerId(4997));

    // Mark-read routes to runtime; pin/mute/archive defer clearly.
    let outcome = app
        .perform_context_action(PeerId(1), ChatContextAction::MarkRead)
        .await
        .unwrap();
    assert!(outcome.is_some());
    assert_eq!(
        app.perform_context_action(PeerId(1), ChatContextAction::Pin)
            .await,
        Err(MessageKey::MainActionUnavailable)
    );
    assert_eq!(
        app.perform_context_action(PeerId(20_000), ChatContextAction::MarkRead)
            .await,
        Err(MessageKey::MainChatNotFound)
    );

    runtime.shutdown().await.unwrap();
}
