use tgx_core::api::{Command, Event, RequestId};
use tgx_core::model::{
    Dialog, Message, MessageComments, MessageId, Peer, PeerId, PeerKind, SendState,
};
use tgx_desktop::{comments_label, CommentsThreadState, MainState, COMMENTS_PAGE_LIMIT};

fn peer(id: i64, name: &str) -> Peer {
    Peer {
        id: PeerId(id),
        kind: PeerKind::Channel,
        username: None,
        display_name: name.to_string(),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    }
}

fn dialog(peer_id: i64, last_message_id: i32) -> Dialog {
    Dialog {
        peer_id: PeerId(peer_id),
        folder_id: None,
        pinned: false,
        unread_count: 0,
        read_inbox_max_id: last_message_id,
        read_outbox_max_id: 0,
        last_message_id: Some(MessageId(last_message_id)),
        last_message_date: Some(1_700_000_000),
        mute_until: None,
        sort_key: 1_700_000_000,
    }
}

fn message(peer_id: i64, id: i32, text: &str) -> Message {
    Message {
        id: MessageId(id),
        peer_id: PeerId(peer_id),
        sender_id: Some(PeerId(peer_id)),
        date: 1_700_000_000 + i64::from(id),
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

#[test]
fn main_state_opens_and_closes_comments_thread() {
    let mut state = MainState::new(1400);
    state
        .chat_list
        .apply_dialogs(vec![dialog(10, 2930)], vec![peer(10, "Channel")]);
    state.open_chat(PeerId(10));
    let mut post = message(10, 2930, "post");
    post.comments = Some(MessageComments { count: 1 });
    state.apply_cached_history(PeerId(10), vec![post]);

    let open = state.open_comments(MessageId(2930)).expect("load command");
    assert_eq!(
        open,
        Command::LoadComments {
            peer_id: PeerId(10),
            message_id: MessageId(2930),
            anchor: None,
            limit: COMMENTS_PAGE_LIMIT,
        }
    );
    assert!(state.comments.is_some());

    let mut comment = message(20, 913, "hello");
    comment.reply_to_message_id = Some(MessageId(912));
    let _ = state.apply_event(&Event::CommentsLoaded {
        request_id: RequestId(3),
        peer_id: PeerId(10),
        message_id: MessageId(2930),
        discussion_peer_id: Some(PeerId(20)),
        discussion_root_id: Some(MessageId(912)),
        comments: vec![comment],
        total_count: Some(1),
        has_more: false,
    });
    let thread = state.comments.as_ref().expect("comments open");
    assert!(thread.loaded);
    assert!(!thread.loading);
    assert_eq!(thread.discussion_peer_id, Some(PeerId(20)));
    assert_eq!(thread.discussion_root_id, Some(MessageId(912)));
    assert_eq!(state.active_message_peer(MessageId(913)), Some(PeerId(20)));
    assert_eq!(
        state
            .active_message(MessageId(913))
            .map(|message| message.text.as_str()),
        Some("hello")
    );
    assert!(state
        .comment_items()
        .iter()
        .any(|item| item.message_ids().contains(&MessageId(913))));

    state.close_comments();
    assert!(state.comments.is_none());
    assert_eq!(state.active_message_peer(MessageId(2930)), Some(PeerId(10)));

    let mut state = MainState::new(1400);
    state
        .chat_list
        .apply_dialogs(vec![dialog(10, 2930)], vec![peer(10, "Channel")]);
    state.open_chat(PeerId(10));
    let mut post = message(10, 2930, "post");
    post.comments = Some(MessageComments { count: 2 });
    state.apply_cached_history(PeerId(10), vec![post]);
    let _ = state.open_comments(MessageId(2930));
    let _ = state.apply_event(&Event::CommentsFailed {
        request_id: RequestId(4),
        peer_id: PeerId(10),
        message_id: MessageId(2930),
        error: tgx_core::api::ApiError::Permission("not a member".into()),
    });
    let thread = state.comments.as_ref().expect("comments open");
    assert!(thread.failed);
    assert_eq!(
        state.retry_comments(),
        Some(Command::LoadComments {
            peer_id: PeerId(10),
            message_id: MessageId(2930),
            anchor: None,
            limit: COMMENTS_PAGE_LIMIT,
        })
    );
}

#[test]
fn comments_thread_ignores_unrelated_messages() {
    use tgx_desktop::comments::CommentsThreadState;
    let mut thread = CommentsThreadState::new(PeerId(10), MessageId(2930), 1, None);
    thread.apply_loaded(Some(PeerId(20)), Some(MessageId(912)), &[], Some(1), false);
    let unrelated = message(20, 999, "other thread");
    thread.apply_event(&Event::MessageUpserted { message: unrelated });
    assert!(thread.list.messages.is_empty());

    let mut comment = message(20, 913, "reply to post");
    comment.reply_to_message_id = Some(MessageId(912));
    thread.apply_event(&Event::MessageUpserted { message: comment });
    assert_eq!(thread.list.messages.len(), 1);
    assert_eq!(thread.total_count, 1);
    assert_eq!(comments_label(thread.total_count), "1 comment");
}

#[test]
fn comments_state_paginates_older_comments() {
    let mut thread = CommentsThreadState::new(PeerId(10), MessageId(2930), 3, None);
    thread.apply_loaded(
        Some(PeerId(20)),
        Some(MessageId(912)),
        &[message(20, 2, "newer")],
        Some(2),
        true,
    );
    let older = thread.older_command().expect("older command");
    assert_eq!(
        older,
        Command::LoadComments {
            peer_id: PeerId(10),
            message_id: MessageId(2930),
            anchor: Some(MessageId(2)),
            limit: COMMENTS_PAGE_LIMIT,
        }
    );
}
