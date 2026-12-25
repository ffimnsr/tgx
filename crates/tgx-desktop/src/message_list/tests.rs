use super::*;
use std::time::{Duration, Instant};
use tgx_core::api::{ApiError, ConnectionState, RequestId};
use tgx_core::model::{Media, MediaId, MediaKind, Peer, PeerKind};

fn message(id: i32, date: i64, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(10),
        sender_id: Some(PeerId(20)),
        date,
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

fn local_pending(local_id: &str, text: &str) -> Message {
    Message {
        id: MessageId(0),
        peer_id: PeerId(10),
        sender_id: None,
        date: 1000,
        edit_date: None,
        text: text.to_string(),
        entities: Vec::new(),
        media: None,
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: true,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Pending,
        local_id: Some(LocalMessageId(local_id.into())),
    }
}

fn media() -> Media {
    Media {
        id: MediaId("m1".into()),
        kind: MediaKind::Photo,
        mime_type: Some("image/jpeg".into()),
        size: Some(1000),
        file_name: Some("photo.jpg".into()),
        width: Some(64),
        height: Some(64),
        duration: None,
        downloadable: true,
        waveform: None,
    }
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

fn chat_list() -> ChatListState {
    let mut list = ChatListState::new();
    list.apply_dialogs(
        vec![tgx_core::model::Dialog {
            peer_id: PeerId(10),
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: None,
            last_message_date: None,
            mute_until: None,
            sort_key: 0,
        }],
        vec![peer(10, "Ada"), peer(20, "Grace")],
    );
    list
}

#[test]
fn reducer_dedupes_orders_edits_deletes_and_reconciles_pending() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    assert!(state.loading_history);
    assert!(state.upsert_message(message(2, 20, "second")));
    assert!(state.upsert_message(message(1, 10, "first")));
    assert!(state.upsert_message(message(3, 30, "third")));
    assert_eq!(
        state.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![MessageId(1), MessageId(2), MessageId(3)]
    );
    // Exact duplicate is ignored.
    assert!(!state.upsert_message(message(2, 20, "second")));
    // Edit replaces in place.
    let mut edited = message(2, 20, "second edited");
    edited.edit_date = Some(25);
    assert!(state.upsert_message(edited));
    assert_eq!(state.messages.len(), 3);
    assert_eq!(state.message(MessageId(2)).unwrap().text, "second edited");

    // Optimistic local message inserts at the end and failure is tracked.
    let pending = local_pending("local-1", "pending");
    assert!(state.upsert_message(pending));
    assert_eq!(state.messages.len(), 4);
    assert!(state
        .apply_event(&Event::MessageSendFailed {
            local_id: LocalMessageId("local-1".into()),
            error: ApiError::Network("offline".into()),
        })
        .is_empty());
    assert_eq!(
        state.message(MessageId(0)).unwrap().send_state,
        SendState::Failed
    );
    assert_eq!(
        state
            .send_errors
            .get(&LocalMessageId("local-1".into()))
            .map(String::as_str),
        Some("offline")
    );

    // Ack removes the local placeholder and inserts the server message once.
    let mut acked = message(4, 40, "pending");
    acked.local_id = Some(LocalMessageId("local-1".into()));
    acked.send_state = SendState::Sent;
    state.apply_event(&Event::MessageSendAcked {
        local_id: LocalMessageId("local-1".into()),
        message: acked.clone(),
    });
    assert_eq!(state.messages.len(), 4);
    assert!(state.messages.iter().all(|m| m.id != MessageId(0)));
    assert_eq!(state.message(MessageId(4)).unwrap().text, "pending");
    assert!(state.send_errors.is_empty());

    // Delete removes from messages, selection, and media.
    state.selection.select(MessageId(4));
    state.apply_event(&Event::MessageDeleted {
        peer_id: PeerId(10),
        message_id: MessageId(4),
    });
    assert!(state.message(MessageId(4)).is_none());
    assert_eq!(state.messages.len(), 3);
    assert!(!state.selection.is_selected(MessageId(4)));
}

#[test]
fn history_pagination_preserves_anchor_and_handles_overlap_empty_and_gap() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.set_viewport_height(300.0);
    let initial: Vec<Message> = (50..=59)
        .map(|id| message(id, i64::from(id), "m"))
        .collect();
    let outcome = state.apply_history_page_has_more(PeerId(10), initial, true);
    assert!(!outcome.ignored);
    assert_eq!(outcome.direction, HistoryDirection::Older);
    assert_eq!(outcome.added, 10);
    assert_eq!(state.messages.len(), 10);
    assert!(state.has_more_older);
    assert!(state.history_loaded);
    assert!(!state.loading_history);

    // Scroll to a middle message and remember its viewport anchor.
    state.set_viewport_height(200.0);
    state.scroll.scroll_to_index(5);
    let before = state.scroll.anchor();
    assert_eq!(before.index, 5);
    state.begin_history_page(HistoryDirection::Older);
    let mut older: Vec<Message> = (40..=49)
        .map(|id| message(id, i64::from(id), "m"))
        .collect();
    older.push(message(50, 50, "m"));
    let outcome = state.apply_history_page_has_more(PeerId(10), older, false);
    assert_eq!(outcome.added, 10);
    assert_eq!(outcome.prepended, 10);
    assert_eq!(state.messages.len(), 20);
    assert!(!state.has_more_older);
    let after = state.scroll.anchor();
    assert_eq!(after.index, before.index + 10);
    assert!((after.offset - before.offset).abs() < 0.01);
    // Overlap message was deduped.
    assert_eq!(
        state
            .messages
            .iter()
            .filter(|m| m.id == MessageId(50))
            .count(),
        1
    );

    // Newer page appends and clears loading indicator.
    state.has_more_newer = true;
    state.begin_history_page(HistoryDirection::Newer);
    let newer = vec![message(60, 60, "new")];
    let outcome = state.apply_history_page_has_more(PeerId(10), newer, true);
    assert_eq!(outcome.direction, HistoryDirection::Newer);
    assert_eq!(outcome.added, 1);
    assert_eq!(state.messages.len(), 21);
    assert!(state.has_more_newer);
    assert!(!state.loading_newer);

    // Empty older page clears has_more and loading.
    state.has_more_older = true;
    state.begin_history_page(HistoryDirection::Older);
    let outcome = state.apply_history_page_has_more(PeerId(10), Vec::new(), false);
    assert_eq!(outcome.added, 0);
    assert!(!state.has_more_older);
    assert!(!state.loading_older);

    // Gap detection emits a reconciliation command and clears on page.
    let commands = state.apply_event(&Event::HistoryGapDetected {
        request_id: RequestId(1),
        peer_id: PeerId(10),
    });
    assert!(state.gap_detected);
    assert_eq!(
        commands,
        vec![Command::LoadHistory {
            peer_id: PeerId(10),
            anchor: None,
            limit: DEFAULT_HISTORY_LIMIT,
            direction: HistoryDirection::Older,
        }]
    );
    state.apply_history_page_has_more(PeerId(10), vec![message(61, 61, "gap")], false);
    assert!(!state.gap_detected);
    assert!(state.messages.iter().any(|m| m.id == MessageId(61)));

    // Wrong peer pages are ignored.
    let ignored = state.apply_history_page_has_more(PeerId(99), vec![message(99, 99, "x")], true);
    assert!(ignored.ignored);
}

