mod support;

use std::time::Duration;

use support::{dialog, folder, message, peer, recv_matching, temp_store};
use tgx_core::api::{ApiError, Command, Event, HistoryDirection};
use tgx_core::model::{AccountId, FolderId, MessageId, NewsPosition, PeerId};
use tgx_runtime::backend::{BackendUpdate, DialogPage, HistoryPage, UpdateEnvelope};
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};

fn config(account: &str) -> RuntimeConfig {
    RuntimeConfig::new(AccountId(account.to_string()))
}

#[tokio::test(start_paused = true)]
async fn mark_read_debounced_and_unread_converges() {
    let fake = FakeBackend::new("1");
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 5, 20)],
        peers: vec![peer(10, "A")],
        next_cursor: None,
        has_more: false,
    }));
    let mut cfg = config("1");
    cfg.read_receipt_debounce = Duration::from_secs(10);
    let handle = spawn_runtime(fake.clone(), None, cfg);
    handle
        .send(Command::LoadDialogs { folder_id: None })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;

    for up_to in [5, 10, 20] {
        handle
            .send(Command::MarkRead {
                peer_id: PeerId(10),
                up_to_message_id: MessageId(up_to),
            })
            .await
            .unwrap();
    }
    handle.barrier().await.unwrap();

    let mut unread_events = 0;
    let mut read_event = None;
    while read_event.is_none() {
        match handle.recv_event().await.unwrap() {
            Event::UnreadChanged {
                peer_id,
                unread_count,
            } => {
                assert_eq!(peer_id, PeerId(10));
                assert_eq!(unread_count, 0);
                unread_events += 1;
            }
            Event::ReadReceiptChanged {
                peer_id,
                up_to_message_id,
            } => {
                assert_eq!(peer_id, PeerId(10));
                assert_eq!(up_to_message_id, MessageId(20));
                read_event = Some(());
            }
            _ => {}
        }
    }
    assert_eq!(unread_events, 1);
    let mark_calls: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, tgx_runtime::FakeCall::MarkRead { .. }))
        .collect();
    assert_eq!(mark_calls.len(), 1);
    assert!(matches!(
        mark_calls[0],
        tgx_runtime::FakeCall::MarkRead {
            up_to: MessageId(20),
            ..
        }
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn typing_expires_and_presence_scoped_to_active_peer() {
    let fake = FakeBackend::new("1");
    let mut cfg = config("1");
    cfg.typing_ttl = Duration::from_secs(5);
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
        .send(Command::SendTyping {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::TypingChanged { typing: true, .. })
    })
    .await;

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Typing {
            peer_id: PeerId(11),
            typing: true,
        },
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Presence {
            peer_id: PeerId(11),
            online: true,
        },
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Presence {
            peer_id: PeerId(10),
            online: true,
        },
    })
    .await
    .unwrap();
    handle.barrier().await.unwrap();
    tokio::time::advance(Duration::from_secs(6)).await;

    let mut presence_seen = false;
    let mut typing_stopped = false;
    while !(presence_seen && typing_stopped) {
        match handle.recv_event().await.unwrap() {
            Event::PresenceChanged { peer_id, online } => {
                assert_eq!(peer_id, PeerId(10));
                assert!(online);
                presence_seen = true;
            }
            Event::TypingChanged { peer_id, typing } => {
                assert_eq!(peer_id, PeerId(10), "non-active peer typing leaked");
                if !typing {
                    typing_stopped = true;
                }
            }
            _ => {}
        }
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn mark_read_failure_does_not_surface_error_event() {
    let fake = FakeBackend::new("1");
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 5, 20)],
        peers: vec![peer(10, "A")],
        next_cursor: None,
        has_more: false,
    }));
    fake.push_mark_read(Err(ApiError::Network("read failed".to_string())));
    let mut cfg = config("1");
    cfg.read_receipt_debounce = Duration::from_secs(1);
    let handle = spawn_runtime(fake, None, cfg);
    handle
        .send(Command::LoadDialogs { folder_id: None })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    handle
        .send(Command::MarkRead {
            peer_id: PeerId(10),
            up_to_message_id: MessageId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::UnreadChanged { .. })
    })
    .await;
    tokio::time::advance(Duration::from_secs(2)).await;
    let unexpected = tokio::time::timeout(Duration::from_millis(50), handle.recv_event()).await;
    assert!(
        unexpected.is_err(),
        "mark-read failure surfaced as event: {unexpected:?}"
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn news_read_failure_does_not_fail_the_feed() {
    let fake = FakeBackend::new("1");
    fake.push_news_read(Err(ApiError::Network("read failed".to_string())));
    let handle = spawn_runtime(fake, None, config("1"));
    handle
        .send(Command::ReadNewsFeed {
            position: NewsPosition {
                date: 100,
                peer_id: PeerId(10),
                message_id: MessageId(5),
            },
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    let unexpected = tokio::time::timeout(Duration::from_millis(50), handle.recv_event()).await;
    assert!(
        unexpected.is_err(),
        "news read failure surfaced as event: {unexpected:?}"
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn folder_switch_reuses_fully_loaded_dialogs_without_backend_refetch() {
    let fake = FakeBackend::new("1");
    fake.push_folders(Ok(vec![folder(2, "Work", &[10])]));
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 2, 5), dialog(11, 0, 4)],
        peers: vec![peer(10, "A"), peer(11, "B")],
        next_cursor: None,
        has_more: false,
    }));
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.send(Command::LoadFolders).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;

    handle
        .send(Command::LoadDialogs { folder_id: None })
        .await
        .unwrap();
    let first = recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    assert!(matches!(first, Event::DialogsLoaded { dialogs, .. } if dialogs.len() == 2));
    let calls_after_first = fake
        .calls()
        .iter()
        .filter(|call| matches!(call, tgx_runtime::FakeCall::LoadDialogs { .. }))
        .count();
    assert_eq!(calls_after_first, 1);

    handle
        .send(Command::LoadDialogs {
            folder_id: Some(FolderId(2)),
        })
        .await
        .unwrap();
    let second = recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    assert!(matches!(second, Event::DialogsLoaded { dialogs, .. } if dialogs.len() == 1));
    let calls_after_switch = fake
        .calls()
        .iter()
        .filter(|call| matches!(call, tgx_runtime::FakeCall::LoadDialogs { .. }))
        .count();
    assert_eq!(calls_after_switch, 1);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn switching_back_to_visited_peer_emits_full_history_page() {
    let fake = FakeBackend::new("1");
    let a1 = message(10, 1, "hello from A");
    let b1 = message(20, 1, "hello from B");
    fake.push_history(Ok(HistoryPage {
        messages: vec![a1.clone()],
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![b1.clone()],
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![a1.clone()],
        has_more: false,
    }));
    let handle = spawn_runtime(fake, None, config("1"));

    for peer_id in [PeerId(10), PeerId(20), PeerId(10)] {
        handle
            .send(Command::LoadHistory {
                peer_id,
                anchor: None,
                limit: 30,
                direction: HistoryDirection::Older,
            })
            .await
            .unwrap();
        let event = recv_matching(&handle, |event| {
            matches!(event, Event::HistoryPageLoaded { .. })
        })
        .await;
        match event {
            Event::HistoryPageLoaded {
                peer_id: loaded_peer,
                messages,
                ..
            } => {
                assert_eq!(loaded_peer, peer_id);
                assert_eq!(messages.len(), 1);
            }
            _ => unreachable!(),
        }
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn backend_deletion_purges_store_row_missing_from_runtime_state() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "stale-delete");
    store
        .upsert_message(tgx_store::messages::NewMessage {
            peer_id: 10,
            message_id: 77,
            sender_id: Some(10),
            date: 1,
            edited_at: None,
            text: String::new(),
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
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), Some(store.clone()), config("1"));
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(77),
        },
    })
    .await
    .unwrap();
    let deleted = recv_matching(&handle, |event| {
        matches!(event, Event::MessageDeleted { .. })
    })
    .await;
    assert!(matches!(
        deleted,
        Event::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(77),
        }
    ));
    let record = store.get_message(10, 77).await.unwrap().unwrap();
    assert!(record.deleted);
    handle.shutdown().await.unwrap();
}
