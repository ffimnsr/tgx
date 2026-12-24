mod support;

use std::time::Duration;

use support::{recv_matching, temp_store};
use tgx_core::api::{ApiError, AuthState, Command, ConnectionState, Event};
use tgx_core::model::{AccountId, FolderId, MessageId, PeerId};
use tgx_runtime::backend::{
    BackendUpdate, PasswordOutcome, QrLoginOutcome, SignInOutcome, UpdateEnvelope,
};
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};

fn config(account: &str) -> RuntimeConfig {
    RuntimeConfig::new(AccountId(account.to_string()))
}

#[tokio::test]
async fn media_download_completes_and_folder_edit_reports_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeBackend::new("1");
    let mut runtime_config = config("1");
    runtime_config.media_cache_root = dir.path().join("media");
    let handle = spawn_runtime(fake.clone(), None, runtime_config);
    fake.push_download(Ok(Some(4)));
    handle
        .send(Command::DownloadMedia {
            peer_id: PeerId(10),
            message_id: MessageId(1),
        })
        .await
        .unwrap();
    let finished = recv_matching(&handle, |event| {
        matches!(event, Event::DownloadFinished { .. })
    })
    .await;
    let Event::DownloadFinished { path, .. } = finished else {
        panic!("expected DownloadFinished");
    };
    let path = path.expect("download path");
    assert!(std::path::Path::new(&path).exists());
    assert_eq!(std::fs::metadata(path).unwrap().len(), 4);
    handle
        .send(Command::UpdateFolderFilter {
            folder_id: Some(FolderId(1)),
        })
        .await
        .unwrap();
    let error = recv_matching(&handle, |event| matches!(event, Event::Error { .. })).await;
    assert!(matches!(
        error,
        Event::Error {
            error: ApiError::Unsupported(_),
            ..
        }
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn managed_media_download_reports_progress_and_target_path() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("attachments").join("report.pdf");
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    fake.push_download(Ok(Some(12)));
    let request_id = handle
        .send(Command::DownloadMediaFile {
            peer_id: PeerId(10),
            message_id: MessageId(4),
            target_path: target.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let progress = recv_matching(&handle, |event| {
        matches!(
            event,
            Event::DownloadProgress {
                request_id: id,
                downloaded: 12,
                total: Some(12),
                ..
            } if *id == request_id
        )
    })
    .await;
    assert!(matches!(progress, Event::DownloadProgress { .. }));
    let finished = recv_matching(&handle, |event| {
        matches!(event, Event::DownloadFinished { request_id: id, .. } if *id == request_id)
    })
    .await;
    let Event::DownloadFinished { path, .. } = finished else {
        panic!("expected DownloadFinished");
    };
    assert_eq!(path.as_deref(), Some(target.to_string_lossy().as_ref()));
    assert_eq!(std::fs::metadata(&target).unwrap().len(), 12);
    assert!(fake
        .calls()
        .contains(&tgx_runtime::FakeCall::DownloadMediaFile {
            peer_id: PeerId(10),
            message_id: MessageId(4),
            path: target.to_string_lossy().into_owned(),
        }));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn managed_media_download_cancel_emits_stopped_and_keeps_target_unwritten() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("partial.bin");
    let fake = FakeBackend::new("1");
    fake.set_media_download_delay(Duration::from_millis(500));
    fake.push_download(Ok(Some(64)));
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    let request_id = handle
        .send(Command::DownloadMediaFile {
            peer_id: PeerId(10),
            message_id: MessageId(5),
            target_path: target.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    for _ in 0..100 {
        if fake.calls().iter().any(|call| {
            matches!(
                call,
                tgx_runtime::FakeCall::DownloadMediaFile { message_id, .. }
                    if *message_id == MessageId(5)
            )
        }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    handle.cancel_request(request_id).await.unwrap();
    let stopped = recv_matching(
        &handle,
        |event| matches!(event, Event::DownloadStopped { request_id: id } if *id == request_id),
    )
    .await;
    assert!(matches!(stopped, Event::DownloadStopped { .. }));
    assert!(!target.exists());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn auth_code_password_login_and_token_cleanup() {
    let fake = FakeBackend::new("1");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::PasswordRequired {
        hint: Some("hint".to_string()),
    }));
    fake.push_password(Ok(tgx_runtime::backend::PasswordOutcome::Authorized {
        account_id: AccountId("1".to_string()),
    }));
    let handle = spawn_runtime(fake.clone(), None, config("1"));

    handle
        .send(Command::RequestLoginCode {
            phone: "15551234567".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::CodeSent { .. })).await;
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: AuthState::WaitingForCode,
                ..
            }
        )
    })
    .await;
    assert!(fake.has_auth_token());

    handle
        .send(Command::SubmitLoginCode {
            code: "12345".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::PasswordRequired { hint, .. } if hint.as_deref() == Some("hint"))).await;
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: AuthState::WaitingForPassword,
                ..
            }
        )
    })
    .await;
    assert!(fake.has_auth_token());

    handle
        .send(Command::CheckPassword {
            password: "secret-password".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::LoginCompleted { .. })
    })
    .await;
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: AuthState::Authorized,
                ..
            }
        )
    })
    .await;
    assert!(!fake.has_auth_token());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn qr_password_required_then_check_password_authorizes() {
    let fake = FakeBackend::new("4");
    fake.push_qr(Ok(QrLoginOutcome::PasswordRequired {
        hint: Some("pet".to_string()),
    }));
    fake.push_password(Ok(PasswordOutcome::Authorized {
        account_id: AccountId("44".to_string()),
    }));
    let handle = spawn_runtime(fake.clone(), None, config("4"));

    handle.send(Command::RequestQrLogin).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::PasswordRequired { hint, .. } if hint.as_deref() == Some("pet"))
    })
    .await;
    assert!(fake.has_auth_token());

    handle
        .send(Command::CheckPassword {
            password: "secret-password".to_string(),
        })
        .await
        .unwrap();
    recv_matching(
        &handle,
        |event| matches!(event, Event::LoginCompleted { account_id, .. } if account_id.0 == "44"),
    )
    .await;
    assert!(!fake.has_auth_token());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn auth_request_session_error_does_not_reset_to_phone_screen() {
    let fake = FakeBackend::new("5");
    fake.push_qr(Err(ApiError::Auth("AUTH_KEY_UNREGISTERED".to_string())));
    let handle = spawn_runtime(fake, None, config("5"));

    handle.send(Command::RequestQrLogin).await.unwrap();
    let failed = recv_matching(&handle, |event| matches!(event, Event::AuthFailed { .. })).await;
    assert!(matches!(
        failed,
        Event::AuthFailed {
            error: ApiError::Auth(message),
            ..
        } if message.contains("AUTH_KEY_UNREGISTERED")
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn auth_failure_cancel_signup_and_qr_unsupported() {
    let fake = FakeBackend::new("1");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::InvalidCode));
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle
        .send(Command::RequestLoginCode {
            phone: "15551234567".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::CodeSent { .. })).await;
    handle
        .send(Command::SubmitLoginCode {
            code: "wrong".to_string(),
        })
        .await
        .unwrap();
    let failed = recv_matching(&handle, |event| matches!(event, Event::AuthFailed { .. })).await;
    assert!(matches!(
        failed,
        Event::AuthFailed {
            error: ApiError::Auth(code),
            ..
        } if code == "phone_code_invalid"
    ));

    handle.send(Command::CancelAuth).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: AuthState::LoggedOut,
                ..
            }
        )
    })
    .await;
    assert!(!fake.has_auth_token());

    handle
        .send(Command::SignUp {
            first_name: "A".to_string(),
            last_name: "B".to_string(),
        })
        .await
        .unwrap();
    let failed = recv_matching(&handle, |event| matches!(event, Event::AuthFailed { .. })).await;
    assert!(matches!(
        failed,
        Event::AuthFailed {
            error: ApiError::Unsupported(_),
            ..
        }
    ));

    handle.send(Command::RequestQrLogin).await.unwrap();
    let qr_token =
        recv_matching(&handle, |event| matches!(event, Event::QrLoginToken { .. })).await;
    assert!(matches!(
        qr_token,
        Event::QrLoginToken { ref url, .. } if url.starts_with("tg://login?token=")
    ));

    fake.push_qr(Ok(tgx_runtime::QrLoginOutcome::Authorized {
        account_id: AccountId("77".to_string()),
    }));
    handle.send(Command::PollQrLogin).await.unwrap();
    let completed = recv_matching(&handle, |event| {
        matches!(event, Event::LoginCompleted { .. })
    })
    .await;
    assert!(matches!(
        completed,
        Event::LoginCompleted { ref account_id, .. } if account_id.0 == "77"
    ));

    handle
        .send(Command::RequestEmailCode {
            email: "user@example.com".to_string(),
        })
        .await
        .unwrap();
    let sent = recv_matching(&handle, |event| {
        matches!(event, Event::EmailCodeSent { .. })
    })
    .await;
    assert!(matches!(sent, Event::EmailCodeSent { length: 6, .. }));

    handle
        .send(Command::SubmitEmailCode {
            code: "123456".to_string(),
        })
        .await
        .unwrap();
    let verified = recv_matching(&handle, |event| {
        matches!(event, Event::EmailVerified { .. })
    })
    .await;
    assert!(matches!(verified, Event::EmailVerified { .. }));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn flood_wait_blocks_commands_until_deadline() {
    let fake = FakeBackend::new("1");
    fake.push_login_code(Err(ApiError::Network("FLOOD_WAIT_17".into())));
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle
        .send(Command::RequestLoginCode {
            phone: "15551234567".to_string(),
        })
        .await
        .unwrap();
    let flood = recv_matching(&handle, |event| {
        matches!(event, Event::FloodWaitStarted { .. })
    })
    .await;
    assert!(matches!(flood, Event::FloodWaitStarted { seconds: 17, .. }));
    recv_matching(&handle, |event| matches!(event, Event::AuthFailed { .. })).await;

    let request_id = handle.send(Command::LoadFolders).await.unwrap();
    let error = recv_matching(&handle, |event| matches!(event, Event::Error { .. })).await;
    assert!(matches!(
        error,
        Event::Error {
            request_id: Some(id),
            error: ApiError::Network(message),
        } if id == request_id && message.contains("FLOOD_WAIT_17")
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn reconnect_backoff_recovers_after_failures() {
    let fake = FakeBackend::new("1");
    fake.push_reconnect(Err(ApiError::Network("connection reset".into())));
    fake.push_reconnect(Err(ApiError::Network("connection reset".into())));
    fake.push_reconnect(Ok(()));
    let mut cfg = config("1");
    cfg.reconnect_initial_delay = Duration::from_millis(100);
    cfg.reconnect_max_delay = Duration::from_secs(1);
    cfg.reconnect_max_attempts = 3;
    let handle = spawn_runtime(fake.clone(), None, cfg);
    handle.barrier().await.unwrap();

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::Connection(ConnectionState::Reconnecting),
    })
    .await
    .unwrap();

    let mut saw_reconnecting = false;
    let mut saw_connected = false;
    let mut saw_reconnected = false;
    while !(saw_reconnecting && saw_connected && saw_reconnected) {
        match handle.recv_event().await.unwrap() {
            Event::ConnectionChanged {
                state: ConnectionState::Reconnecting,
            } => saw_reconnecting = true,
            Event::ConnectionChanged {
                state: ConnectionState::Connected,
            } => saw_connected = true,
            Event::Reconnected { .. } => saw_reconnected = true,
            _ => {}
        }
    }
    let reconnect_calls = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, tgx_runtime::FakeCall::Reconnect))
        .count();
    assert_eq!(reconnect_calls, 3);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn flood_wait_and_session_revoked_updates_transition_state() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config("1"));
    handle.barrier().await.unwrap();
    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::FloodWait { seconds: 30 },
    })
    .await
    .unwrap();
    let flood = recv_matching(&handle, |event| {
        matches!(event, Event::FloodWaitStarted { .. })
    })
    .await;
    assert!(matches!(flood, Event::FloodWaitStarted { seconds: 30, .. }));

    fake.send_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::SessionRevoked(ApiError::Auth("session_revoked".into())),
    })
    .await
    .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::SessionRevoked { .. })
    })
    .await;
    recv_matching(&handle, |event| {
        matches!(
            event,
            Event::AuthStateChanged {
                state: AuthState::LoggedOut,
                ..
            }
        )
    })
    .await;
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_cancels_inflight_search_and_closes_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = temp_store(dir.path(), "shutdown");
    let fake = FakeBackend::new("1");
    let mut cfg = config("1");
    cfg.search_debounce = Duration::from_secs(5);
    let handle = spawn_runtime(fake.clone(), Some(store.clone()), cfg);
    handle
        .send(Command::SearchGlobal {
            query: "slow".to_string(),
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    handle.shutdown().await.unwrap();
    assert!(fake.shutdown_called());
    let mut events = Vec::new();
    while let Some(event) = handle.try_recv_event().await.unwrap() {
        events.push(event);
    }
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::SearchResults { .. })));
    assert!(store.list_accounts().await.is_err());
}
