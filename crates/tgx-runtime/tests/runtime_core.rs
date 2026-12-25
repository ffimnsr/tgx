mod support;

use std::time::Duration;

use support::{dialog, folder, message, peer, recv_matching, temp_store};
use tgx_core::api::{
    ApiError, Command, ConnectionState, Event, HistoryDirection, RequestId,
    COMMAND_CHANNEL_CAPACITY, EVENT_CHANNEL_CAPACITY,
};
use tgx_core::model::{
    AccountId, FolderId, Media, MediaId, MediaKind, MessageId, MessageReaction, NewsPosition,
    PeerId, ReactionKind, SendState,
};
use tgx_core::session::SessionOptions;
use tgx_runtime::backend::{BackendUpdate, DialogPage, HistoryPage, UpdateCursor, UpdateEnvelope};
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};

fn config(account: &str) -> RuntimeConfig {
    RuntimeConfig::new(AccountId(account.to_string()))
}

#[tokio::test]
async fn request_ids_correlate_and_channel_capacities_are_bounded() {
    let mut cfg = config("1");
    assert_eq!(cfg.command_capacity, COMMAND_CHANNEL_CAPACITY);
    assert_eq!(cfg.event_capacity, EVENT_CHANNEL_CAPACITY);
    cfg.command_capacity = 2;
    cfg.event_capacity = 4;

    let fake = FakeBackend::new("1");
    fake.push_folders(Ok(vec![folder(1, "All", &[])]));
    fake.push_folders(Ok(vec![]));
    let handle = spawn_runtime(fake.clone(), None, cfg);
    assert_eq!(handle.account_id(), &AccountId("1".to_string()));

    handle
        .send_with_id(RequestId(7), Command::LoadFolders)
        .await
        .unwrap();
    handle
        .send_with_id(RequestId(8), Command::LoadFolders)
        .await
        .unwrap();
    let first = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { request_id, .. } if *request_id == RequestId(7))
    })
    .await;
    let second = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { request_id, .. } if *request_id == RequestId(8))
    })
    .await;
    assert!(matches!(first, Event::FolderListLoaded { .. }));
    assert!(matches!(second, Event::FolderListLoaded { .. }));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn actor_starts_handles_commands_and_shuts_down_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    let fake = FakeBackend::with_session_lock("1", &session, SessionOptions::default()).unwrap();
    fake.push_folders(Ok(vec![folder(2, "Work", &[10])]));
    let handle = spawn_runtime(fake.clone(), None, config("1"));

    handle.send(Command::LoadFolders).await.unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;
    assert!(matches!(event, Event::FolderListLoaded { folders, .. } if folders.len() == 1));

    assert!(fake.lock_held());
    assert!(session.with_extension("lock").exists());
    handle.shutdown().await.unwrap();
    assert!(fake.shutdown_called());
    assert!(!fake.lock_held());
    assert!(!session.with_extension("lock").exists());
    assert!(handle.is_closed());
}

