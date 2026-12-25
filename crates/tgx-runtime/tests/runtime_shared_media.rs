mod support;

use support::recv_matching;
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{AccountId, PeerId, SharedMediaCounts};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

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
