mod support;

use support::recv_matching;
use tgx_core::api::{ApiError, Command, Event, RequestId};
use tgx_core::model::{
    AccountId, Media, MediaId, MediaKind, Message, MessageId, PeerId, SendState, SharedMediaCounts,
    SharedMediaFilter, SharedMediaPage,
};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

fn media_message(peer_id: PeerId, id: i32) -> Message {
    Message {
        id: MessageId(id),
        peer_id,
        sender_id: Some(peer_id),
        date: 1_700_000_000 + i64::from(id),
        edit_date: None,
        text: String::new(),
        entities: Vec::new(),
        media: Some(Media {
            id: MediaId(format!("media-{id}")),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(1024),
            file_name: None,
            width: Some(640),
            height: Some(480),
            duration: None,
            downloadable: true,
            waveform: None,
        }),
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

#[tokio::test]
async fn loads_and_reports_shared_media_count_failures() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );
    handle.barrier().await.unwrap();

    let counts = SharedMediaCounts::new(PeerId(10), 7, 2, 3, 5);
    fake.push_shared_media_counts(Ok(counts.clone()));
    handle
        .send(Command::LoadSharedMediaCounts {
            peer_id: PeerId(10),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::SharedMediaCountsLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::SharedMediaCountsLoaded { counts: got, .. } if got == counts
    ));
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::LoadSharedMediaCounts { peer_id } if *peer_id == PeerId(10)
    )));

    fake.push_shared_media_counts(Err(ApiError::Permission("hidden".into())));
    handle
        .send(Command::LoadSharedMediaCounts {
            peer_id: PeerId(20),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::SharedMediaCountsFailed { .. })
    })
    .await;
}

#[tokio::test]
async fn loads_shared_media_pages_and_reports_failures() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );
    handle.barrier().await.unwrap();

    let page = SharedMediaPage {
        messages: vec![media_message(PeerId(10), 9), media_message(PeerId(10), 8)],
        total: 42_000,
        next_offset_id: Some(MessageId(8)),
    };
    fake.push_shared_media(Ok(page.clone()));
    handle
        .send(Command::LoadSharedMedia {
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            offset_id: None,
            limit: 50,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::SharedMediaLoaded { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::SharedMediaLoaded {
            request_id: RequestId(1),
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            page: got,
        } if got == page
    ));
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::LoadSharedMedia {
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            offset_id: None,
            limit: 50,
        }
    )));

    fake.push_shared_media(Err(ApiError::Network("offline".into())));
    handle
        .send(Command::LoadSharedMedia {
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            offset_id: Some(MessageId(8)),
            limit: 50,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::SharedMediaFailed { .. })
    })
    .await;
    assert!(matches!(
        event,
        Event::SharedMediaFailed {
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            ..
        }
    ));
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::LoadSharedMedia {
            peer_id: PeerId(10),
            filter: SharedMediaFilter::Photos,
            offset_id: Some(MessageId(8)),
            limit: 50,
        }
    )));
}
