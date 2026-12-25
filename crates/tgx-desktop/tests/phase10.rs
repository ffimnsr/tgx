use std::path::Path;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use tgx_core::api::{ApiError, Command, ConnectionState, Event, RequestId};
use tgx_core::config::{write_config, AppConfig};
use tgx_core::model::{AccountId, Dialog, Message, MessageId, Peer, PeerId, PeerKind, SendState};
use tgx_desktop::accounts::AccountSwitcherState;
use tgx_desktop::crypto::is_encrypted_envelope;
use tgx_desktop::deep_links::{parse_deep_link, DeepLinkAction};
use tgx_desktop::media::cache_key;
use tgx_desktop::media::security::{
    summarize_media, validate_image_mime, validate_save_name, OpenPolicy,
};
use tgx_desktop::media::{DecodeLimits, ImageFormat, MediaCache};
use tgx_desktop::passcode::PasscodeState;
use tgx_desktop::performance::{
    measure_cached_paint, run_performance_suite, PERF_DIALOG_COUNT, PERF_LARGE_MEDIA_BYTES,
    PERF_TOTAL_MESSAGE_COUNT,
};
use tgx_desktop::search::{
    highlight_text, MessageSearchPhase, SearchScope, MESSAGE_SEARCH_DEBOUNCE,
};
use tgx_desktop::theme::{TextDirection, ThemeMode};
use tgx_desktop::toast::ToastQueue;
use tgx_desktop::{App, MessageKey, Screen};
use tgx_runtime::{spawn_runtime, AccountManager, FakeBackend, FakeCall, RuntimeConfig};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::{spawn_store_actor, StoreHandle};
use tgx_store::chats::{DialogRecord, PeerRecord};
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

async fn seed_chat(store: &StoreHandle) {
    let peer = peer(10, "Alice");
    let dialog = dialog(10, 0, 5);
    store
        .upsert_peer(PeerRecord {
            peer_id: peer.id.0,
            kind: "user".into(),
            access_hash: None,
            username: peer.username.clone(),
            title: Some(peer.display_name.clone()),
            phone: None,
        })
        .await
        .unwrap();
    store
        .upsert_dialog(DialogRecord {
            peer_id: dialog.peer_id.0,
            folder_id: dialog.folder_id.map(|f| f.0 as i64).unwrap_or(0),
            pinned: dialog.pinned,
            order_key: dialog.sort_key,
            unread_count: 0,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: dialog.last_message_id.map(|m| m.0 as i64),
            last_message_preview: Some("hello".into()),
        })
        .await
        .unwrap();
}

