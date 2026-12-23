mod common;

use std::time::Instant;

use common::*;
use tempfile::TempDir;
use tgx_core::api::{Command, Event, HistoryDirection, RequestId};
use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::message_list::{
    ChatStatus, HistoryKey, HistoryKeyOutcome, MessageActionOutcome, MessageContextAction,
    MessageListItem, READ_RECEIPT_DEBOUNCE,
};
use tgx_runtime::{FakeBackend, FakeCall, HistoryPage};
use tgx_store::messages::NewMessage;

#[tokio::test]
async fn history_loads_cached_then_live_updates_header_and_media_events() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    store
        .upsert_message(NewMessage {
            peer_id: 10,
            message_id: 1,
            sender_id: Some(10),
            date: 1_700_000_001,
            edited_at: None,
            text: "cached".into(),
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
    script_initial_pages(
        &fake,
        vec![
            message(10, 1, "cached"),
            message(10, 2, "live"),
            photo_message(10, 3),
        ],
        true,
    );
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;

    let commands = app.select_chat(PeerId(10)).await.unwrap();
    assert!(commands
        .iter()
        .any(|command| matches!(command, Command::LoadHistory { .. })));
    for command in commands {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| {
        app.main.chat_pane.history_loaded && app.main.chat_pane.messages.len() >= 3
    })
    .await;

    assert_eq!(app.main.header.title, "Alice");
    assert_eq!(app.main.composer.peer_id, Some(PeerId(10)));
    assert_eq!(
        app.main
            .chat_pane
            .messages
            .iter()
            .map(|message| message.id)
            .collect::<Vec<_>>(),
        vec![MessageId(1), MessageId(2), MessageId(3)]
    );
    assert!(app.main.chat_pane.has_more_older);

    // Presence and typing update the chat header.
    push_typing(&fake, 10, true);
    pump_until(&mut app, |app| {
        app.main.header.status() == ChatStatus::Typing
    })
    .await;
    push_typing(&fake, 10, false);
    pump_until(&mut app, |app| {
        app.main.header.status() != ChatStatus::Typing
    })
    .await;

    // Media download events update placeholder/progress/save state.
    let request_id = RequestId(77);
    app.main
        .chat_pane
        .note_download_request(request_id, MessageId(3));
    let _ = app
        .handle_event(Event::DownloadProgress {
            request_id,
            peer_id: PeerId(10),
            message_id: MessageId(3),
            downloaded: 500,
            total: Some(1000),
        })
        .await;
    assert_eq!(
        app.main
            .chat_pane
            .media
            .get(MessageId(3))
            .unwrap()
            .progress(),
        Some(0.5)
    );
    let _ = app
        .handle_event(Event::DownloadFinished {
            request_id,
            path: Some("/tmp/photo.jpg".into()),
        })
        .await;
    assert!(app
        .main
        .chat_pane
        .media
        .get(MessageId(3))
        .unwrap()
        .can_save());
    let items = app.main.message_items();
    assert!(items.iter().any(|item| matches!(
        item,
        MessageListItem::Message(bubble) if bubble.has_media()
    )));
    assert!(items
        .iter()
        .any(|item| matches!(item, MessageListItem::DateSeparator { .. })));

    // Visible messages schedule a bounded debounced mark-read.
    app.set_message_viewport(64.0);
    app.main.chat_pane.scroll.scroll_to_top();
    app.main.chat_pane.at_bottom = false;
    let t0 = Instant::now();
    assert!(app.poll_read_receipts(t0).await.unwrap().is_none());
    assert!(app
        .poll_read_receipts(t0 + READ_RECEIPT_DEBOUNCE)
        .await
        .unwrap()
        .is_some());

    // Context-menu delete requires confirmation before the runtime command.
    fake.push_delete(Ok(()));
    assert!(app.open_message_context_menu(MessageId(2)));
    let outcome = app
        .perform_message_action(PeerId(10), MessageId(2), MessageContextAction::Delete, None)
        .await
        .unwrap();
    assert!(matches!(outcome, MessageActionOutcome::Confirmation { .. }));
    assert!(app.main.chat_pane.pending_delete.is_some());
    let _ = app.confirm_delete().await.unwrap();
    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(2)).is_none()
    })
    .await;

    // Reply routes to the composer banner; header toggles and jumps work.
    let reply = app
        .perform_message_action(PeerId(10), MessageId(1), MessageContextAction::Reply, None)
        .await
        .unwrap();
    assert!(matches!(reply, MessageActionOutcome::Reply { .. }));
    assert_eq!(app.main.composer.reply_to, Some(MessageId(1)));
    assert!(app.toggle_header_search());
    assert!(app.toggle_header_menu());
    assert!(app.jump_to_message(MessageId(1)));
    assert_eq!(app.jump_to_bottom(), Some(MessageId(3)));
    assert!(app.jump_to_message(MessageId(1)));
    assert_eq!(
        app.handle_history_key(HistoryKey::Copy),
        HistoryKeyOutcome::Copy("cached".into())
    );
    assert!(app.main.chat_pane.accessibility_checklist().all_pass());

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn history_pagination_and_gap_recovery_commands_flow_through_app() {
    let dir = TempDir::new().unwrap();
    let store = store_with_account(&dir, account(1, true)).await;
    seed_chat_store(&store).await;
    let fake = FakeBackend::new("1");
    script_initial_pages(
        &fake,
        vec![message(10, 5, "five"), message(10, 6, "six")],
        true,
    );
    fake.push_history(Ok(HistoryPage {
        messages: vec![message(10, 3, "three"), message(10, 4, "four")],
        has_more: false,
    }));
    fake.push_history(Ok(HistoryPage {
        messages: vec![message(10, 8, "eight")],
        has_more: false,
    }));
    let mut app = boot_main(&dir, store.clone(), &fake).await;
    pump_until(&mut app, |app| app.main.chat_list.row_count() >= 2).await;
    for command in app.select_chat(PeerId(10)).await.unwrap() {
        let _ = app.send_command(command).await;
    }
    pump_until(&mut app, |app| {
        app.main.chat_pane.history_loaded && app.main.chat_pane.messages.len() == 2
    })
    .await;

    let older = app.load_older_history().await.unwrap();
    assert!(older.is_some());
    pump_until(&mut app, |app| app.main.chat_pane.messages.len() == 4).await;
    assert_eq!(
        app.main
            .chat_pane
            .messages
            .iter()
            .map(|message| message.id)
            .collect::<Vec<_>>(),
        vec![MessageId(3), MessageId(4), MessageId(5), MessageId(6)]
    );
    assert!(!app.main.chat_pane.has_more_older);
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::LoadHistory {
            peer_id,
            anchor: Some(anchor),
            direction: HistoryDirection::Older,
            ..
        } if *peer_id == PeerId(10) && *anchor == MessageId(5)
    )));

    // Gap detection emits a reconciliation command and clears on a page.
    let commands = app
        .handle_event(Event::HistoryGapDetected {
            request_id: RequestId(99),
            peer_id: PeerId(10),
        })
        .await;
    assert!(commands.iter().any(|command| matches!(
        command,
        Command::LoadHistory {
            anchor: None,
            direction: HistoryDirection::Older,
            ..
        }
    )));
    assert!(app.main.chat_pane.gap_detected);
    let _ = app
        .handle_event(Event::HistoryPageLoaded {
            request_id: RequestId(100),
            peer_id: PeerId(10),
            messages: vec![message(10, 7, "gap")],
            has_more: false,
        })
        .await;
    assert!(!app.main.chat_pane.gap_detected);
    assert!(app.main.chat_pane.message(MessageId(7)).is_some());

    app.main.chat_pane.has_more_newer = true;
    let newer = app.load_newer_history().await.unwrap();
    assert!(newer.is_some());
    pump_until(&mut app, |app| {
        app.main.chat_pane.message(MessageId(8)).is_some()
    })
    .await;
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::LoadHistory {
            direction: HistoryDirection::Newer,
            ..
        }
    )));

    store.shutdown().await.unwrap();
}
