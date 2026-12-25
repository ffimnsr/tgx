mod support;

use support::{message, recv_matching};
use tgx_core::api::{Command, Event};
use tgx_core::model::{AccountId, Media, MediaId, MediaKind, PeerId, VoiceWaveform};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

fn config() -> RuntimeConfig {
    RuntimeConfig::new(AccountId("1".into()))
}

#[tokio::test]
async fn send_voice_uploads_waveform_and_cleans_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let voice_path = dir.path().join("voice.ogg");
    std::fs::write(&voice_path, b"OggS").unwrap();

    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();

    let mut sent = message(10, 32, "");
    sent.outbound = true;
    sent.media = Some(Media {
        id: MediaId("doc:voice".into()),
        kind: MediaKind::Voice,
        mime_type: Some("audio/ogg".into()),
        size: Some(4),
        file_name: Some("voice.ogg".into()),
        width: None,
        height: None,
        duration: Some(2),
        downloadable: true,
        waveform: Some(VoiceWaveform::new([0, 12, 31])),
    });
    fake.push_send_voice(Ok(sent.clone()));

    let waveform = vec![0, 12, 31];
    let path = voice_path.to_string_lossy().into_owned();
    handle
        .send(Command::SendVoice {
            peer_id: PeerId(10),
            path: path.clone(),
            duration_secs: 2,
            waveform: waveform.clone(),
        })
        .await
        .unwrap();

    recv_matching(
        &handle,
        |event| matches!(event, Event::UploadProgress { request_id, .. } if request_id.0 > 0),
    )
    .await;
    let finished = recv_matching(&handle, |event| {
        matches!(
            event,
            Event::UploadFinished {
                message: Some(_),
                ..
            }
        )
    })
    .await;
    assert!(matches!(
        finished,
        Event::UploadFinished { message: Some(message), .. } if message == sent
    ));
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageUpserted { .. })
    })
    .await;

    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SendVoice {
            peer_id: PeerId(10),
            path: call_path,
            duration_secs: 2,
            waveform: call_waveform,
        } if call_path == &path && call_waveform == &waveform
    )));
    assert!(!voice_path.exists(), "temp voice file should be removed");
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn send_voice_error_surfaces_runtime_error() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    fake.push_send_voice(Err(tgx_core::api::ApiError::Media("upload failed".into())));
    handle
        .send(Command::SendVoice {
            peer_id: PeerId(10),
            path: "/tmp/missing-voice.ogg".into(),
            duration_secs: 1,
            waveform: vec![1, 2, 3],
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::Error { error, .. } if error.to_string().contains("upload failed"))).await;
    assert!(
        matches!(event, Event::Error { error, .. } if error.to_string().contains("upload failed"))
    );
    handle.shutdown().await.unwrap();
}
