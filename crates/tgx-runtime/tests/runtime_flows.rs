mod support;

use std::time::Duration;

use support::{account_record, folder, message, peer, recv_matching, temp_store};
use tgx_core::api::{ApiError, Command, Event, HistoryDirection};
use tgx_core::model::{AccountId, FolderId, PeerId};
use tgx_core::session::SessionOptions;
use tgx_runtime::backend::{HistoryPage, SessionInfo};
use tgx_runtime::{
    spawn_runtime, AccountManager, FakeBackend, FakeCall, RuntimeBackend, RuntimeConfig,
};
use tgx_store::messages::{NewMessage, PageDirection};

fn config(account: &str) -> RuntimeConfig {
    RuntimeConfig::new(AccountId(account.to_string()))
}

#[tokio::test(start_paused = true)]
async fn search_boundary_debounce_and_cancellation() {
    let fake = FakeBackend::new("1");
    let alpha = message(10, 1, "alpha");
    let beta = message(10, 2, "beta");
    let global = message(20, 5, "global q2");
    fake.push_history(Ok(HistoryPage {
        messages: vec![alpha.clone(), beta.clone()],
        has_more: false,
    }));
    fake.push_search_global(Ok(vec![global.clone()]));
    let mut cfg = config("1");
    cfg.search_debounce = Duration::from_millis(100);
    let handle = spawn_runtime(fake.clone(), None, cfg);

    handle
        .send(Command::LoadHistory {
            peer_id: PeerId(10),
            anchor: None,
            limit: 10,
            direction: HistoryDirection::Older,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::HistoryPageLoaded { .. })
    })
    .await;

    handle
        .send(Command::SearchLocal {
            query: "alpha".to_string(),
        })
        .await
        .unwrap();
    handle
        .send(Command::SearchLocal {
            query: "beta".to_string(),
        })
        .await
        .unwrap();
    handle
        .send(Command::SearchGlobal {
            query: "q1".to_string(),
        })
        .await
        .unwrap();
    handle
        .send(Command::SearchGlobal {
            query: "q2".to_string(),
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    tokio::time::advance(Duration::from_millis(250)).await;

    let mut results = Vec::new();
    while results.len() < 2 {
        if let Event::SearchResults {
            query, messages, ..
        } = handle.recv_event().await.unwrap()
        {
            results.push((query, messages));
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        results,
        vec![
            ("beta".to_string(), vec![beta]),
            ("q2".to_string(), vec![global]),
        ]
    );

    let global_calls: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, FakeCall::SearchGlobal { .. }))
        .collect();
    assert_eq!(
        global_calls,
        vec![FakeCall::SearchGlobal {
            query: "q2".to_string()
        }]
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn in_chat_search_by_message_id_returns_loaded_message() {
    let fake = FakeBackend::new("1");
    let alpha = message(10, 5, "content");
    fake.push_history(Ok(HistoryPage {
        messages: vec![alpha.clone()],
        has_more: false,
    }));
    let mut cfg = config("1");
    cfg.search_debounce = Duration::from_millis(100);
    let handle = spawn_runtime(fake.clone(), None, cfg);

    handle
        .send(Command::LoadHistory {
            peer_id: PeerId(10),
            anchor: None,
            limit: 10,
            direction: HistoryDirection::Older,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::HistoryPageLoaded { .. })
    })
    .await;

    handle
        .send(Command::SearchInChat {
            peer_id: PeerId(10),
            query: "5".to_string(),
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    tokio::time::advance(Duration::from_millis(250)).await;

    let event = recv_matching(&handle, |event| {
        matches!(event, Event::SearchResults { .. })
    })
    .await;
    match event {
        Event::SearchResults {
            query, messages, ..
        } => {
            assert_eq!(query, "5");
            assert_eq!(messages, vec![alpha]);
        }
        _ => unreachable!(),
    }
    assert!(!fake
        .calls()
        .into_iter()
        .any(|call| matches!(call, FakeCall::SearchInChat { .. })));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn folders_profile_and_sessions_commands() {
    let fake = FakeBackend::new("1");
    fake.push_folders(Ok(vec![folder(2, "Work", &[10])]));
    fake.push_folder_update(Ok(vec![folder(2, "Work", &[10, 11])]));
    fake.push_self(Ok(peer(1, "Me")));
    fake.push_update_profile(Ok(()));
    fake.push_self(Ok(peer(1, "Me2")));
    fake.push_sessions(Ok(vec![SessionInfo {
        id: "1".to_string(),
        current: true,
        device: "pc".to_string(),
        platform: "linux".to_string(),
    }]));
    fake.push_terminate(Ok(()));
    fake.push_sessions(Ok(vec![SessionInfo {
        id: "2".to_string(),
        current: true,
        device: "laptop".to_string(),
        platform: "linux".to_string(),
    }]));
    let handle = spawn_runtime(fake.clone(), None, config("1"));

    handle.send(Command::LoadFolders).await.unwrap();
    let folders = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;
    assert!(matches!(folders, Event::FolderListLoaded { folders, .. } if folders.len() == 1));

    handle
        .send(Command::SetFolderPeer {
            folder_id: FolderId(2),
            peer_id: PeerId(11),
            include: true,
        })
        .await
        .unwrap();
    let folders = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;
    assert!(
        matches!(folders, Event::FolderListLoaded { folders, .. } if folders[0].rules.len() == 2)
    );

    handle.send(Command::LoadSelf).await.unwrap();
    let me = recv_matching(&handle, |event| matches!(event, Event::SelfUpdated { .. })).await;
    assert!(matches!(me, Event::SelfUpdated { peer } if peer.display_name == "Me"));

    handle
        .send(Command::UpdateProfile {
            first_name: Some("Me".to_string()),
            last_name: None,
            bio: Some("bio".to_string()),
        })
        .await
        .unwrap();
    let me = recv_matching(&handle, |event| matches!(event, Event::SelfUpdated { .. })).await;
    assert!(matches!(me, Event::SelfUpdated { peer } if peer.display_name == "Me2"));

    handle.send(Command::LoadSessions).await.unwrap();
    let sessions = recv_matching(&handle, |event| {
        matches!(event, Event::SessionListUpdated { .. })
    })
    .await;
    assert!(
        matches!(sessions, Event::SessionListUpdated { session_ids, .. } if session_ids == vec!["1".to_string()])
    );

    handle
        .send(Command::TerminateSession {
            session_id: "1".to_string(),
        })
        .await
        .unwrap();
    let sessions = recv_matching(&handle, |event| {
        matches!(event, Event::SessionListUpdated { .. })
    })
    .await;
    assert!(
        matches!(sessions, Event::SessionListUpdated { session_ids, .. } if session_ids == vec!["2".to_string()])
    );

    let calls = fake.calls();
    assert!(calls.contains(&FakeCall::LoadFolders));
    assert!(calls.contains(&FakeCall::SetFolderPeer {
        folder_id: FolderId(2),
        peer_id: PeerId(11),
        include: true,
    }));
    assert!(calls.contains(&FakeCall::UpdateProfile));
    assert!(calls.contains(&FakeCall::TerminateSession {
        session_id: "1".to_string()
    }));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn account_manager_isolates_stores_events_locks_and_enforces_limit() {
    let dir = tempfile::tempdir().unwrap();
    let store1 = temp_store(dir.path(), "account1");
    let store2 = temp_store(dir.path(), "account2");
    let session1 = dir.path().join("session1");
    let session2 = dir.path().join("session2");
    let backend1 =
        FakeBackend::with_session_lock("1", &session1, SessionOptions::default()).unwrap();
    let backend2 =
        FakeBackend::with_session_lock("2", &session2, SessionOptions::default()).unwrap();
    backend1.push_folders(Ok(vec![folder(1, "One", &[10])]));
    backend2.push_folders(Ok(vec![folder(2, "Two", &[20])]));

    let mut limited = AccountManager::new(1);
    let id1 = limited
        .add_account(
            account_record(1, "one"),
            backend1.clone(),
            store1.clone(),
            session1.clone(),
            config("1"),
        )
        .await
        .unwrap();
    assert_eq!(id1, AccountId("1".to_string()));
    let denied = limited
        .add_account(
            account_record(2, "two"),
            backend2.clone(),
            store2.clone(),
            session2.clone(),
            config("2"),
        )
        .await;
    assert!(matches!(denied, Err(ApiError::Permission(_))));
    limited.shutdown_all().await;
    assert!(!backend1.lock_held());
    backend2.shutdown().await.unwrap();
    assert!(!backend2.lock_held());

    let store1 = temp_store(dir.path(), "account1b");
    let store2 = temp_store(dir.path(), "account2b");
    let backend1 =
        FakeBackend::with_session_lock("1", &session1, SessionOptions::default()).unwrap();
    let backend2 =
        FakeBackend::with_session_lock("2", &session2, SessionOptions::default()).unwrap();
    backend1.push_folders(Ok(vec![folder(1, "One", &[10])]));
    backend2.push_folders(Ok(vec![folder(2, "Two", &[20])]));

    let mut manager = AccountManager::new(2);
    let id1 = manager
        .add_account(
            account_record(1, "one"),
            backend1.clone(),
            store1.clone(),
            session1.clone(),
            config("1"),
        )
        .await
        .unwrap();
    let id2 = manager
        .add_account(
            account_record(2, "two"),
            backend2.clone(),
            store2.clone(),
            session2.clone(),
            config("2"),
        )
        .await
        .unwrap();
    assert_eq!(manager.active_account(), Some(&id1));
    assert!(backend1.lock_held());
    assert!(backend2.lock_held());
    assert!(session1.with_extension("lock").exists());
    assert!(session2.with_extension("lock").exists());

    let runtime1 = manager.runtime(&id1).unwrap();
    let runtime2 = manager.runtime(&id2).unwrap();
    runtime1.send(Command::LoadFolders).await.unwrap();
    let event = recv_matching(&runtime1, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;
    assert!(matches!(event, Event::FolderListLoaded { folders, .. } if folders[0].title == "One"));
    assert!(runtime2.try_recv_event().await.unwrap().is_none());

    store1
        .upsert_message(NewMessage {
            peer_id: 10,
            message_id: 1,
            sender_id: Some(10),
            date: 1,
            edited_at: None,
            text: "isolated".to_string(),
            service: None,
            grouped_id: None,
            entities_json: "[]".to_string(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
        })
        .await
        .unwrap();
    assert_eq!(
        store1
            .page_messages(10, None, PageDirection::Older, 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(store2
        .page_messages(10, None, PageDirection::Older, 10)
        .await
        .unwrap()
        .is_empty());

    manager.switch_account(&id2).await.unwrap();
    assert_eq!(manager.active_account(), Some(&id2));
    let accounts = manager.list_accounts();
    assert!(accounts
        .iter()
        .any(|account| account.account_id == id2 && account.active));
    assert!(accounts
        .iter()
        .any(|account| account.account_id == id1 && !account.active));

    manager.remove_account(&id1).await.unwrap();
    assert!(!backend1.lock_held());
    assert!(!session1.with_extension("lock").exists());
    assert!(backend2.lock_held());
    assert_eq!(manager.account_count(), 1);

    manager.shutdown_all().await;
    assert!(!backend2.lock_held());
    assert!(!session2.with_extension("lock").exists());
}

#[tokio::test]
async fn accounts_loaded_reports_store_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "accounts");
    store
        .add_account(account_record(42, "forty-two"))
        .await
        .unwrap();
    let fake = FakeBackend::new("42");
    let handle = spawn_runtime(fake, Some(store), config("42"));
    let request_id = handle.send(Command::LoadAccounts).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::AccountsLoaded { .. })
    })
    .await;
    match event {
        Event::AccountsLoaded {
            request_id: id,
            accounts,
        } => {
            assert_eq!(id, request_id);
            assert_eq!(accounts.len(), 1);
            assert_eq!(accounts[0].id, AccountId("42".to_string()));
            assert_eq!(accounts[0].label, "forty-two");
        }
        _ => unreachable!(),
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn stop_logout_and_reconnect_commands_emit_connection_events() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle
        .send(Command::StartAccount {
            account_id: AccountId("1".to_string()),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::ConnectionChanged {
                state: tgx_core::api::ConnectionState::Connected
            }
        )
    })
    .await;

    handle
        .send(Command::StopAccount {
            account_id: AccountId("1".to_string()),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::ConnectionChanged {
                state: tgx_core::api::ConnectionState::Disconnected
            }
        )
    })
    .await;

    handle
        .send(Command::LogoutAccount {
            account_id: AccountId("1".to_string()),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: tgx_core::api::AuthState::LoggedOut,
                ..
            }
        )
    })
    .await;
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::Logout)));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn stale_low_resolution_cached_thumbnail_triggers_backend_refresh() {
    fn jpeg_with_sof(width: u16, height: u16) -> Vec<u8> {
        vec![
            0xFF,
            0xD8,
            0xFF,
            0xC0,
            0x00,
            0x11,
            0x08,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            0x03,
            0x01,
            0x22,
            0x00,
            0x02,
            0x11,
            0x01,
            0x03,
            0x11,
            0x01,
            0xFF,
            0xD9,
        ]
    }

    let dir = tempfile::tempdir().unwrap();
    let fake = FakeBackend::new("1");
    let mut cfg = config("1");
    cfg.media_cache_root = dir.path().join("media");
    let thumb_dir = cfg.media_cache_root.join("thumbs");
    std::fs::create_dir_all(&thumb_dir).unwrap();
    std::fs::write(thumb_dir.join("peer_10_msg_5.jpg"), jpeg_with_sof(30, 40)).unwrap();
    let handle = spawn_runtime(fake.clone(), None, cfg);
    fake.push_thumbnail(Ok(Some(4)));

    handle
        .send(Command::DownloadThumbnail {
            peer_id: PeerId(10),
            message_id: tgx_core::model::MessageId(5),
        })
        .await
        .unwrap();
    recv_matching(
        &handle,
        |event| matches!(event, Event::ThumbnailReady { message_id, .. } if message_id.0 == 5),
    )
    .await;
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, FakeCall::DownloadThumbnail { .. })));
    handle.shutdown().await.unwrap();
}