#[test]
fn actions_route_edit_delete_reply_forward_and_download() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    let mut outbound = message(5, 100, "hello");
    outbound.outbound = true;
    let mut inbound = message(6, 110, "incoming");
    inbound.media = Some(media());
    state.upsert_message(outbound);
    state.upsert_message(inbound);
    state.apply_history_page_has_more(PeerId(10), Vec::new(), false);

    assert_eq!(
        state.perform_action(PeerId(10), MessageId(5), MessageContextAction::Copy, None),
        MessageActionOutcome::Copy("hello".into())
    );
    assert_eq!(
        state.perform_action(PeerId(10), MessageId(5), MessageContextAction::Reply, None),
        MessageActionOutcome::Reply {
            message_id: MessageId(5)
        }
    );
    assert_eq!(state.reply_target, Some(MessageId(5)));
    assert_eq!(
        state.perform_action(PeerId(10), MessageId(5), MessageContextAction::Edit, None),
        MessageActionOutcome::Edit {
            message_id: MessageId(5),
            text: "hello".into()
        }
    );
    assert_eq!(state.edit_target, Some(MessageId(5)));
    assert!(matches!(
        state.perform_action(PeerId(10), MessageId(6), MessageContextAction::Edit, None),
        MessageActionOutcome::Disabled(_)
    ));

    assert_eq!(
        state.perform_action(
            PeerId(10),
            MessageId(5),
            MessageContextAction::Forward,
            None
        ),
        MessageActionOutcome::NeedsForwardTarget(vec![MessageId(5)])
    );
    assert_eq!(
        state.perform_action(
            PeerId(10),
            MessageId(5),
            MessageContextAction::Forward,
            Some(PeerId(20))
        ),
        MessageActionOutcome::Command(Command::ForwardMessages {
            from_peer: PeerId(10),
            to_peer: PeerId(20),
            message_ids: vec![MessageId(5)],
        })
    );

    let confirmation =
        state.perform_action(PeerId(10), MessageId(5), MessageContextAction::Delete, None);
    assert!(matches!(
        confirmation,
        MessageActionOutcome::Confirmation {
            action: MessageContextAction::Delete,
            ..
        }
    ));
    assert!(state.pending_delete.is_some());
    assert_eq!(
        state.confirm_pending_delete(),
        Some(Command::DeleteMessages {
            peer_id: PeerId(10),
            message_ids: vec![MessageId(5)],
        })
    );
    assert!(state.confirm_pending_delete().is_none());
    state.perform_action(PeerId(10), MessageId(5), MessageContextAction::Delete, None);
    state.cancel_pending_delete();
    assert!(state.pending_delete.is_none());

    assert_eq!(
        state.perform_action(
            PeerId(10),
            MessageId(6),
            MessageContextAction::Download,
            None
        ),
        MessageActionOutcome::Command(Command::DownloadMedia {
            peer_id: PeerId(10),
            message_id: MessageId(6),
        })
    );
    assert!(matches!(
        state.perform_action(PeerId(10), MessageId(999), MessageContextAction::Copy, None),
        MessageActionOutcome::Error(MessageKey::MainMessageNotFound)
    ));
}

