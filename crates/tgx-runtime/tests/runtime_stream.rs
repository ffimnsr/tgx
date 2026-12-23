mod support;

use support::recv_matching;
use tgx_core::api::raw_tl_stream::StreamChunk;
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{AccountId, MessageId, PeerId};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

#[tokio::test]
async fn stream_media_chunk_roundtrips_through_runtime_actor() {
    let backend = FakeBackend::new(AccountId("1".into()));
    let peer = PeerId(55);
    let msg = MessageId(88);
    backend.push_stream_chunk(Ok(StreamChunk {
        offset: 0,
        bytes: vec![1, 2, 3, 4],
        total_size: Some(8),
        eof: false,
    }));
    backend.push_stream_chunk(Ok(StreamChunk {
        offset: 4096,
        bytes: vec![5, 6, 7, 8],
        total_size: Some(8),
        eof: true,
    }));

    let handle = spawn_runtime(
        backend.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );

    handle
        .send(Command::StreamMediaChunk {
            peer_id: peer,
            message_id: msg,
            offset: 0,
            limit: 4096,
        })
        .await
        .unwrap();
    let first = recv_matching(&handle, |e| matches!(e, Event::MediaChunkLoaded { .. })).await;
    match first {
        Event::MediaChunkLoaded {
            peer_id,
            message_id,
            offset,
            bytes,
            total_size,
            eof,
            ..
        } => {
            assert_eq!(peer_id, peer);
            assert_eq!(message_id, msg);
            assert_eq!(offset, 0);
            assert_eq!(bytes, vec![1, 2, 3, 4]);
            assert_eq!(total_size, Some(8));
            assert!(!eof);
        }
        other => panic!("unexpected {other:?}"),
    }

    handle
        .send(Command::StreamMediaChunk {
            peer_id: peer,
            message_id: msg,
            offset: 4096,
            limit: 4096,
        })
        .await
        .unwrap();
    let second = recv_matching(&handle, |e| {
        matches!(e, Event::MediaChunkLoaded { offset: 4096, .. })
    })
    .await;
    assert!(matches!(second, Event::MediaChunkLoaded { eof: true, .. }));

    let calls = backend.calls();
    assert!(calls.iter().any(|c| matches!(
        c,
        FakeCall::StreamMediaChunk {
            peer_id,
            message_id,
            offset: 0,
            limit: 4096
        } if *peer_id == peer && *message_id == msg
    )));

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn retries_transient_network_errors_when_streaming_chunks() {
    let backend = FakeBackend::new(AccountId("1".into()));
    let peer = PeerId(55);
    let msg = MessageId(88);
    backend.push_stream_chunk(Err(ApiError::Network("timed out".into())));
    backend.push_stream_chunk(Ok(StreamChunk {
        offset: 0,
        bytes: vec![9, 8, 7, 6],
        total_size: Some(4),
        eof: true,
    }));

    let handle = spawn_runtime(
        backend.clone(),
        None,
        RuntimeConfig::new(AccountId("1".into())),
    );
    handle
        .send(Command::StreamMediaChunk {
            peer_id: peer,
            message_id: msg,
            offset: 0,
            limit: 4096,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |e| matches!(e, Event::MediaChunkLoaded { .. })).await;
    match event {
        Event::MediaChunkLoaded { bytes, eof, .. } => {
            assert_eq!(bytes, vec![9, 8, 7, 6]);
            assert!(eof);
        }
        other => panic!("unexpected {other:?}"),
    }
    let calls = backend.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|call| matches!(call, FakeCall::StreamMediaChunk { .. }))
            .count(),
        2
    );
    handle.shutdown().await.unwrap();
}