async fn seed_message(store: &StoreHandle, peer_id: i64, id: i64, text: &str) {
    store
        .upsert_message(NewMessage {
            peer_id,
            message_id: id,
            sender_id: Some(peer_id),
            date: 1_700_000_000 + id,
            edited_at: None,
            text: text.to_string(),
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
}

async fn pump_search(app: &mut App, fake: &FakeBackend, query: &str) -> Vec<Event> {
    let runtime = app.runtime.clone().unwrap();
    let mut events = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = runtime.try_recv_event().await.unwrap() {
            let is_results = matches!(
                &event,
                Event::SearchResults { query: q, .. } if q == query
            );
            events.push(event.clone());
            app.handle_event(event).await;
            if is_results {
                return events;
            }
        }
        if tokio::time::Instant::now() >= deadline {
            panic!(
                "search results not received for {query}; phase={:?}; events={events:?}; fake_calls={:?}",
                app.message_search().phase,
                fake.calls()
            );
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

#[tokio::test]
async fn search_local_global_in_chat_highlight_paging_and_jump() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat(&store).await;
    for id in 1..=45 {
        seed_message(&store, 10, id, &format!("needle message {id}")).await;
    }
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let fake = FakeBackend::new("1");
    let mut runtime_config = RuntimeConfig::new(AccountId("1".into()));
    runtime_config.search_debounce = Duration::ZERO;
    let runtime = spawn_runtime(fake.clone(), Some(store.clone()), runtime_config);
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime.clone());
    app.load_cached_chat_list().await.unwrap();
    assert_eq!(app.screen, Screen::Main);

    let t0 = Instant::now();
    app.set_message_search_query("needle", t0);
    assert_eq!(app.message_search().phase, MessageSearchPhase::Debouncing);
    assert!(app.message_search_tick_command(t0).is_none());
    let request_id = app
        .run_message_search_tick(t0 + MESSAGE_SEARCH_DEBOUNCE)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(request_id, RequestId(1));
    pump_search(&mut app, &fake, "needle").await;
    assert_eq!(app.message_search().phase, MessageSearchPhase::Results);
    assert_eq!(app.message_search().results.len(), 45);
    assert_eq!(app.message_search().page_count(), 3);
    let rows = app.message_search_rows();
    assert_eq!(rows.len(), 20);
    assert!(rows[0]
        .snippet
        .iter()
        .any(|span| span.highlighted && span.text == "needle"));
    assert!(app.select_next_search_result());
    assert!(app.next_search_page());
    assert_eq!(app.message_search().page, 1);
    assert!(app.next_search_page());
    assert_eq!(app.message_search().page_slice().len(), 5);

    let commands = app
        .open_search_result(PeerId(10), MessageId(2))
        .await
        .unwrap();
    assert!(commands
        .iter()
        .all(|command| !matches!(command, Command::LoadMessage { .. })));
    assert!(app.main.pending_search_jump.is_none());
    assert_eq!(app.main.chat_pane.peer_id, Some(PeerId(10)));

    let commands = app
        .open_search_result(PeerId(10), MessageId(999))
        .await
        .unwrap();
    assert!(commands
        .iter()
        .any(|command| matches!(command, Command::LoadMessage { message_id, .. } if *message_id == MessageId(999))));
    assert_eq!(
        app.main.pending_search_jump,
        Some((PeerId(10), MessageId(999)))
    );

    // Server global search through the fake backend.
    let global_hit = message(10, 99, "global needle");
    fake.push_search_global(Ok(vec![global_hit]));
    let t1 = t0 + Duration::from_secs(1);
    app.set_message_search_scope(SearchScope::Global, t1);
    app.run_message_search_tick(t1 + MESSAGE_SEARCH_DEBOUNCE)
        .await
        .unwrap()
        .unwrap();
    pump_search(&mut app, &fake, "needle").await;
    assert!(app
        .message_search()
        .results
        .iter()
        .any(|m| m.id == MessageId(99)));
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::SearchGlobal { query } if query == "needle")));

    // In-chat server search.
    fake.push_search_chat(Ok(vec![message(10, 100, "chat needle")]));
    let t2 = t1 + Duration::from_secs(1);
    app.set_message_search_scope(SearchScope::InChat(PeerId(10)), t2);
    app.run_message_search_tick(t2 + MESSAGE_SEARCH_DEBOUNCE)
        .await
        .unwrap()
        .unwrap();
    pump_search(&mut app, &fake, "needle").await;
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SearchInChat { peer_id, query } if *peer_id == PeerId(10) && query == "needle"
    )));

    // Debouncing a changed query cancels the old request before it is sent.
    app.set_message_search_query("second", t2 + Duration::from_secs(2));
    assert!(app
        .message_search_tick_command(t2 + Duration::from_secs(2) + MESSAGE_SEARCH_DEBOUNCE / 2)
        .is_none());
    assert_eq!(
        app.message_search_tick_command(t2 + Duration::from_secs(2) + MESSAGE_SEARCH_DEBOUNCE),
        Some(Command::SearchInChat {
            peer_id: PeerId(10),
            query: "second".into()
        })
    );
    app.set_message_search_query("cancel-me", t2 + Duration::from_secs(3));
    app.cancel_message_search().await.unwrap();
    assert_eq!(app.message_search().phase, MessageSearchPhase::Idle);
    assert!(app.message_search().results.is_empty());

    let mut banner = tgx_desktop::banner::ConnectionBanner::default();
    banner.apply_event(&Event::SessionRevoked {
        error: ApiError::Internal("expired".into()),
    });
    assert_eq!(banner.message_key(), Some(MessageKey::SessionRevoked));
    assert!(banner.is_session_revoked());
    banner.apply_event(&Event::ConnectionChanged {
        state: ConnectionState::Connected,
    });
    assert!(!banner.is_session_revoked());
    assert_eq!(banner.message_key(), None);
    runtime.shutdown().await.unwrap();
}

