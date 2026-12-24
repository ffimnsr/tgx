mod support;

use support::recv_matching;
use tgx_core::api::{Command, Event};
use tgx_core::model::{AccountId, Message, MessageEntity, MessageId, PeerId, SendState};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

#[tokio::test]
async fn formatted_and_scheduled_messages_roundtrip_through_runtime() {
    let backend = FakeBackend::new(AccountId("1".into()));
    let peer = PeerId(42);
    let scheduled_msg = Message {
        id: MessageId(77),
        peer_id: peer,
        sender_id: None,
        date: 1_800_000_000,
        edit_date: None,
        text: "future note".into(),
        entities: vec![MessageEntity {
            kind: "bold".into(),
            offset: 0,
            length: 6,
            url: None,
            document_id: None,
        }],
        media: None,
        reply_to_message_id: None,
        grouped_id: None,
        forward_from: None,
        outbound: true,
        service: None,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Pending,
        local_id: None,
    };
    backend.push_scheduled(Ok(vec![scheduled_msg]));

    let handle = spawn_runtime(
        backend.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );

    handle
        .send(Command::SendFormattedText {
            peer_id: peer,
            text: "hello".into(),
            entities: vec![MessageEntity {
                kind: "spoiler".into(),
                offset: 0,
                length: 5,
                url: None,
                document_id: None,
            }],
            reply_to: None,
            schedule_date: Some(1_800_003_600),
        })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| {
        matches!(e, Event::ScheduledMessagesLoaded { .. })
    })
    .await;
    match ev {
        Event::ScheduledMessagesLoaded {
            peer_id, messages, ..
        } => {
            assert_eq!(peer_id, peer);
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].entities[0].kind, "spoiler");
        }
        other => panic!("unexpected event {other:?}"),
    }

    handle
        .send(Command::LoadScheduledMessages { peer_id: peer })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| {
        matches!(
            e,
            Event::ScheduledMessagesLoaded { messages, .. }
                if messages.first().is_some_and(|m| m.id == MessageId(77))
        )
    })
    .await;
    assert!(matches!(ev, Event::ScheduledMessagesLoaded { .. }));

    handle
        .send(Command::SendScheduledNow {
            peer_id: peer,
            message_ids: vec![MessageId(77)],
        })
        .await
        .unwrap();
    let ev = recv_matching(&handle, |e| {
        matches!(e, Event::ScheduledMessagesDeleted { .. })
    })
    .await;
    assert!(matches!(
        ev,
        Event::ScheduledMessagesDeleted {
            peer_id,
            message_ids,
            ..
        } if peer_id == peer && message_ids == vec![MessageId(77)]
    ));

    handle
        .send(Command::DeleteScheduledMessages {
            peer_id: peer,
            message_ids: vec![MessageId(9000)],
        })
        .await
        .unwrap();
    let _ = recv_matching(&handle, |e| {
        matches!(
            e,
            Event::ScheduledMessagesDeleted { message_ids, .. }
                if message_ids == &vec![MessageId(9000)]
        )
    })
    .await;

    let calls = backend.calls();
    assert!(calls.iter().any(|c| matches!(
        c,
        FakeCall::SendFormattedText {
            schedule_date: Some(1_800_003_600),
            ..
        }
    )));
    assert!(calls
        .iter()
        .any(|c| matches!(c, FakeCall::LoadScheduledMessages { peer_id } if *peer_id == peer)));
    assert!(calls
        .iter()
        .any(|c| matches!(c, FakeCall::SendScheduledNow { .. })));
    assert!(calls
        .iter()
        .any(|c| matches!(c, FakeCall::DeleteScheduledMessages { .. })));

    handle.shutdown().await.unwrap();
}