#[tokio::test]
async fn update_stream_new_edit_delete_and_reaction_agnostic() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.barrier().await.unwrap();

    let original = message(10, 1, "hello");
    let mut edited = original.clone();
    edited.text = "edited".to_string();
    edited.edit_date = Some(2);

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(original.clone()),
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(original.clone()),
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageEdited(edited.clone()),
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageReactions {
            peer_id: PeerId(10),
            message_id: MessageId(1),
            reactions: vec![MessageReaction {
                reaction: ReactionKind::Emoji {
                    emoticon: "👍".into(),
                },
                count: 2,
                chosen: true,
            }],
        },
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        },
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        },
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Connection(ConnectionState::Connected),
    })
    .await
    .unwrap();

    let mut upserted = 0;
    let mut edited_count = 0;
    let mut deleted = 0;
    let mut reactions_updated = 0;
    loop {
        let event = handle.recv_event().await.unwrap();
        match event {
            Event::MessageUpserted { .. } => upserted += 1,
            Event::MessageEdited { message } => {
                assert_eq!(message.text, "edited");
                edited_count += 1;
            }
            Event::MessageDeleted { .. } => deleted += 1,
            Event::MessageReactionsUpdated { reactions, .. } => {
                assert_eq!(reactions.len(), 1);
                reactions_updated += 1;
            }
            Event::ConnectionChanged {
                state: ConnectionState::Connected,
            } => break,
            _ => {}
        }
    }
    assert_eq!(upserted, 1);
    assert_eq!(edited_count, 1);
    assert_eq!(deleted, 1);
    assert_eq!(reactions_updated, 1);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn update_gap_triggers_reconcile_without_duplicates() {
    let fake = FakeBackend::new("1");
    let m1 = message(10, 1, "one");
    let m2 = message(10, 2, "two");
    let m3 = message(10, 3, "three");
    fake.push_history(Ok(HistoryPage {
        messages: vec![m1.clone(), m2.clone(), m3.clone()],
        has_more: false,
    }));
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: Some(UpdateCursor {
            pts: 1,
            seq: 1,
            date: 1,
        }),
        payload: BackendUpdate::MessageUpsert(m1.clone()),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;

    fake.send_update(UpdateEnvelope {
        cursor: Some(UpdateCursor {
            pts: 3,
            seq: 2,
            date: 2,
        }),
        payload: BackendUpdate::MessageUpsert(m3.clone()),
    })
    .await
    .unwrap();

    let mut upsert_ids = Vec::new();
    let mut gap_seen = false;
    let mut reconciled = None;
    while reconciled.is_none() {
        match handle.recv_event().await.unwrap() {
            Event::HistoryGapDetected { peer_id, .. } => {
                assert_eq!(peer_id, PeerId(10));
                gap_seen = true;
            }
            Event::MessageUpserted { message } => upsert_ids.push(message.id),
            Event::HistoryPageLoaded {
                peer_id, messages, ..
            } => {
                assert_eq!(peer_id, PeerId(10));
                reconciled = Some(messages);
            }
            _ => {}
        }
    }
    assert!(gap_seen);
    let reconciled = reconciled.unwrap();
    assert_eq!(reconciled, vec![m2]);
    assert_eq!(upsert_ids, vec![MessageId(3)]);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn live_updates_create_dialog_track_unread_and_fallback_delete() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::PeerUpdated(peer(10, "A")),
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(message(10, 1, "hello")),
    })
    .await
    .unwrap();
    let created = recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    match created {
        Event::DialogsLoaded { dialogs, .. } => {
            assert_eq!(dialogs.len(), 1);
            assert_eq!(dialogs[0].peer_id, PeerId(10));
            assert_eq!(dialogs[0].unread_count, 1);
            assert_eq!(dialogs[0].last_message_id, Some(MessageId(1)));
        }
        _ => unreachable!(),
    }

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(message(10, 2, "world")),
    })
    .await
    .unwrap();
    let unread = recv_matching(&handle, |event| {
        matches!(event, Event::UnreadChanged { .. })
    })
    .await;
    assert!(matches!(
        unread,
        Event::UnreadChanged {
            peer_id: PeerId(10),
            unread_count: 2,
        }
    ));

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::ReadInbox {
            peer_id: PeerId(10),
            max_message_id: MessageId(2),
            unread_count: Some(0),
        },
    })
    .await
    .unwrap();
    let read = recv_matching(&handle, |event| {
        matches!(event, Event::UnreadChanged { .. })
    })
    .await;
    assert!(matches!(
        read,
        Event::UnreadChanged {
            peer_id: PeerId(10),
            unread_count: 0,
        }
    ));

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageDeleted {
            peer_id: PeerId(0),
            message_id: MessageId(2),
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
            message_id: MessageId(2),
        }
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn live_media_preview_persists_across_dialog_updates() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "preview");
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), Some(store.clone()), config("1"));
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::PeerUpdated(peer(10, "A")),
    })
    .await
    .unwrap();
    let mut photo = message(10, 1, "");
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
    });
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(photo),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::ReadInbox {
            peer_id: PeerId(10),
            max_message_id: MessageId(1),
            unread_count: Some(0),
        },
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::UnreadChanged { .. })
    })
    .await;

    let stored = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let dialogs = store.list_dialogs(None).await.unwrap();
            if let Some(dialog) = dialogs.iter().find(|dialog| dialog.peer_id == 10) {
                if dialog.last_message_preview.as_deref() == Some("Photo")
                    && dialog.unread_count == 0
                    && dialog.last_message_id == Some(1)
                {
                    return dialog.clone();
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("dialog preview persisted");
    assert_eq!(stored.last_message_preview.as_deref(), Some("Photo"));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn deleting_ephemeral_latest_message_restores_previous_preview() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::PeerUpdated(peer(10, "A")),
    })
    .await
    .unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(message(10, 1, "old")),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageUpsert(message(10, 2, "ephemeral")),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(2),
        },
    })
    .await
    .unwrap();
    let deleted = handle.recv_event().await.unwrap();
    assert!(matches!(
        deleted,
        Event::MessageDeleted {
            peer_id: PeerId(10),
            message_id: MessageId(2),
        }
    ));
    let preview = handle.recv_event().await.unwrap();
    assert!(matches!(
        preview,
        Event::DialogPreviewUpdated { peer_id: PeerId(10), preview } if preview == "old"
    ));
    let loaded = handle.recv_event().await.unwrap();
    match loaded {
        Event::DialogsLoaded { dialogs, .. } => {
            assert_eq!(dialogs.len(), 1);
            assert_eq!(dialogs[0].last_message_id, Some(MessageId(1)));
            assert_eq!(dialogs[0].last_message_date, Some(1));
        }
        other => panic!("unexpected event: {other:?}"),
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn dialog_loading_pagination_and_folder_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "runtime");
    let fake = FakeBackend::new("1");
    fake.push_folders(Ok(vec![folder(2, "Work", &[10])]));
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(10, 2, 5), dialog(11, 0, 4)],
        peers: vec![peer(10, "A"), peer(11, "B")],
        next_cursor: Some("page-2".to_string()),
        has_more: true,
    }));
    fake.push_dialogs(Ok(DialogPage {
        dialogs: vec![dialog(12, 0, 3)],
        peers: vec![peer(12, "C")],
        next_cursor: None,
        has_more: false,
    }));
    let handle = spawn_runtime(fake.clone(), Some(store.clone()), config("1"));

    handle.send(Command::LoadFolders).await.unwrap();
    let folders = recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;
    assert!(matches!(folders, Event::FolderListLoaded { folders, .. } if folders.len() == 1));

    handle
        .send(Command::LoadDialogs {
            folder_id: Some(FolderId(2)),
        })
        .await
        .unwrap();
    let filtered = recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    let dialogs = match filtered {
        Event::DialogsLoaded { dialogs, .. } => dialogs,
        _ => unreachable!(),
    };
    assert_eq!(dialogs.len(), 1);
    assert_eq!(dialogs[0].peer_id, PeerId(10));

    handle
        .send(Command::LoadDialogs { folder_id: None })
        .await
        .unwrap();
    let second = recv_matching(&handle, |event| {
        matches!(event, Event::DialogsLoaded { .. })
    })
    .await;
    let dialogs = match second {
        Event::DialogsLoaded { dialogs, .. } => dialogs,
        _ => unreachable!(),
    };
    assert_eq!(dialogs.len(), 3);
    assert!(dialogs.iter().any(|dialog| dialog.peer_id == PeerId(12)));

    let stored = store.list_dialogs(None).await.unwrap();
    assert_eq!(stored.len(), 3);
    let folders = store.list_folders().await.unwrap();
    assert_eq!(folders.len(), 1);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn history_paging_empty_partial_overlap_dedupe() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "history");
    let fake = FakeBackend::new("1");
    let m1 = message(10, 1, "one");
    let m2 = message(10, 2, "two");
    let m3 = message(10, 3, "three");
    fake.push_history(Ok(HistoryPage {
        messages: Vec::new(),
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![m1.clone(), m2.clone()],
        has_more: true,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![m2.clone(), m3.clone()],
        has_more: false,
    }));
    let handle = spawn_runtime(fake.clone(), Some(store.clone()), config("1"));

    let mut pages = Vec::new();
    for _ in 0..3 {
        handle
            .send(Command::LoadHistory {
                peer_id: PeerId(10),
                anchor: None,
                limit: 2,
                direction: HistoryDirection::Older,
            })
            .await
            .unwrap();
        let event = recv_matching(&handle, |event| {
            matches!(event, Event::HistoryPageLoaded { .. })
        })
        .await;
        if let Event::HistoryPageLoaded {
            messages, has_more, ..
        } = event
        {
            pages.push((messages, has_more));
        }
    }
    assert!(pages[0].0.is_empty());
    assert!(!pages[0].1);
    assert_eq!(pages[1].0, vec![m1, m2]);
    assert!(pages[1].1);
    assert_eq!(pages[2].0, vec![m3]);
    assert!(!pages[2].1);

    let stored = store
        .page_messages(10, None, tgx_store::messages::PageDirection::Older, 10)
        .await
        .unwrap();
    assert_eq!(stored.len(), 3);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn send_text_pending_acked_failure_and_retry() {
    let fake = FakeBackend::new("1");
    let acked = message(10, 10, "hello");
    let retry = message(10, 11, "retry");
    fake.push_send(Ok(acked.clone()));
    fake.push_send(Err(ApiError::Permission("CHAT_WRITE_FORBIDDEN".into())));
    fake.push_send(Ok(retry.clone()));
    let handle = spawn_runtime(fake.clone(), None, config("1"));

    handle
        .send(Command::SendText {
            peer_id: PeerId(10),
            text: "hello".to_string(),
            reply_to: Some(MessageId(1)),
        })
        .await
        .unwrap();
    let pending = recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { message } if message.send_state == SendState::Pending)
    })
    .await;
    let local_id = match &pending {
        Event::MessageUpserted { message } => message.local_id.clone().unwrap(),
        _ => unreachable!(),
    };
    let ack = recv_matching(&handle, |event| {
        matches!(event, Event::MessageSendAcked { .. })
    })
    .await;
    match ack {
        Event::MessageSendAcked {
            local_id: ack_local,
            message,
        } => {
            assert_eq!(ack_local, local_id);
            assert_eq!(message.id, MessageId(10));
            assert_eq!(message.send_state, SendState::Sent);
        }
        _ => unreachable!(),
    }

    handle
        .send(Command::SendText {
            peer_id: PeerId(10),
            text: "blocked".to_string(),
            reply_to: None,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { message } if message.send_state == SendState::Pending)
    })
    .await;
    let failed = recv_matching(&handle, |event| {
        matches!(event, Event::MessageSendFailed { .. })
    })
    .await;
    assert!(matches!(
        failed,
        Event::MessageSendFailed {
            error: ApiError::Permission(_),
            ..
        }
    ));

    handle
        .send(Command::SendText {
            peer_id: PeerId(10),
            text: "retry".to_string(),
            reply_to: None,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { message } if message.send_state == SendState::Pending)
    })
    .await;
    let ack = recv_matching(&handle, |event| {
        matches!(event, Event::MessageSendAcked { .. })
    })
    .await;
    assert!(matches!(
        ack,
        Event::MessageSendAcked { message, .. } if message.id == MessageId(11)
    ));

    let sends: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, tgx_runtime::FakeCall::SendText { .. }))
        .collect();
    assert_eq!(sends.len(), 3);
    assert!(matches!(
        &sends[0],
        tgx_runtime::FakeCall::SendText {
            reply_to: Some(MessageId(1)),
            ..
        }
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn edit_delete_forward_and_permission_not_found_errors() {
    let fake = FakeBackend::new("1");
    let mut edited = message(10, 5, "old");
    edited.text = "new".to_string();
    edited.edit_date = Some(9);
    let forwarded = message(20, 8, "fwd");
    fake.push_edit(Ok(edited.clone()));
    fake.push_delete(Ok(()));
    fake.push_forward(Ok(vec![forwarded.clone()]));
    fake.push_edit(Err(ApiError::Permission("CHANNEL_PRIVATE".into())));
    fake.push_delete(Err(ApiError::NotFound("message not found".into())));
    let handle = spawn_runtime(fake.clone(), None, config("1"));

    handle
        .send(Command::EditMessage {
            peer_id: PeerId(10),
            message_id: MessageId(5),
            text: "new".to_string(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageEdited { .. })
    })
    .await;
    assert!(matches!(event, Event::MessageEdited { message } if message.text == "new"));

    handle
        .send(Command::DeleteMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(5), MessageId(6)],
        })
        .await
        .unwrap();
    for _ in 0..2 {
        recv_matching(&handle, |event| {
            matches!(event, Event::MessageDeleted { .. })
        })
        .await;
    }

    handle
        .send(Command::ForwardMessages {
            from_peer: PeerId(10),
            to_peer: PeerId(20),
            message_ids: vec![MessageId(7)],
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;
    assert!(matches!(event, Event::MessageUpserted { message } if message.id == MessageId(8)));

    handle
        .send(Command::EditMessage {
            peer_id: PeerId(10),
            message_id: MessageId(5),
            text: "bad".to_string(),
        })
        .await
        .unwrap();
    let error = recv_matching(&handle, |event| matches!(event, Event::Error { .. })).await;
    assert!(matches!(
        error,
        Event::Error {
            request_id: Some(_),
            error: ApiError::Permission(_)
        }
    ));

    handle
        .send(Command::DeleteMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(99)],
        })
        .await
        .unwrap();
    let error = recv_matching(&handle, |event| matches!(event, Event::Error { .. })).await;
    assert!(matches!(
        error,
        Event::Error {
            request_id: Some(_),
            error: ApiError::NotFound(_)
        }
    ));
    handle.shutdown().await.unwrap();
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