#[tokio::test]
async fn passcode_lock_encrypts_settings_and_cache_and_recovers_after_restart() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path.clone(), vec![account(1, true)], true);
    app.set_cache_root(dir.path().join("media-cache"));
    app.set_theme_mode(ThemeMode::Dark).unwrap();
    app.set_accent(Some(0x10B981)).unwrap();
    let t0 = Instant::now();
    app.enable_passcode("correct-pass", 30, t0).unwrap();
    assert!(app.passcode_configured());
    assert!(!app.passcode_locked());
    let settings_raw = std::fs::read(dir.path().join("ui-settings.json")).unwrap();
    assert!(is_encrypted_envelope(&settings_raw));
    assert!(!String::from_utf8_lossy(&settings_raw).contains("dark"));

    let account_id = app.media_cache().unwrap().account_id().to_string();
    let key = cache_key(&account_id, "secret", 7, "v1");
    let path = app.cache_media_bytes(&key, b"secret!").unwrap();
    let cache_raw = std::fs::read(&path).unwrap();
    assert!(!cache_raw.windows(7).any(|window| window == b"secret!"));
    assert_eq!(app.read_cached_media(&key).unwrap(), b"secret!");

    app.lock_passcode_now(t0 + Duration::from_secs(1));
    assert_eq!(app.screen, Screen::Locked);
    assert_eq!(
        app.unlock_passcode("wrong", t0 + Duration::from_secs(2)),
        Err(MessageKey::PasswordWrong)
    );
    assert_eq!(app.screen, Screen::Locked);
    app.unlock_passcode("correct-pass", t0 + Duration::from_secs(3))
        .unwrap();
    assert_eq!(app.screen, Screen::Main);
    assert_eq!(
        app.theme.resolved(),
        tgx_desktop::theme::ResolvedTheme::Dark
    );
    assert_eq!(app.theme.accent(), Some(0x10B981));

    let mut restarted = App::boot(config_path.clone(), vec![account(1, true)], true);
    restarted.set_cache_root(dir.path().join("media-cache"));
    assert_eq!(restarted.screen, Screen::Locked);
    restarted
        .unlock_passcode("correct-pass", Instant::now())
        .unwrap();
    assert_eq!(restarted.screen, Screen::Main);
    assert_eq!(
        restarted.theme.resolved(),
        tgx_desktop::theme::ResolvedTheme::Dark
    );
    let now = Instant::now();
    assert!(!restarted.tick_passcode(now));
    assert!(restarted.tick_passcode(now + Duration::from_secs(31)));
    assert_eq!(restarted.screen, Screen::Locked);
    restarted
        .unlock_passcode("correct-pass", now + Duration::from_secs(32))
        .unwrap();
    assert!(restarted.on_minimize(now + Duration::from_secs(33)));
    assert_eq!(restarted.screen, Screen::Locked);
    restarted
        .unlock_passcode("correct-pass", now + Duration::from_secs(34))
        .unwrap();
    restarted
        .disable_passcode("correct-pass", now + Duration::from_secs(35))
        .unwrap();
    assert!(!restarted.passcode_configured());
    let plain = std::fs::read_to_string(dir.path().join("ui-settings.json")).unwrap();
    assert!(plain.trim_start().starts_with('{'));
    assert!(!restarted.media_cache().unwrap().has_cipher());
}

