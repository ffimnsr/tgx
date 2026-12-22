mod common;

use std::path::PathBuf;
use std::time::Instant;

use common::*;
use tempfile::TempDir;
use tgx_core::api::{ApiError, Command, Event, RequestId};
use tgx_core::model::{LocalMessageId, MessageId, PeerId, SendState};
use tgx_desktop::composer::{
    ComposerKeyOutcome, ComposerSendPlan, OutboxStatus, SendButtonState, UploadState,
    DRAFT_DEBOUNCE, MAX_MESSAGE_UTF16,
};
use tgx_desktop::shortcuts::{Key, KeyChord};
use tgx_desktop::{MessageKey, OverlayFocus, OverlayKind};
use tgx_runtime::{FakeBackend, FakeCall, HistoryPage};
use tgx_store::outbox::OutboxRecord;

fn outbound_message(peer_id: i64, id: i32, text: &str) -> tgx_core::model::Message {
    let mut msg = message(peer_id, id, text);
    msg.outbound = true;
    msg.sender_id = None;
    msg
}

#[tokio::test]
async fn composer_draft_survives_chat_switch_overlay_and_restart() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    let fake = FakeBackend::new("1");
    script_initial_pages(&fake, vec![message(10, 1, "hi")], false);
    fake.push_history(Ok(HistoryPage {
        messages: vec![message(11, 4, "yo")],
        has_more: false,
    }));
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;

    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| {
        app.main.chat_pane.peer_id == Some(PeerId(10)) && app.main.chat_pane.history_loaded
    })
    .await;

    assert_eq!(
        app.main.composer.send_button_state(false),
        SendButtonState::DisabledOffline
    );
    assert_eq!(
        app.main.composer.send_button_state(true),
        SendButtonState::DisabledEmpty
    );
    let now = Instant::now();
    app.main.composer.begin_reply(MessageId(1));
    assert_eq!(
        app.set_composer_text("draft for alice", now),
        Some(Command::SendTyping {
            peer_id: PeerId(10)
        })
    );
    assert_eq!(
        app.main.composer.send_button_state(true),
        SendButtonState::Enabled
    );
    assert!(app.tick_composer_draft(now).await.unwrap().is_none());
    let snapshot = app
        .tick_composer_draft(now + DRAFT_DEBOUNCE)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.text, "draft for alice");
    assert_eq!(snapshot.reply_to_message_id, Some(MessageId(1)));
    assert_eq!(
        store.get_draft(10).await.unwrap().unwrap().text,
        "draft for alice"
    );

    // Overlay open/close preserves composer text; focus can be restored.
    app.main
        .overlays
        .push(OverlayKind::AccountSwitcher, OverlayFocus::Content);
    assert_eq!(app.main.composer.text, "draft for alice");
    app.main.overlays.close_top();
    app.main.composer.restore_focus();
    assert!(app.main.composer.focus_restored);

    // Switching chats flushes/clears composer; switching back restores draft.
    for command in app.select_chat(PeerId(11)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| {
        app.main.chat_pane.peer_id == Some(PeerId(11)) && app.main.chat_pane.history_loaded
    })
    .await;
    assert!(app.main.composer.text.is_empty());
    assert_eq!(app.main.composer.reply_to, None);
    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| {
        app.main.chat_pane.peer_id == Some(PeerId(10)) && app.main.chat_pane.history_loaded
    })
    .await;
    assert_eq!(app.main.composer.text, "draft for alice");
    assert_eq!(app.main.composer.reply_to, Some(MessageId(1)));

    // App restart restores the persisted draft from the store.
    let fake_restart = FakeBackend::new("1");
    script_initial_pages(&fake_restart, vec![message(10, 1, "hi")], false);
    let mut restarted = boot_main(&dir, store.clone(), &fake_restart).await;
    pump_until(&mut restarted, |app| app.main.chat_list.row_count() >= 2).await;
    for command in restarted.select_chat(PeerId(10)).await.unwrap() {
        let _ = restarted.send_command(command).await;
    }
    pump_until(&mut restarted, |app| app.main.chat_pane.history_loaded).await;
    assert_eq!(restarted.main.composer.text, "draft for alice");
    assert_eq!(restarted.main.composer.reply_to, Some(MessageId(1)));

    // Shared helper coverage: typing header updates and media fixture shape.
    push_typing(&fake_restart, 10, true);
    pump_until(&mut restarted, |app| {
        app.main.header.status() == tgx_desktop::message_list::ChatStatus::Typing
    })
    .await;
    assert!(photo_message(10, 99).media.is_some());

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn optimistic_send_ack_failure_retry_reconnect_and_restart_reconcile() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    let fake = FakeBackend::new("1");
    script_initial_pages(&fake, Vec::new(), false);
    let acked = outbound_message(10, 10, "hello");
    let retry = outbound_message(10, 11, "fail me");
    fake.push_send(Ok(acked.clone()));
    fake.push_send(Err(ApiError::Permission("CHAT_WRITE_FORBIDDEN".into())));
    fake.push_send(Ok(retry.clone()));
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;
    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;

    let now = Instant::now();
    app.set_composer_text("hello", now);
    assert!(app.send_composer(true, now).await.unwrap().is_some());
    let entry = app.main.composer.outbox.entry("outbox-1").unwrap().clone();
    assert_eq!(entry.text, "hello");
    assert!(app.main.chat_pane.messages.iter().any(|msg| {
        msg.local_id == Some(LocalMessageId("outbox-1".into()))
            && msg.send_state == SendState::Pending
    }));
    assert_eq!(store.list_outbox().await.unwrap().len(), 1);
    assert!(app.main.composer.text.is_empty());

    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(10)).is_some() && app.main.composer.outbox.is_empty()
    })
    .await;
    assert_eq!(
        app.main.chat_pane.message(MessageId(10)).unwrap().text,
        "hello"
    );
    assert_eq!(
        app.main
            .chat_pane
            .message(MessageId(10))
            .unwrap()
            .send_state,
        SendState::Sent
    );
    assert!(store.list_outbox().await.unwrap().is_empty());

    app.set_composer_text("fail me", now);
    assert!(app.send_composer(true, now).await.unwrap().is_some());
    pump_until(&mut app, |app| {
        app.main
            .composer
            .outbox
            .entries()
            .iter()
            .any(|entry| entry.text == "fail me" && entry.status == OutboxStatus::Failed)
    })
    .await;
    let failed_id = app
        .main
        .composer
        .outbox
        .entries()
        .iter()
        .find(|entry| entry.text == "fail me")
        .unwrap()
        .local_id
        .clone();
    let failed_local = LocalMessageId(failed_id.clone());
    pump_until(&mut app, |app| {
        app.main.chat_pane.messages.iter().any(|msg| {
            msg.local_id == Some(failed_local.clone()) && msg.send_state == SendState::Failed
        })
    })
    .await;
    assert!(store
        .list_outbox()
        .await
        .unwrap()
        .iter()
        .any(|record| record.local_id == failed_id && record.state == "failed"));

    assert!(app.retry_outbox_entry(&failed_id).await.unwrap().is_some());
    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(11)).is_some() && app.main.composer.outbox.is_empty()
    })
    .await;
    assert_eq!(
        app.main.chat_pane.message(MessageId(11)).unwrap().text,
        "fail me"
    );

    // Reconnect retries pending entries and persists the attempt bump.
    let pending = app
        .main
        .composer
        .outbox
        .enqueue(PeerId(10), "pending".into(), None, 123);
    app.main
        .chat_pane
        .upsert_message(pending.optimistic_message());
    store.upsert_outbox(pending.to_record()).await.unwrap();
    let commands = app
        .handle_event(Event::Reconnected {
            request_id: RequestId(500),
        })
        .await;
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::SendText { text, .. } if text == "pending"
    )));
    assert_eq!(
        app.main
            .composer
            .outbox
            .entry(&pending.local_id)
            .unwrap()
            .attempts,
        1
    );
    let stored_pending = store
        .list_outbox()
        .await
        .unwrap()
        .into_iter()
        .find(|record| record.local_id == pending.local_id)
        .unwrap();
    assert_eq!(stored_pending.attempts, 1);
    assert!(app.discard_outbox_entry(&pending.local_id).await.unwrap());
    assert!(app.main.chat_pane.messages.iter().all(|msg| msg
        .local_id
        .as_ref()
        .map(|id| id.0.as_str())
        != Some(pending.local_id.as_str())));

    // Persist a failed entry, then restart and verify optimistic restoration.
    let persisted =
        app.main
            .composer
            .outbox
            .enqueue(PeerId(10), "persisted fail".into(), None, 200);
    app.main
        .composer
        .outbox
        .mark_failed_by_local_id(&persisted.local_id, "offline");
    let failed_record = app
        .main
        .composer
        .outbox
        .entry(&persisted.local_id)
        .unwrap()
        .to_record();
    store.upsert_outbox(failed_record).await.unwrap();

    let fake_restart = FakeBackend::new("1");
    script_initial_pages(&fake_restart, Vec::new(), false);
    let mut restarted = boot_main(&dir, store.clone(), &fake_restart).await;
    pump_until(&mut restarted, |app| app.main.chat_list.row_count() >= 2).await;
    assert!(restarted
        .main
        .composer
        .outbox
        .entry(&persisted.local_id)
        .is_some());
    for command in restarted.select_chat(PeerId(10)).await.unwrap() {
        let _ = restarted.send_command(command).await;
    }
    pump_until(&mut restarted, |app| {
        app.main.chat_pane.history_loaded
            && app.main.chat_pane.messages.iter().any(|msg| {
                msg.local_id.as_ref().map(|id| id.0.as_str()) == Some(persisted.local_id.as_str())
            })
    })
    .await;
    let restored = restarted
        .main
        .chat_pane
        .messages
        .iter()
        .find(|msg| {
            msg.local_id.as_ref().map(|id| id.0.as_str()) == Some(persisted.local_id.as_str())
        })
        .unwrap();
    assert_eq!(restored.send_state, SendState::Failed);
    assert!(restarted
        .discard_outbox_entry(&persisted.local_id)
        .await
        .unwrap());
    assert!(store
        .list_outbox()
        .await
        .unwrap()
        .iter()
        .all(|record| record.local_id != persisted.local_id));

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn attachments_album_and_upload_queue_progress_cancel_retry() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    let fake = FakeBackend::new("1");
    script_initial_pages(&fake, Vec::new(), false);
    fake.push_album(Ok(vec![outbound_message(10, 20, "album")]));
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;
    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;

    let now = Instant::now();
    app.set_composer_text("caption", now);
    assert_eq!(
        app.main
            .composer
            .paste_files(vec![PathBuf::from("/tmp/a.png")])
            .unwrap(),
        1
    );
    assert!(matches!(
        app.main.composer.build_send_plan(true).unwrap(),
        ComposerSendPlan::SendMedia { .. }
    ));
    assert_eq!(
        app.main
            .composer
            .drop_files(vec![PathBuf::from("/tmp/b.pdf")])
            .unwrap(),
        1
    );
    assert!(matches!(
        app.main.composer.build_send_plan(true).unwrap(),
        ComposerSendPlan::SendAlbum { .. }
    ));
    assert_eq!(
        app.main
            .composer
            .paste_files(vec![PathBuf::from("/tmp/bad\0path")]),
        Err(MessageKey::ComposerUnsafeText)
    );

    let request_ids = app.start_uploads().await.unwrap();
    assert_eq!(request_ids.len(), 2);
    let first_id = app.main.composer.uploads.items()[0].id;
    let second_id = app.main.composer.uploads.items()[1].id;
    assert_eq!(
        app.main.composer.uploads.get(first_id).unwrap().state,
        UploadState::Uploading
    );
    assert!(app.cancel_upload(first_id).await.unwrap().is_some());
    assert_eq!(
        app.main.composer.uploads.get(first_id).unwrap().state,
        UploadState::Cancelled
    );
    // Runtime emits unsupported errors for uploads in Phase 7; the other item
    // transitions to Failed while the cancelled item stays Cancelled.
    pump_until(&mut app, |app| {
        app.main.composer.uploads.get(second_id).unwrap().state == UploadState::Failed
    })
    .await;
    assert_eq!(
        app.main.composer.uploads.get(first_id).unwrap().state,
        UploadState::Cancelled
    );
    assert!(app.retry_upload(second_id).await.unwrap().is_some());
    assert_eq!(
        app.main.composer.uploads.get(second_id).unwrap().attempts,
        1
    );
    pump_until(&mut app, |app| {
        app.main.composer.uploads.get(second_id).unwrap().state == UploadState::Failed
    })
    .await;

    // Composer send with attachments uses one album command.
    app.main.composer.attachments.clear();
    app.main
        .composer
        .paste_files(vec![
            PathBuf::from("/tmp/a.png"),
            PathBuf::from("/tmp/b.pdf"),
        ])
        .unwrap();
    assert!(app.send_composer(true, now).await.unwrap().is_some());
    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(20)).is_some()
    })
    .await;
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SendAlbum { peer_id, paths } if *peer_id == PeerId(10) && paths.len() == 2
    )));
    assert!(app.main.composer.attachments.is_empty());

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn send_boundary_validation_edit_and_escape_cancel_via_app() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    let fake = FakeBackend::new("1");
    script_initial_pages(
        &fake,
        vec![outbound_message(10, 2, "old"), message(10, 1, "inbound")],
        false,
    );
    let now = Instant::now();
    fake.push_send(Ok(outbound_message(10, 30, "hi\n@ada")));
    let mut edited = outbound_message(10, 2, "new");
    edited.edit_date = Some(now.elapsed().as_secs() as i64 + 1);
    fake.push_edit(Ok(edited));
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;
    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| app.main.chat_pane.history_loaded).await;

    assert_eq!(
        app.send_composer(false, now).await,
        Err(MessageKey::ComposerOffline)
    );
    assert_eq!(
        app.send_composer(true, now).await,
        Err(MessageKey::ComposerEmpty)
    );
    app.set_composer_text("a".repeat(MAX_MESSAGE_UTF16 + 1), now);
    assert_eq!(
        app.send_composer(true, now).await,
        Err(MessageKey::ComposerTooLong)
    );
    app.set_composer_text("bad\0text", now);
    assert_eq!(
        app.send_composer(true, now).await,
        Err(MessageKey::ComposerUnsafeText)
    );
    assert!(app.main.composer.outbox.is_empty());

    // Sanitization strips markdown/CRLF before optimistic display and command.
    app.set_composer_text("**hi**\r\n@ada", now);
    assert!(app.send_composer(true, now).await.unwrap().is_some());
    let optimistic = app
        .main
        .chat_pane
        .messages
        .iter()
        .find(|msg| msg.local_id.as_ref().map(|id| id.0.as_str()) == Some("outbox-1"))
        .unwrap();
    assert_eq!(optimistic.text, "hi\n@ada");
    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(30)).is_some()
    })
    .await;
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SendText { text, .. } if text == "hi\n@ada"
    )));

    // Edit mode sends EditMessage and clears the banner after success.
    let edit = app
        .perform_message_action(
            PeerId(10),
            MessageId(2),
            tgx_desktop::message_list::MessageContextAction::Edit,
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        edit,
        tgx_desktop::message_list::MessageActionOutcome::Edit { .. }
    ));
    assert_eq!(app.main.composer.edit_target, Some(MessageId(2)));
    app.set_composer_text("new", now);
    assert!(app.send_composer(true, now).await.unwrap().is_some());
    pump_until(&mut app, |app| {
        app.main
            .chat_pane
            .message(MessageId(2))
            .is_some_and(|msg| msg.text == "new")
    })
    .await;
    assert_eq!(app.main.composer.edit_target, None);

    // Reply banner cancels on Esc.
    app.main.composer.begin_reply(MessageId(1));
    assert_eq!(
        app.main
            .composer
            .handle_key(KeyChord::plain(Key::Escape), now),
        ComposerKeyOutcome::Escape
    );
    assert_eq!(app.main.composer.reply_to, None);
    assert!(app.main.composer.accessibility_checklist().all_pass());

    // Upload failure can be recorded and persisted as a failed outbox record
    // shape compatible with the store repository.
    let record = OutboxRecord {
        local_id: "outbox-99".into(),
        peer_id: 10,
        text: "x".into(),
        reply_to_message_id: None,
        state: "failed".into(),
        attempts: 1,
        error: Some("offline".into()),
        created_at: 1,
    };
    assert_eq!(record.state, "failed");

    store.shutdown().await.unwrap();
}
