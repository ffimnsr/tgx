use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use tgx_core::api::{ApiError, HistoryDirection};
use tgx_core::model::{AccountId, Folder, FolderId, Message, MessageId, Peer, PeerId};
use tgx_core::session::{SessionLock, SessionOptions};

use crate::backend::{
    BoxFuture, DialogPage, HistoryPage, PasswordOutcome, RuntimeBackend, SessionInfo,
    SignInOutcome, UpdateEnvelope,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeCall {
    RequestLoginCode,
    SubmitLoginCode,
    CheckPassword,
    SignUp,
    RequestQrLogin,
    CancelAuth,
    LoadDialogs {
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    },
    LoadHistory {
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    },
    LoadMessage {
        peer_id: PeerId,
        message_id: MessageId,
    },
    MarkRead {
        peer_id: PeerId,
        up_to: MessageId,
    },
    SendText {
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    },
    SendMedia {
        peer_id: PeerId,
        path: String,
    },
    SendAlbum {
        peer_id: PeerId,
        paths: Vec<String>,
    },
    UploadFile {
        peer_id: PeerId,
        path: String,
    },
    DownloadMedia {
        peer_id: PeerId,
        message_id: MessageId,
        path: String,
    },
    EditMessage {
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    },
    DeleteMessages {
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    },
    ForwardMessages {
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    },
    SendTyping {
        peer_id: PeerId,
    },
    LoadFolders,
    SearchGlobal {
        query: String,
    },
    SearchInChat {
        peer_id: PeerId,
        query: String,
    },
    LoadSelf,
    UpdateProfile,
    LoadSessions,
    TerminateSession {
        session_id: String,
    },
    Start,
    Stop,
    Shutdown,
    Reconnect,
    Logout,
}

struct FakeState {
    authorized: bool,
    auth_token: Option<String>,
    password_token: Option<String>,
    login_code_results: VecDeque<Result<(), ApiError>>,
    sign_in_results: VecDeque<Result<SignInOutcome, ApiError>>,
    password_results: VecDeque<Result<PasswordOutcome, ApiError>>,
    sign_up_results: VecDeque<Result<SignInOutcome, ApiError>>,
    qr_results: VecDeque<Result<(), ApiError>>,
    cancel_auth_results: VecDeque<Result<(), ApiError>>,
    dialogs_results: VecDeque<Result<DialogPage, ApiError>>,
    history_results: VecDeque<Result<HistoryPage, ApiError>>,
    message_results: VecDeque<Result<Option<Message>, ApiError>>,
    mark_read_results: VecDeque<Result<(), ApiError>>,
    send_results: VecDeque<Result<Message, ApiError>>,
    media_results: VecDeque<Result<Message, ApiError>>,
    upload_results: VecDeque<Result<Message, ApiError>>,
    download_results: VecDeque<Result<Option<u64>, ApiError>>,
    album_results: VecDeque<Result<Vec<Message>, ApiError>>,
    edit_results: VecDeque<Result<Message, ApiError>>,
    delete_results: VecDeque<Result<(), ApiError>>,
    forward_results: VecDeque<Result<Vec<Message>, ApiError>>,
    typing_results: VecDeque<Result<(), ApiError>>,
    folders_results: VecDeque<Result<Vec<Folder>, ApiError>>,
    global_search_results: VecDeque<Result<Vec<Message>, ApiError>>,
    chat_search_results: VecDeque<Result<Vec<Message>, ApiError>>,
    self_results: VecDeque<Result<Peer, ApiError>>,
    update_profile_results: VecDeque<Result<(), ApiError>>,
    sessions_results: VecDeque<Result<Vec<SessionInfo>, ApiError>>,
    terminate_results: VecDeque<Result<(), ApiError>>,
    start_results: VecDeque<Result<(), ApiError>>,
    stop_results: VecDeque<Result<(), ApiError>>,
    logout_results: VecDeque<Result<(), ApiError>>,
    reconnect_results: VecDeque<Result<(), ApiError>>,
    calls: Vec<FakeCall>,
    session_lock: Option<SessionLock>,
    shutdown_called: bool,
    updates_rx: Option<mpsc::Receiver<UpdateEnvelope>>,
}

/// Deterministic in-process backend used by runtime and UI tests.
#[derive(Clone)]
pub struct FakeBackend {
    account_id: AccountId,
    state: Arc<Mutex<FakeState>>,
    updates_tx: mpsc::Sender<UpdateEnvelope>,
}

impl FakeBackend {
    pub fn new(account_id: impl Into<AccountId>) -> Self {
        let (updates_tx, updates_rx) = mpsc::channel(64);
        let state = FakeState {
            authorized: false,
            auth_token: None,
            password_token: None,
            login_code_results: VecDeque::new(),
            sign_in_results: VecDeque::new(),
            password_results: VecDeque::new(),
            sign_up_results: VecDeque::new(),
            qr_results: VecDeque::new(),
            cancel_auth_results: VecDeque::new(),
            dialogs_results: VecDeque::new(),
            history_results: VecDeque::new(),
            message_results: VecDeque::new(),
            mark_read_results: VecDeque::new(),
            send_results: VecDeque::new(),
            media_results: VecDeque::new(),
            upload_results: VecDeque::new(),
            download_results: VecDeque::new(),
            album_results: VecDeque::new(),
            edit_results: VecDeque::new(),
            delete_results: VecDeque::new(),
            forward_results: VecDeque::new(),
            typing_results: VecDeque::new(),
            folders_results: VecDeque::new(),
            global_search_results: VecDeque::new(),
            chat_search_results: VecDeque::new(),
            self_results: VecDeque::new(),
            update_profile_results: VecDeque::new(),
            sessions_results: VecDeque::new(),
            terminate_results: VecDeque::new(),
            start_results: VecDeque::new(),
            stop_results: VecDeque::new(),
            logout_results: VecDeque::new(),
            reconnect_results: VecDeque::new(),
            calls: Vec::new(),
            session_lock: None,
            shutdown_called: false,
            updates_rx: Some(updates_rx),
        };
        Self {
            account_id: account_id.into(),
            state: Arc::new(Mutex::new(state)),
            updates_tx,
        }
    }

    pub fn with_session_lock(
        account_id: impl Into<AccountId>,
        session_path: &Path,
        options: SessionOptions,
    ) -> Result<Self, ApiError> {
        let lock = SessionLock::acquire(session_path, options)
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let backend = Self::new(account_id);
        backend
            .state
            .lock()
            .map_err(|_| ApiError::Internal("fake backend lock poisoned".into()))?
            .session_lock = Some(lock);
        Ok(backend)
    }

    pub fn account_id(&self) -> &AccountId {
        &self.account_id
    }

    pub fn set_authorized(&self, authorized: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.authorized = authorized;
        }
    }

    pub fn has_auth_token(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.auth_token.is_some() || state.password_token.is_some())
            .unwrap_or(false)
    }

    pub fn shutdown_called(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.shutdown_called)
            .unwrap_or(false)
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.state
            .lock()
            .map(|state| state.calls.clone())
            .unwrap_or_default()
    }

    pub fn lock_held(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.session_lock.is_some())
            .unwrap_or(false)
    }

    pub fn push_update(&self, update: UpdateEnvelope) -> Result<(), ApiError> {
        self.updates_tx
            .try_send(update)
            .map_err(|_| ApiError::Internal("fake update channel is full or closed".into()))
    }

    pub async fn send_update(&self, update: UpdateEnvelope) -> Result<(), ApiError> {
        self.updates_tx
            .send(update)
            .await
            .map_err(|_| ApiError::Internal("fake update channel is closed".into()))
    }

    pub fn push_login_code(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.login_code_results.push_back(result)
        });
    }

    pub fn push_sign_in(&self, result: Result<SignInOutcome, ApiError>) {
        lock_push(&self.state, |state| state.sign_in_results.push_back(result));
    }

    pub fn push_password(&self, result: Result<PasswordOutcome, ApiError>) {
        lock_push(&self.state, |state| {
            state.password_results.push_back(result)
        });
    }

    pub fn push_sign_up(&self, result: Result<SignInOutcome, ApiError>) {
        lock_push(&self.state, |state| state.sign_up_results.push_back(result));
    }

    pub fn push_qr(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.qr_results.push_back(result));
    }

    pub fn push_cancel_auth(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.cancel_auth_results.push_back(result)
        });
    }

    pub fn push_dialogs(&self, result: Result<DialogPage, ApiError>) {
        lock_push(&self.state, |state| state.dialogs_results.push_back(result));
    }

    pub fn push_history(&self, result: Result<HistoryPage, ApiError>) {
        lock_push(&self.state, |state| state.history_results.push_back(result));
    }

    pub fn push_message(&self, result: Result<Option<Message>, ApiError>) {
        lock_push(&self.state, |state| state.message_results.push_back(result));
    }

    pub fn push_mark_read(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.mark_read_results.push_back(result)
        });
    }

    pub fn push_send(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.send_results.push_back(result));
    }

    pub fn push_media(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.media_results.push_back(result));
    }

    pub fn push_upload(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.upload_results.push_back(result));
    }

    pub fn push_download(&self, result: Result<Option<u64>, ApiError>) {
        lock_push(&self.state, |state| {
            state.download_results.push_back(result)
        });
    }

    pub fn push_album(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| state.album_results.push_back(result));
    }

    pub fn push_edit(&self, result: Result<Message, ApiError>) {
        lock_push(&self.state, |state| state.edit_results.push_back(result));
    }

    pub fn push_delete(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.delete_results.push_back(result));
    }

    pub fn push_forward(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| state.forward_results.push_back(result));
    }

    pub fn push_typing(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.typing_results.push_back(result));
    }

    pub fn push_folders(&self, result: Result<Vec<Folder>, ApiError>) {
        lock_push(&self.state, |state| state.folders_results.push_back(result));
    }

    pub fn push_search_global(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| {
            state.global_search_results.push_back(result)
        });
    }

    pub fn push_search_chat(&self, result: Result<Vec<Message>, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_search_results.push_back(result)
        });
    }

    pub fn push_self(&self, result: Result<Peer, ApiError>) {
        lock_push(&self.state, |state| state.self_results.push_back(result));
    }

    pub fn push_update_profile(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.update_profile_results.push_back(result)
        });
    }

    pub fn push_sessions(&self, result: Result<Vec<SessionInfo>, ApiError>) {
        lock_push(&self.state, |state| {
            state.sessions_results.push_back(result)
        });
    }

    pub fn push_terminate(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.terminate_results.push_back(result)
        });
    }

    pub fn push_start(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.start_results.push_back(result));
    }

    pub fn push_stop(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.stop_results.push_back(result));
    }

    pub fn push_logout(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| state.logout_results.push_back(result));
    }

    pub fn push_reconnect(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.reconnect_results.push_back(result)
        });
    }
}

