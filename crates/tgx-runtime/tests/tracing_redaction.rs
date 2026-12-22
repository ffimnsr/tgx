mod support;

use std::io;
use std::sync::{Arc, Mutex};

use support::{message, recv_matching};
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{AccountId, PeerId};
use tgx_runtime::backend::{PasswordOutcome, SignInOutcome};
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

struct BufferWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter(self.0.clone())
    }
}

#[tokio::test]
async fn runtime_logs_correlate_requests_without_secret_values() {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_writer(SharedBuffer(buffer.clone()))
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);

    let fake = FakeBackend::new("1");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::PasswordRequired {
        hint: Some("hint".to_string()),
    }));
    fake.push_password(Ok(PasswordOutcome::InvalidPassword));
    fake.push_send(Ok(message(10, 1, "acked")));
    let handle = spawn_runtime(fake, None, RuntimeConfig::new(AccountId("1".to_string())));

    handle
        .send(Command::RequestLoginCode {
            phone: "15551234567".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::CodeSent { .. })).await;

    handle
        .send(Command::SubmitLoginCode {
            code: "98765".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::PasswordRequired { .. })
    })
    .await;

    handle
        .send(Command::CheckPassword {
            password: "hunter2-secret".to_string(),
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| matches!(event, Event::AuthFailed { .. })).await;

    handle
        .send(Command::SendText {
            peer_id: PeerId(10),
            text: "secret-message".to_string(),
            reply_to: None,
        })
        .await
        .unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::MessageSendAcked { .. })
    })
    .await;

    handle.send(Command::LoadFolders).await.unwrap();
    recv_matching(&handle, |event| {
        matches!(event, Event::FolderListLoaded { .. })
    })
    .await;

    let logs = String::from_utf8(buffer.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("runtime command"),
        "missing command log: {logs}"
    );
    assert!(
        logs.contains("request_id"),
        "missing request correlation: {logs}"
    );
    assert!(logs.contains("account"), "missing account context: {logs}");
    assert!(!logs.contains("15551234567"), "phone leaked into logs");
    assert!(!logs.contains("98765"), "login code leaked into logs");
    assert!(
        !logs.contains("hunter2-secret"),
        "password leaked into logs"
    );
    assert!(
        !logs.contains("secret-message"),
        "message text leaked into logs"
    );
    assert!(matches!(
        ApiError::Internal("x".into()),
        ApiError::Internal(_)
    ));
    handle.shutdown().await.unwrap();
}
