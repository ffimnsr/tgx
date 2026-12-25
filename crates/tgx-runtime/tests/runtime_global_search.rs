mod support;

use std::time::Duration;

use support::{message, peer, recv_matching};
use tgx_core::api::{Command, Event, GlobalPeerKind, GlobalSearchFilter};
use tgx_core::model::{AccountId, PeerKind};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

#[tokio::test]
async fn global_search_media_and_peers_emit_results() {
    let fake = FakeBackend::new("1");
    let msg = message(10, 5, "asd photo");
    let user = peer(10, "Asd User");
    let mut channel = peer(11, "Asd Channel");
    channel.kind = PeerKind::Channel;
    fake.push_search_global(Ok(vec![msg.clone()]));
    fake.push_contacts(Ok(vec![user.clone(), channel.clone()]));
    let mut cfg = RuntimeConfig::new(AccountId("1".to_string()));
    cfg.search_debounce = Duration::ZERO;
    let handle = spawn_runtime(fake.clone(), None, cfg);

    let request_id = handle
        .send(Command::SearchGlobalMedia {
            query: "asd".to_string(),
            filter: GlobalSearchFilter::Photos,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::GlobalSearchResults { .. })
    })
    .await;
    match event {
        Event::GlobalSearchResults {
            request_id: event_id,
            query,
            filter,
            messages,
            ..
        } => {
            assert_eq!(event_id, request_id);
            assert_eq!(query, "asd");
            assert_eq!(filter, GlobalSearchFilter::Photos);
            assert_eq!(messages, vec![msg]);
        }
        _ => unreachable!(),
    }

    let request_id = handle
        .send(Command::SearchGlobalPeers {
            query: "channels".to_string(),
            kind: GlobalPeerKind::Channels,
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::GlobalPeersLoaded { .. })
    })
    .await;
    match event {
        Event::GlobalPeersLoaded {
            request_id: event_id,
            query,
            kind,
            peers,
        } => {
            assert_eq!(event_id, request_id);
            assert_eq!(query, "channels");
            assert_eq!(kind, GlobalPeerKind::Channels);
            assert_eq!(peers, vec![channel]);
        }
        _ => unreachable!(),
    }

    let request_id = handle
        .send(Command::CheckGlobalPostsSearch {
            query: "asd".to_string(),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| {
        matches!(event, Event::GlobalPostsSearchState { .. })
    })
    .await;
    match event {
        Event::GlobalPostsSearchState {
            request_id: event_id,
            query,
            state,
        } => {
            assert_eq!(event_id, request_id);
            assert_eq!(query, "asd");
            assert_eq!(state.map(|state| state.remains), Some(10));
        }
        _ => unreachable!(),
    }

    let calls = fake.calls();
    assert!(calls.contains(&FakeCall::SearchGlobal {
        query: "asd".to_string(),
    }));
    assert!(calls.contains(&FakeCall::SearchContacts {
        query: "channels".to_string(),
    }));
    assert!(calls.contains(&FakeCall::CheckGlobalPostsSearch {
        query: "asd".to_string(),
    }));
    handle.shutdown().await.unwrap();
}