#[tokio::test]
async fn accounts_switch_order_remove_and_banner_reset() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store1 = spawn_runtime_store(&dir, "one.db", account(1, true)).await;
    let store2 = spawn_runtime_store(&dir, "two.db", account(2, false)).await;
    seed_chat(&store1).await;
    let fake1 = FakeBackend::new("1");
    let fake2 = FakeBackend::new("2");
    let session1 = dir.path().join("one.session");
    let session2 = dir.path().join("two.session");
    std::fs::write(&session1, b"session1").unwrap();
    std::fs::write(&session2, b"session2").unwrap();
    let mut manager = AccountManager::new(2);
    let id1 = manager
        .add_account(
            account(1, true),
            fake1.clone(),
            store1.clone(),
            session1.clone(),
            RuntimeConfig::new(AccountId("1".into())),
        )
        .await
        .unwrap();
    let id2 = manager
        .add_account(
            account(2, false),
            fake2.clone(),
            store2.clone(),
            session2.clone(),
            RuntimeConfig::new(AccountId("2".into())),
        )
        .await
        .unwrap();
    assert_eq!(id1, AccountId("1".into()));
    assert_eq!(id2, AccountId("2".into()));

    let mut app = App::boot(config_path, vec![account(1, true), account(2, false)], true);
    app.attach_account_manager(manager);
    assert_eq!(app.account_rows().len(), 2);
    let commands = app.switch_account(id2.clone()).await.unwrap();
    assert!(commands
        .iter()
        .any(|command| matches!(command, Command::LoadSelf)));
    assert_eq!(app.active_account, Some(id2.clone()));
    assert_eq!(app.runtime.as_ref().unwrap().account_id(), &id2);
    assert_eq!(app.main.chat_list.row_count(), 0);
    assert!(app.main.banner.visible());

    assert!(app.move_account(&id2, true).await.unwrap());
    assert_eq!(
        app.account_rows()
            .iter()
            .map(|row| row.account_id.clone())
            .collect::<Vec<_>>(),
        vec![id2.clone(), id1.clone()]
    );

    app.request_remove_account(id2.clone());
    let commands = app.confirm_remove_account(true).await.unwrap();
    assert!(!commands.is_empty());
    assert_eq!(app.active_account, Some(id1.clone()));
    assert_eq!(app.account_rows().len(), 1);
    assert!(!session2.exists());
    assert!(app.account_manager.as_ref().unwrap().account_count() == 1);
    assert_eq!(app.runtime.as_ref().unwrap().account_id(), &id1);
}

async fn spawn_runtime_store(dir: &TempDir, name: &str, _record: AccountRecord) -> StoreHandle {
    tgx_store::actor::spawn_store_actor(dir.path().join(name), 16).unwrap()
}

#[tokio::test]
async fn clear_cache_and_logout_delete_local_data_have_scoped_effects() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat(&store).await;
    seed_message(&store, 10, 1, "keep me until logout").await;
    let mut app = App::boot(config_path, vec![account(1, true)], true);
    app.attach_store(store.clone());
    app.set_cache_root(dir.path().join("media-cache"));
    app.load_cached_chat_list().await.unwrap();
    let account_id = app.media_cache().unwrap().account_id().to_string();
    let key = cache_key(&account_id, "file", 4, "v1");
    let cached = app.cache_media_bytes(&key, b"data").unwrap();
    assert!(cached.exists());

    app.request_clear_cache();
    assert!(app.is_confirming_clear_cache());
    app.confirm_clear_cache().await.unwrap();
    assert!(!cached.exists());
    assert!(!app.is_confirming_clear_cache());
    assert_eq!(store.list_accounts().await.unwrap().len(), 1);
    assert_eq!(
        store
            .page_messages(10, None, tgx_store::messages::PageDirection::Older, 10)
            .await
            .unwrap()
            .len(),
        1
    );

    let session = dir.path().join("active.session");
    std::fs::write(&session, b"session").unwrap();
    app.session_path = Some(session.clone());
    app.request_logout();
    app.confirm_logout(true).await.unwrap();
    assert!(!session.exists());
    assert!(store.list_accounts().await.unwrap().is_empty());
    assert!(store
        .page_messages(10, None, tgx_store::messages::PageDirection::Older, 10)
        .await
        .unwrap()
        .is_empty());
    assert!(app.accounts.is_empty());
}

#[test]
fn performance_fixtures_and_memory_bounds_are_bounded() {
    let dir = TempDir::new().unwrap();
    let report = run_performance_suite(&dir.path().join("config.toml"));
    println!("performance report: {report:?}");
    assert_eq!(report.dialog_count, PERF_DIALOG_COUNT);
    assert_eq!(report.message_count, PERF_TOTAL_MESSAGE_COUNT);
    assert_eq!(report.large_media_bytes, PERF_LARGE_MEDIA_BYTES);
    assert!(report.visible_dialog_rows <= 20);
    assert!(report.visible_message_items <= 20);
    assert!(report.media_chunks > 0);
    assert!(report.media_progress_updates <= 40);
    assert!(report.media_progress_updates >= 2);
    assert_eq!(report.cold_start_screen, Screen::Config);
    assert!(report.estimated_message_bytes > 0);

    let mut toasts = ToastQueue::default();
    let now = Instant::now();
    for _ in 0..100 {
        toasts.push(MessageKey::SettingsSaved, None, now);
    }
    assert!(toasts.len() <= 5);
    let mut cache = MediaCache::new(dir.path().join("cache"), "acct", 10);
    cache.insert("acct/a/1/v1", b"123456").unwrap();
    cache.insert("acct/b/1/v1", b"123456").unwrap();
    assert!(cache.total_size() <= 10);
    assert_eq!(cache.len(), 1);

    let mut switcher = AccountSwitcherState::new();
    let records: Vec<AccountRecord> = (1..=10)
        .map(|id| AccountRecord {
            account_id: id,
            label: format!("Account {id}"),
            phone: Some("+15551234567".into()),
            user_id: None,
            is_active: id == 1,
            sort_order: id,
        })
        .collect();
    switcher.sync(records, Some(AccountId("1".into())));
    assert_eq!(switcher.len(), 10);
    assert!(!switcher.can_add());
}