#[test]
fn media_events_drive_placeholder_progress_and_finish() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    let mut msg = message(1, 100, "");
    msg.media = Some(media());
    state.upsert_message(msg);
    state.apply_history_page_has_more(PeerId(10), Vec::new(), false);
    let state_before = state.media.get(MessageId(1)).unwrap().clone();
    assert_eq!(state_before.phase, MediaPhase::Placeholder);
    let request_id = RequestId(9);
    state.note_download_request(request_id, MessageId(1));
    assert!(state.media.get(MessageId(1)).unwrap().is_downloading());
    state.apply_event(&Event::DownloadProgress {
        request_id,
        peer_id: PeerId(10),
        message_id: MessageId(1),
        downloaded: 500,
        total: Some(1000),
    });
    assert_eq!(state.media.get(MessageId(1)).unwrap().progress(), Some(0.5));
    state.apply_event(&Event::DownloadFinished {
        request_id,
        path: Some("cache/photo.jpg".into()),
    });
    let done = state.media.get(MessageId(1)).unwrap();
    assert_eq!(
        done.phase,
        MediaPhase::Downloaded {
            path: "cache/photo.jpg".into()
        }
    );
    assert!(done.can_save());

    state.apply_event(&Event::ThumbnailReady {
        request_id: RequestId(10),
        peer_id: PeerId(99),
        message_id: MessageId(1),
        path: "wrong-peer.jpg".into(),
    });
    assert_eq!(
        state.media.get(MessageId(1)).unwrap().thumbnail_path(),
        None
    );
    state.apply_event(&Event::ThumbnailReady {
        request_id: RequestId(10),
        peer_id: PeerId(10),
        message_id: MessageId(1),
        path: "thumb.jpg".into(),
    });
    // Thumbnail does not overwrite a finished download.
    let done = state.media.get(MessageId(1)).unwrap();
    assert!(matches!(done.phase, MediaPhase::Downloaded { .. }));
    assert_eq!(done.thumbnail_path(), Some("thumb.jpg"));
}

#[test]
fn media_updates_queue_targeted_patches_without_structural_revision() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    let mut msg = message(1, 100, "");
    msg.media = Some(media());
    state.upsert_message(msg);
    state.apply_history_page_has_more(PeerId(10), Vec::new(), false);
    let _ = state.take_media_updates();
    let render = state.render_revision();
    let non_append = state.non_append_revision();

    state.apply_event(&Event::ThumbnailReady {
        request_id: RequestId(11),
        peer_id: PeerId(10),
        message_id: MessageId(1),
        path: "thumb.jpg".into(),
    });
    assert_eq!(state.render_revision(), render);
    assert_eq!(state.non_append_revision(), non_append);
    assert_eq!(state.take_media_updates(), vec![MessageId(1)]);
    assert!(state.take_media_updates().is_empty());

    let request_id = RequestId(12);
    state.note_download_request(request_id, MessageId(1));
    assert_eq!(state.take_media_updates(), vec![MessageId(1)]);
    state.apply_event(&Event::DownloadProgress {
        request_id,
        peer_id: PeerId(10),
        message_id: MessageId(1),
        downloaded: 100,
        total: Some(1000),
    });
    assert_eq!(state.take_media_updates(), vec![MessageId(1)]);
    state.apply_event(&Event::DownloadFinished {
        request_id,
        path: Some("cache/photo.jpg".into()),
    });
    assert_eq!(state.take_media_updates(), vec![MessageId(1)]);
    assert_eq!(state.render_revision(), render);
    assert_eq!(state.non_append_revision(), non_append);
}

