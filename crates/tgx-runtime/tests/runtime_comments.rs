mod support;

use support::{message, recv_matching};
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{AccountId, MessageComments, MessageId, PeerId};
use tgx_runtime::backend::CommentPage;
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};

#[tokio::test]
async fn load_comments_emits_discussion_page() {
    let fake = FakeBackend::new("1");
    let mut comment = message(20, 913, "first comment");
    comment.reply_to_message_id = Some(MessageId(912));
    let mut post = message(10, 2930, "post");
    post.comments = Some(MessageComments { count: 1 });
    fake.push_comments(Ok(CommentPage {
        discussion_peer_id: Some(PeerId(20)),
        discussion_root_id: Some(MessageId(912)),
        comments: vec![comment],
        total_count: Some(1),
        has_more: false,
    }));
    let handle = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );

    handle
        .send(Command::LoadComments {
            peer_id: PeerId(10),
            message_id: MessageId(2930),
            anchor: None,
            limit: 50,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::CommentsLoaded { .. })
    })
    .await;
    let Event::CommentsLoaded {
        peer_id,
        message_id,
        discussion_peer_id,
        discussion_root_id,
        comments,
        total_count,
        has_more,
        ..
    } = event
    else {
        panic!("expected CommentsLoaded");
    };
    assert_eq!(peer_id, PeerId(10));
    assert_eq!(message_id, MessageId(2930));
    assert_eq!(discussion_peer_id, Some(PeerId(20)));
    assert_eq!(discussion_root_id, Some(MessageId(912)));
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].id, MessageId(913));
    assert_eq!(total_count, Some(1));
    assert!(!has_more);
    assert!(fake
        .calls()
        .iter()
        .any(|call| matches!(call, tgx_runtime::FakeCall::LoadComments { .. })));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn load_comments_failure_emits_correlated_failed_event() {
    let fake = FakeBackend::new("1");
    fake.push_comments(Err(ApiError::Permission("not a member".into())));
    let handle = spawn_runtime(fake, None, RuntimeConfig::new(AccountId("1".into())));

    handle
        .send(Command::LoadComments {
            peer_id: PeerId(10),
            message_id: MessageId(2930),
            anchor: Some(MessageId(900)),
            limit: 25,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::CommentsFailed { .. })
    })
    .await;
    let Event::CommentsFailed {
        peer_id,
        message_id,
        error,
        ..
    } = event
    else {
        panic!("expected CommentsFailed");
    };
    assert_eq!(peer_id, PeerId(10));
    assert_eq!(message_id, MessageId(2930));
    assert!(matches!(error, ApiError::Permission(_)));
    handle.shutdown().await.unwrap();
}