#[tokio::test]
async fn startup_metrics_measure_cached_paint_and_defer_network() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat(&store).await;
    let (metrics, commands) = measure_cached_paint(&config_path, store).await.unwrap();
    assert!(metrics.boot_to_cached_paint.is_some());
    assert_eq!(metrics.deferred_network_commands, 2);
    assert!(commands
        .iter()
        .any(|command| matches!(command, Command::LoadDialogs { .. })));
    assert!(commands
        .iter()
        .any(|command| matches!(command, Command::LoadFolders)));
}

#[test]
fn untrusted_input_hardening_and_redaction_checks() {
    assert_eq!(validate_save_name("../../evil.exe").unwrap(), "evil.exe");
    assert!(validate_save_name("..").is_err());
    assert!(validate_save_name("bad\0name").is_err());
    assert!(validate_save_name("CON.txt").is_ok());

    let media = tgx_core::model::Media {
        id: tgx_core::model::MediaId("m".into()),
        kind: tgx_core::model::MediaKind::Document,
        mime_type: Some("application/x-msdownload".into()),
        size: Some(10),
        file_name: Some("../../run.exe".into()),
        width: None,
        height: None,
        duration: None,
        downloadable: true,
        waveform: None,
    };
    let summary = summarize_media(&media);
    assert_eq!(summary.policy, OpenPolicy::BlockedExecutable);
    assert_eq!(summary.display_name, "run.exe");

    let limits = DecodeLimits::default();
    assert!(validate_image_mime(Some("image/png"), ImageFormat::Jpeg, &limits).is_err());
    assert!(tgx_desktop::media::parse_image_header(&[0xFF, 0xD8], &limits).is_err());
    let huge_png = {
        let mut bytes = vec![0u8; 24];
        bytes[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&100_000u32.to_be_bytes());
        bytes
    };
    assert!(tgx_desktop::media::parse_image_header(&huge_png, &limits).is_err());

    assert!(matches!(
        parse_deep_link("javascript:alert(1)"),
        DeepLinkAction::Unsupported { .. }
    ));
    assert!(matches!(
        parse_deep_link("https://example.com/x"),
        DeepLinkAction::ExternalUrl {
            requires_confirmation: true,
            ..
        }
    ));
    assert!(matches!(
        parse_deep_link("tg://resolve?domain=alice"),
        DeepLinkAction::OpenChat { .. }
    ));

    let spans = highlight_text("Secret needle", "needle", 100);
    assert!(spans
        .iter()
        .any(|span| span.highlighted && span.text == "needle"));

    let dir = TempDir::new().unwrap();
    let mut passcode = PasscodeState::new(dir.path().join("passcode.json"));
    passcode
        .enable("top-secret-pass", 60, Instant::now())
        .unwrap();
    let debug = format!("{passcode:?}");
    assert!(!debug.contains("top-secret-pass"));
    assert!(debug.contains("<redacted>"));
    assert_eq!(tgx_desktop::accounts::mask_phone("+15551234567"), "•••67");
    let theme =
        tgx_desktop::theme::ThemePalette::for_theme(tgx_desktop::theme::ResolvedTheme::Light);
    assert!(theme.contrast_ok());
    let dark = tgx_desktop::theme::ThemePalette::for_theme(tgx_desktop::theme::ResolvedTheme::Dark);
    assert!(dark.contrast_ok());
    let mut state = tgx_desktop::theme::ThemeState::new(ThemeMode::Light);
    state.set_right_to_left(true);
    assert_eq!(state.text_direction(), TextDirection::Rtl);
    state.set_reduced_motion(true);
    assert!(state.reduced_motion());
}