#[test]
fn read_receipts_are_bounded_and_track_visible_messages() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.set_viewport_height(64.0);
    let messages: Vec<Message> = (1..=10).map(|id| message(id, i64::from(id), "m")).collect();
    state.apply_history_page_has_more(PeerId(10), messages, false);
    state.scroll.scroll_to_top();
    state.at_bottom = false;
    let t0 = Instant::now();
    assert!(state.update_visible_read(t0));
    assert!(!state.update_visible_read(t0));
    let due = t0 + READ_RECEIPT_DEBOUNCE;
    assert_eq!(
        state.tick_read(due),
        Some(Command::MarkRead {
            peer_id: PeerId(10),
            up_to_message_id: MessageId(5),
        })
    );
    assert_eq!(state.tick_read(due + READ_RECEIPT_DEBOUNCE), None);
    state.scroll.scroll_to_bottom();
    assert!(state.update_visible_read(due + Duration::from_millis(1)));
    assert_eq!(
        state.tick_read(due + READ_RECEIPT_DEBOUNCE + Duration::from_millis(1)),
        Some(Command::MarkRead {
            peer_id: PeerId(10),
            up_to_message_id: MessageId(10),
        })
    );
}

#[test]
fn unread_divider_jump_and_keyboard_accessibility() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.set_viewport_height(128.0);
    let messages: Vec<Message> = (1..=6).map(|id| message(id, i64::from(id), "m")).collect();
    state.apply_history_page_has_more(PeerId(10), messages, false);
    state.set_unread_count(2);
    assert_eq!(state.unread_divider, Some(MessageId(5)));
    assert_eq!(state.unread_divider_index(), Some(4));
    state.scroll.scroll_to_top();
    state.at_bottom = false;
    assert_eq!(state.jump_to_unread(), Some(MessageId(5)));
    assert_eq!(state.jump_target, Some(MessageId(5)));
    assert!(state.jump_to_message(MessageId(6)));
    assert!(!state.jump_to_message(MessageId(99)));
    assert_eq!(state.jump_to_bottom(), Some(MessageId(6)));
    assert!(state.at_bottom);
    assert!(state.unread_divider.is_none());

    let checklist = state.accessibility_checklist();
    assert!(checklist.all_pass());
    assert!(matches!(
        state.handle_history_key(HistoryKey::Copy),
        HistoryKeyOutcome::Copy(_)
    ));
    assert!(matches!(
        state.handle_history_key(HistoryKey::ContextMenu),
        HistoryKeyOutcome::ContextMenu(_)
    ));
    assert!(matches!(
        state.handle_history_key(HistoryKey::ToggleSelection),
        HistoryKeyOutcome::SelectionToggled(_)
    ));
    assert_eq!(
        state.handle_history_key(HistoryKey::Escape),
        HistoryKeyOutcome::SelectionCleared
    );
    assert_eq!(
        state.handle_history_key(HistoryKey::PageUp),
        HistoryKeyOutcome::Scrolled
    );
}

#[test]
fn items_build_from_state_with_selection_copy_and_media() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    let mut msg = message(1, 100, "hello");
    msg.media = Some(media());
    state.upsert_message(msg);
    state.upsert_message(message(2, 200, "world"));
    state.apply_history_page_has_more(PeerId(10), Vec::new(), false);
    let items = state.items(&chat_list());
    assert!(items.len() >= 3);
    assert!(items
        .iter()
        .any(|item| matches!(item, MessageListItem::DateSeparator { .. })));
    state.selection.select(MessageId(1));
    state.selection.select(MessageId(2));
    assert_eq!(state.selected_copy_text(), "hello\nworld");
}