fn lock_push(state: &Arc<Mutex<FakeState>>, push: impl FnOnce(&mut FakeState)) {
    if let Ok(mut guard) = state.lock() {
        push(&mut guard);
    }
}

fn pop<T>(queue: &mut VecDeque<Result<T, ApiError>>, label: &str) -> Result<T, ApiError> {
    queue.pop_front().unwrap_or_else(|| {
        Err(ApiError::Internal(format!(
            "fake backend: no scripted response for {label}"
        )))
    })
}

fn pop_or_ok(queue: &mut VecDeque<Result<(), ApiError>>) -> Result<(), ApiError> {
    queue.pop_front().unwrap_or(Ok(()))
}

impl RuntimeBackend for FakeBackend {
    fn subscribe_updates(&self) -> BoxFuture<Result<mpsc::Receiver<UpdateEnvelope>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake backend lock poisoned".into()))?;
            guard.updates_rx.take().map(Ok).unwrap_or_else(|| {
                Err(ApiError::Internal("fake updates already subscribed".into()))
            })
        })
    }

    fn start(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Start);
            pop_or_ok(&mut guard.start_results)
        })
    }

    fn stop(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Stop);
            pop_or_ok(&mut guard.stop_results)
        })
    }

    fn shutdown(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Shutdown);
            guard.shutdown_called = true;
            guard.session_lock = None;
            Ok(())
        })
    }

    fn reconnect(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Reconnect);
            pop_or_ok(&mut guard.reconnect_results)
        })
    }

    fn is_authorized(&self) -> BoxFuture<Result<bool, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            Ok(guard.authorized)
        })
    }

    fn request_login_code(&self, phone: String) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::RequestLoginCode);
            let result = pop(&mut guard.login_code_results, "RequestLoginCode");
            if result.is_ok() {
                guard.auth_token = Some(format!("login-token:{}", phone.len()));
            }
            result
        })
    }

    fn submit_login_code(&self, code: String) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SubmitLoginCode);
            let result = pop(&mut guard.sign_in_results, "SubmitLoginCode");
            match &result {
                Ok(SignInOutcome::Authorized { .. }) => {
                    guard.authorized = true;
                    guard.auth_token = None;
                    guard.password_token = None;
                }
                Ok(SignInOutcome::PasswordRequired { .. }) => {
                    guard.auth_token = None;
                    guard.password_token = Some("password-token".into());
                }
                Ok(SignInOutcome::SignUpRequired) | Ok(SignInOutcome::Expired) => {
                    guard.auth_token = None;
                }
                Ok(SignInOutcome::InvalidCode) => {}
                Err(_) => {}
            }
            if code.is_empty() {
                return Err(ApiError::Auth("phone_code_invalid".into()));
            }
            result
        })
    }

    fn check_password(&self, password: String) -> BoxFuture<Result<PasswordOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CheckPassword);
            let result = pop(&mut guard.password_results, "CheckPassword");
            match &result {
                Ok(PasswordOutcome::Authorized { .. }) => {
                    guard.authorized = true;
                    guard.auth_token = None;
                    guard.password_token = None;
                }
                Ok(PasswordOutcome::InvalidPassword) => {}
                Err(_) => {}
            }
            if password.is_empty() {
                return Err(ApiError::Auth("password_hash_invalid".into()));
            }
            result
        })
    }

    fn sign_up(
        &self,
        _first_name: String,
        _last_name: String,
    ) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SignUp);
            if guard.sign_up_results.is_empty() {
                Err(ApiError::unsupported(
                    "sign-up requires an official Telegram client",
                ))
            } else {
                pop(&mut guard.sign_up_results, "SignUp")
            }
        })
    }

    fn request_qr_login(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::RequestQrLogin);
            if guard.qr_results.is_empty() {
                Err(ApiError::unsupported("QR login is deferred"))
            } else {
                pop(&mut guard.qr_results, "RequestQrLogin")
            }
        })
    }

    fn cancel_auth(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CancelAuth);
            guard.auth_token = None;
            guard.password_token = None;
            pop_or_ok(&mut guard.cancel_auth_results)
        })
    }

    fn logout(&self) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::Logout);
            guard.authorized = false;
            guard.auth_token = None;
            guard.password_token = None;
            pop_or_ok(&mut guard.logout_results)
        })
    }

    fn load_dialogs(
        &self,
        folder_id: Option<FolderId>,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadDialogs {
                folder_id,
                cursor,
                limit,
            });
            if guard.dialogs_results.is_empty() {
                return Ok(DialogPage {
                    dialogs: Vec::new(),
                    peers: Vec::new(),
                    next_cursor: None,
                    has_more: false,
                });
            }
            pop(&mut guard.dialogs_results, "LoadDialogs")
        })
    }

    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadHistory {
                peer_id,
                anchor,
                limit,
                direction,
            });
            if guard.history_results.is_empty() {
                return Ok(HistoryPage {
                    messages: Vec::new(),
                    has_more: false,
                });
            }
            pop(&mut guard.history_results, "LoadHistory")
        })
    }

    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadMessage {
                peer_id,
                message_id,
            });
            if guard.message_results.is_empty() {
                return Ok(None);
            }
            pop(&mut guard.message_results, "LoadMessage")
        })
    }

    fn mark_read(
        &self,
        peer_id: PeerId,
        up_to_message_id: MessageId,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::MarkRead {
                peer_id,
                up_to: up_to_message_id,
            });
            pop_or_ok(&mut guard.mark_read_results)
        })
    }

    fn send_text(
        &self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendText {
                peer_id,
                text,
                reply_to,
            });
            pop(&mut guard.send_results, "SendText")
        })
    }

    fn send_media(
        &self,
        peer_id: PeerId,
        media_path: String,
        _caption: Option<String>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendMedia {
                peer_id,
                path: media_path,
            });
            pop(&mut guard.media_results, "SendMedia")
        })
    }

    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UploadFile { peer_id, path });
            pop(&mut guard.upload_results, "UploadFile")
        })
    }

    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DownloadMedia {
                peer_id,
                message_id,
                path: target_path.clone(),
            });
            let result = pop(&mut guard.download_results, "DownloadMedia");
            drop(guard);
            if let Ok(size) = &result {
                if let Some(parent) = Path::new(&target_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&target_path, vec![0u8; size.unwrap_or(0) as usize]);
            }
            result
        })
    }

    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendAlbum {
                peer_id,
                paths: media_paths,
            });
            pop(&mut guard.album_results, "SendAlbum")
        })
    }

    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EditMessage {
                peer_id,
                message_id,
                text,
            });
            pop(&mut guard.edit_results, "EditMessage")
        })
    }

    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DeleteMessages {
                peer_id,
                message_ids,
            });
            pop(&mut guard.delete_results, "DeleteMessages")
        })
    }

    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ForwardMessages {
                from_peer,
                to_peer,
                message_ids,
            });
            pop(&mut guard.forward_results, "ForwardMessages")
        })
    }

    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendTyping { peer_id });
            pop_or_ok(&mut guard.typing_results)
        })
    }

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadFolders);
            if guard.folders_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.folders_results, "LoadFolders")
        })
    }

    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchGlobal {
                query: query.clone(),
            });
            if guard.global_search_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.global_search_results, "SearchGlobal")
        })
    }

    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchInChat {
                peer_id,
                query: query.clone(),
            });
            if guard.chat_search_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.chat_search_results, "SearchInChat")
        })
    }

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadSelf);
            pop(&mut guard.self_results, "LoadSelf")
        })
    }

    fn update_profile(
        &self,
        _first_name: Option<String>,
        _last_name: Option<String>,
        _bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UpdateProfile);
            pop(&mut guard.update_profile_results, "UpdateProfile")
        })
    }

    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadSessions);
            if guard.sessions_results.is_empty() {
                return Ok(Vec::new());
            }
            pop(&mut guard.sessions_results, "LoadSessions")
        })
    }

    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::TerminateSession { session_id });
            pop(&mut guard.terminate_results, "TerminateSession")
        })
    }
}