#[test]
fn ten_thousand_message_performance_fixture_is_bounded() {
    let peers = chat_list();
    let messages: Vec<Message> = (1..=10_000)
        .map(|id| message(id, 1_700_000_000 + i64::from(id), "message body"))
        .collect();
    let fixture = super::perf::measure_fixture(&messages, &peers, 720.0);
    assert_eq!(fixture.message_count, super::perf::PERF_MESSAGE_COUNT);
    assert!(
        fixture.visible_items <= 24,
        "visible window must stay bounded"
    );
    assert!(
        fixture.estimated_bytes < 64 * 1024 * 1024,
        "10k fixture memory estimate must stay bounded"
    );
    let _ = fixture.build_duration;
}

#[test]
fn tail_appends_update_incrementally_without_full_derives() {
    let peers = chat_list();
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.apply_history_page_has_more(PeerId(10), vec![message(1, 100, "one")], true);
    let mut items = state.items(&peers);
    let mut applied = state.messages.len();
    let non_append = state.non_append_revision();

    let mut expected_messages = vec![message(1, 100, "one")];
    for id in 2..=200 {
        let next = message(id, 100 + i64::from(id), &format!("live {id}"));
        expected_messages.push(next.clone());
        let before = state.render_revision();
        assert!(state.upsert_message(next));
        assert!(state.render_revision() > before);
        assert_eq!(state.non_append_revision(), non_append);
        assert!(append_items(&mut items, &state, &peers, applied));
        applied = state.messages.len();
    }
    assert_eq!(state.messages, expected_messages);
    assert_eq!(items, state.items(&peers));
    assert!(state.accessibility_checklist().all_pass());

    // Edits still invalidate the structural path.
    let before_structural = state.non_append_revision();
    let mut edited = message(200, 300, "edited");
    edited.edit_date = Some(301);
    assert!(state.upsert_message(edited));
    assert!(state.non_append_revision() > before_structural);
}

#[test]
fn connection_event_is_ignored_without_panicking() {
    let mut state = MessageListState::new();
    let commands = state.apply_event(&Event::ConnectionChanged {
        state: ConnectionState::Connected,
    });
    assert!(commands.is_empty());
}

#[test]
fn reaction_update_patches_cached_message_and_invalidates_layout() {
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.apply_history_page(PeerId(10), vec![message(1, 100, "hello")]);
    let before = state.non_append_revision();
    let reactions = vec![tgx_core::model::MessageReaction {
        reaction: tgx_core::model::ReactionKind::Emoji {
            emoticon: "👍".into(),
        },
        count: 3,
        chosen: true,
    }];
    state.apply_event(&Event::MessageReactionsUpdated {
        peer_id: PeerId(10),
        message_id: MessageId(1),
        reactions: reactions.clone(),
    });
    assert!(state.non_append_revision() > before);
    assert_eq!(state.message(MessageId(1)).unwrap().reactions, reactions);
}

#[test]
fn cached_record_conversion_preserves_group_and_service_metadata() {
    let message = crate::main_shell::message_from_record(
        tgx_store::messages::MessageRecord {
            peer_id: 10,
            message_id: 9,
            sender_id: Some(20),
            date: 100,
            edited_at: None,
            text: "caption".into(),
            service: Some("pinned".into()),
            grouped_id: Some(42),
            entities_json: "[]".into(),
            media_json: None,
            reply_to_message_id: None,
            forward_json: None,
            dedupe_key: None,
            outbound: false,
            deleted: false,
        },
        Some(PeerId(1)),
    );
    assert_eq!(message.id, MessageId(9));
    assert_eq!(message.grouped_id, Some(42));
    assert_eq!(message.service.as_deref(), Some("pinned"));
}

#[test]
fn web_page_link_preview_media_is_stripped_from_history_state() {
    let mut link_media = media();
    link_media.kind = MediaKind::Link;

    let mut cached = message(1, 1000, "https://t.me/avzzbv/143221");
    cached.media = Some(link_media.clone());
    let mut state = MessageListState::new();
    state.select(PeerId(10));
    state.apply_cached(PeerId(10), vec![cached]);
    assert!(state.message(MessageId(1)).unwrap().media.is_none());

    let mut incoming = message(2, 1001, "https://example.com");
    incoming.media = Some(link_media.clone());
    state.upsert_message(incoming);
    assert!(state.message(MessageId(2)).unwrap().media.is_none());
    assert!(state.media.get(MessageId(2)).is_none());

    let mut raw = message(3, 1002, "link");
    raw.media = Some(link_media);
    let menu = context_menu(&raw);
    assert!(!menu
        .enabled_actions()
        .contains(&MessageContextAction::Download));
}
