use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken, UpdatesConfiguration};
use grammers_client::media::{InputMedia, Media as GrammersMedia};
use grammers_client::message::InputMessage;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::update::Update as GrammersUpdate;
use grammers_client::Client;
use grammers_session::types::{PeerId as SessionPeerId, PeerKind as SessionPeerKind, PeerRef};
use tokio::sync::mpsc;

use tgx_core::api::{ApiError, ConnectionState, HistoryDirection};
use tgx_core::auth::SessionOptions;
use tgx_core::client::ResilientClient;
use tgx_core::error::CoreError;
use tgx_core::model::{
    AccountId, Dialog, Folder, FolderId, Media, MediaId, MediaKind, Message, MessageEntity,
    MessageId, Peer, PeerId, PeerKind,
};

use crate::backend::{
    BackendUpdate, BoxFuture, DialogPage, HistoryPage, PasswordOutcome, RuntimeBackend,
    SessionInfo, SignInOutcome, UpdateEnvelope,
};

const REQUEST_TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Default)]
struct AuthTokens {
    login_token: Option<LoginToken>,
    password_token: Option<PasswordToken>,
}

struct GrammersInner {
    api_id: i32,
    api_hash: String,
    session_path: PathBuf,
    session_options: SessionOptions,
    resilient: tokio::sync::Mutex<Option<Arc<ResilientClient>>>,
    auth: tokio::sync::Mutex<AuthTokens>,
    updates_rx: tokio::sync::Mutex<Option<mpsc::Receiver<UpdateEnvelope>>>,
    updates_tx: mpsc::Sender<UpdateEnvelope>,
    peer_cache: Mutex<HashMap<i64, PeerRef>>,
}

/// Live grammers-backed implementation of [`RuntimeBackend`].
#[derive(Clone)]
pub struct GrammersBackend {
    account_id: AccountId,
    inner: Arc<GrammersInner>,
}

impl GrammersBackend {
    pub fn new(
        account_id: impl Into<AccountId>,
        api_id: i32,
        api_hash: impl Into<String>,
        session_path: PathBuf,
        session_options: SessionOptions,
    ) -> Self {
        let (updates_tx, updates_rx) = mpsc::channel(tgx_core::api::EVENT_CHANNEL_CAPACITY);
        Self {
            account_id: account_id.into(),
            inner: Arc::new(GrammersInner {
                api_id,
                api_hash: api_hash.into(),
                session_path,
                session_options,
                resilient: tokio::sync::Mutex::new(None),
                auth: tokio::sync::Mutex::new(AuthTokens::default()),
                updates_rx: tokio::sync::Mutex::new(Some(updates_rx)),
                updates_tx,
                peer_cache: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn account_id(&self) -> &AccountId {
        &self.account_id
    }

    async fn resilient(&self) -> Result<Arc<ResilientClient>, ApiError> {
        let mut guard = self.inner.resilient.lock().await;
        if let Some(resilient) = guard.as_ref() {
            return Ok(Arc::clone(resilient));
        }
        let resilient = ResilientClient::new(
            self.inner.api_id,
            self.inner.session_path.clone(),
            self.inner.session_options,
        )
        .await
        .map_err(anyhow_error)?;
        let resilient = Arc::new(resilient);
        *guard = Some(Arc::clone(&resilient));
        Ok(resilient)
    }

    async fn client(&self) -> Result<Client, ApiError> {
        Ok(self.resilient().await?.client().await)
    }

    async fn resolve_peer_ref(&self, peer_id: PeerId) -> Result<PeerRef, ApiError> {
        if let Ok(cache) = self.inner.peer_cache.lock() {
            if let Some(peer_ref) = cache.get(&peer_id.0) {
                return Ok(*peer_ref);
            }
        }
        let resilient = self.resilient().await?;
        let mut candidates = Vec::new();
        if let Some(id) = SessionPeerId::user(peer_id.0) {
            candidates.push(id);
        }
        if let Some(id) = SessionPeerId::channel(peer_id.0) {
            candidates.push(id);
        }
        if let Some(id) = SessionPeerId::chat(peer_id.0.abs()) {
            candidates.push(id);
        }
        for candidate in candidates {
            if let Some(peer_ref) = resilient.peer_ref(candidate).await {
                if let Ok(mut cache) = self.inner.peer_cache.lock() {
                    cache.insert(peer_id.0, peer_ref);
                }
                return Ok(peer_ref);
            }
        }
        Err(ApiError::NotFound(format!("peer {} not found", peer_id)))
    }

    fn cache_peer_ref(&self, peer_id: PeerId, peer_ref: PeerRef) {
        if let Ok(mut cache) = self.inner.peer_cache.lock() {
            cache.insert(peer_id.0, peer_ref);
        }
    }

    async fn spawn_update_stream(
        &self,
        client: Client,
        updates: mpsc::UnboundedReceiver<grammers_session::updates::UpdatesLike>,
    ) {
        let tx = self.inner.updates_tx.clone();
        tokio::spawn(async move {
            let mut stream = client
                .stream_updates(updates, UpdatesConfiguration::default())
                .await;
            loop {
                match stream.next().await {
                    Ok(update) => {
                        if let Some(payload) = convert_update(update) {
                            let envelope = UpdateEnvelope {
                                cursor: None,
                                payload,
                            };
                            if tx.send(envelope).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(_) => {
                        let _ = tx
                            .send(UpdateEnvelope {
                                cursor: None,
                                payload: BackendUpdate::Connection(ConnectionState::Reconnecting),
                            })
                            .await;
                        break;
                    }
                }
            }
        });
    }
}

impl RuntimeBackend for GrammersBackend {
    fn subscribe_updates(&self) -> BoxFuture<Result<mpsc::Receiver<UpdateEnvelope>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let resilient = backend.resilient().await?;
            let client = resilient.client().await;
            let updates = resilient
                .take_updates()
                .await
                .ok_or_else(|| ApiError::Internal("update receiver already taken".to_string()))?;
            let rx = backend
                .inner
                .updates_rx
                .lock()
                .await
                .take()
                .ok_or_else(|| {
                    ApiError::Internal("update receiver already subscribed".to_string())
                })?;
            backend.spawn_update_stream(client, updates).await;
            Ok(rx)
        })
    }

    fn start(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            backend.client().await?;
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let mut guard = backend.inner.resilient.lock().await;
            *guard = None;
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            {
                let mut auth = backend.inner.auth.lock().await;
                auth.login_token = None;
                auth.password_token = None;
            }
            let mut guard = backend.inner.resilient.lock().await;
            *guard = None;
            Ok(())
        })
    }

    fn reconnect(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let resilient = backend.resilient().await?;
            resilient.reconnect().await.map_err(anyhow_error)?;
            if let Some(updates) = resilient.take_updates().await {
                let client = resilient.client().await;
                backend.spawn_update_stream(client, updates).await;
            }
            Ok(())
        })
    }

    fn is_authorized(&self) -> BoxFuture<Result<bool, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            client.is_authorized().await.map_err(invocation_error)
        })
    }

    fn request_login_code(&self, phone: String) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = client
                .request_login_code(&phone, &backend.inner.api_hash)
                .await
                .map_err(invocation_error)?;
            backend.inner.auth.lock().await.login_token = Some(token);
            Ok(())
        })
    }

    fn submit_login_code(&self, code: String) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = backend
                .inner
                .auth
                .lock()
                .await
                .login_token
                .take()
                .ok_or_else(|| ApiError::Auth("phone_code_required".to_string()))?;
            match client.sign_in(&token, &code).await {
                Ok(user) => Ok(SignInOutcome::Authorized {
                    account_id: account_id_from_user(&user),
                }),
                Err(grammers_client::SignInError::PasswordRequired(password_token)) => {
                    let hint = password_token.hint().map(str::to_string);
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(SignInOutcome::PasswordRequired { hint })
                }
                Err(grammers_client::SignInError::SignUpRequired) => {
                    Ok(SignInOutcome::SignUpRequired)
                }
                Err(grammers_client::SignInError::InvalidCode) => Ok(SignInOutcome::InvalidCode),
                Err(grammers_client::SignInError::InvalidPassword(password_token)) => {
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(SignInOutcome::InvalidCode)
                }
                Err(grammers_client::SignInError::Other(error)) => {
                    let message = error.to_string();
                    if message.to_ascii_lowercase().contains("expired") {
                        Ok(SignInOutcome::Expired)
                    } else {
                        Err(invocation_error(error))
                    }
                }
            }
        })
    }

    fn check_password(&self, password: String) -> BoxFuture<Result<PasswordOutcome, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let token = backend
                .inner
                .auth
                .lock()
                .await
                .password_token
                .take()
                .ok_or_else(|| ApiError::Auth("password_required".to_string()))?;
            match client.check_password(token, password.as_bytes()).await {
                Ok(user) => Ok(PasswordOutcome::Authorized {
                    account_id: account_id_from_user(&user),
                }),
                Err(grammers_client::SignInError::InvalidPassword(password_token)) => {
                    backend.inner.auth.lock().await.password_token = Some(password_token);
                    Ok(PasswordOutcome::InvalidPassword)
                }
                Err(error) => Err(invocation_error(error)),
            }
        })
    }

    fn sign_up(
        &self,
        _first_name: String,
        _last_name: String,
    ) -> BoxFuture<Result<SignInOutcome, ApiError>> {
        Box::pin(async move {
            Err(ApiError::unsupported(
                "sign-up requires an official Telegram client",
            ))
        })
    }

    fn request_qr_login(&self) -> BoxFuture<Result<(), ApiError>> {
        Box::pin(async move { Err(ApiError::unsupported("QR login is deferred (ADR 0005)")) })
    }

    fn cancel_auth(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let mut auth = backend.inner.auth.lock().await;
            auth.login_token = None;
            auth.password_token = None;
            Ok(())
        })
    }

    fn logout(&self) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            {
                let mut auth = backend.inner.auth.lock().await;
                auth.login_token = None;
                auth.password_token = None;
            }
            let client = backend.client().await?;
            client.sign_out().await.map_err(invocation_error)?;
            Ok(())
        })
    }

    fn load_dialogs(
        &self,
        _folder_id: Option<FolderId>,
        _cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<Result<DialogPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let mut iter = client.iter_dialogs();
            let mut dialogs = Vec::new();
            let mut peers = Vec::new();
            let limit = limit.max(1) as usize;
            while let Some(dialog) = iter.next().await.map_err(invocation_error)? {
                if dialogs.len() >= limit {
                    break;
                }
                let model_peer = convert_peer(dialog.peer());
                let peer_id = model_peer.id;
                backend.cache_peer_ref(peer_id, dialog.peer_ref());
                peers.push(model_peer);
                dialogs.push(convert_dialog(&dialog));
            }
            Ok(DialogPage {
                dialogs,
                peers,
                next_cursor: None,
                has_more: false,
            })
        })
    }

    fn load_history(
        &self,
        peer_id: PeerId,
        anchor: Option<MessageId>,
        limit: u32,
        _direction: HistoryDirection,
    ) -> BoxFuture<Result<HistoryPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut iter = client.iter_messages(peer_ref);
            if let Some(anchor) = anchor {
                iter = iter.offset_id(anchor.0);
            }
            let limit = limit.max(1) as usize;
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                messages.push(convert_message(&message));
                if messages.len() > limit {
                    break;
                }
            }
            let has_more = messages.len() > limit;
            if has_more {
                messages.truncate(limit);
            }
            Ok(HistoryPage { messages, has_more })
        })
    }

    fn load_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> BoxFuture<Result<Option<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message)))
        })
    }

    fn mark_read(
        &self,
        peer_id: PeerId,
        up_to_message_id: MessageId,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            tgx_core::api::raw_tl::read_history(
                &client,
                peer_ref,
                up_to_message_id.0,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn send_text(
        &self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let input = InputMessage::new()
                .text(text)
                .reply_to(reply_to.map(|id| id.0));
            let message = client
                .send_message(peer_ref, input)
                .await
                .map_err(invocation_error)?;
            Ok(convert_message(&message))
        })
    }

    fn send_media(
        &self,
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let uploaded = client
                .upload_file(&media_path)
                .await
                .map_err(|error| ApiError::Media(error.to_string()))?;
            let mut media = InputMedia::new().document(uploaded);
            if let Some(caption) = caption {
                media = media.caption(caption);
            }
            let messages = client
                .send_album(peer_ref, vec![media])
                .await
                .map_err(invocation_error)?;
            messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message))
                .ok_or_else(|| ApiError::Media("server returned no message".to_string()))
        })
    }

    fn upload_file(&self, peer_id: PeerId, path: String) -> BoxFuture<Result<Message, ApiError>> {
        self.send_media(peer_id, path, None)
    }

    fn download_media(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> BoxFuture<Result<Option<u64>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            if let Some(parent) = std::path::Path::new(&target_path).parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|error| ApiError::Media(error.to_string()))?;
            }
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            let message = messages
                .into_iter()
                .flatten()
                .next()
                .ok_or_else(|| ApiError::NotFound("message not found".to_string()))?;
            message
                .download_media(&target_path)
                .await
                .map_err(|error| ApiError::Media(error.to_string()))?;
            let size = std::fs::metadata(&target_path).ok().map(|meta| meta.len());
            Ok(size)
        })
    }

    fn send_album(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut medias = Vec::new();
            for path in media_paths {
                let uploaded = client
                    .upload_file(&path)
                    .await
                    .map_err(|error| ApiError::Media(error.to_string()))?;
                medias.push(InputMedia::new().document(uploaded));
            }
            let messages = client
                .send_album(peer_ref, medias)
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .map(|message| convert_message(&message))
                .collect())
        })
    }

    fn edit_message(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> BoxFuture<Result<Message, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            client
                .edit_message(peer_ref, message_id.0, InputMessage::new().text(text))
                .await
                .map_err(invocation_error)?;
            let messages = client
                .get_messages_by_id(peer_ref, &[message_id.0])
                .await
                .map_err(invocation_error)?;
            messages
                .into_iter()
                .flatten()
                .next()
                .map(|message| convert_message(&message))
                .ok_or_else(|| ApiError::NotFound("message not found".to_string()))
        })
    }

    fn delete_messages(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let ids: Vec<i32> = message_ids.into_iter().map(|id| id.0).collect();
            client
                .delete_messages(peer_ref, &ids)
                .await
                .map_err(invocation_error)?;
            Ok(())
        })
    }

    fn forward_messages(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let from_ref = backend.resolve_peer_ref(from_peer).await?;
            let to_ref = backend.resolve_peer_ref(to_peer).await?;
            let ids: Vec<i32> = message_ids.into_iter().map(|id| id.0).collect();
            let messages = client
                .forward_messages(to_ref, &ids, from_ref)
                .await
                .map_err(invocation_error)?;
            Ok(messages
                .into_iter()
                .flatten()
                .map(|message| convert_message(&message))
                .collect())
        })
    }

    fn send_typing(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            client
                .action(peer_ref)
                .oneshot(grammers_client::tl::types::SendMessageTypingAction {})
                .await
                .map_err(invocation_error)?;
            Ok(())
        })
    }

    fn load_folders(&self) -> BoxFuture<Result<Vec<Folder>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            tgx_core::api::raw_tl::get_folders(&client, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    fn search_global(&self, query: String) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let mut iter = client.search_all_messages().query(&query);
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                messages.push(convert_message(&message));
                if messages.len() >= 50 {
                    break;
                }
            }
            Ok(messages)
        })
    }

    fn search_in_chat(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> BoxFuture<Result<Vec<Message>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let mut iter = client.search_messages(peer_ref).query(&query);
            let mut messages = Vec::new();
            while let Some(message) = iter.next().await.map_err(invocation_error)? {
                messages.push(convert_message(&message));
                if messages.len() >= 50 {
                    break;
                }
            }
            Ok(messages)
        })
    }

    fn load_self(&self) -> BoxFuture<Result<Peer, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let me = client.get_me().await.map_err(invocation_error)?;
            Ok(convert_user(&me))
        })
    }

    fn update_profile(
        &self,
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            tgx_core::api::raw_tl::update_profile(
                &client,
                first_name,
                last_name,
                bio,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    fn load_sessions(&self) -> BoxFuture<Result<Vec<SessionInfo>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let sessions = tgx_core::api::raw_tl::get_sessions(&client, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            Ok(sessions
                .into_iter()
                .map(|session| SessionInfo {
                    id: session.id(),
                    current: session.current,
                    device: session.device_model,
                    platform: session.platform,
                })
                .collect())
        })
    }

    fn terminate_session(&self, session_id: String) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let hash = session_id
                .parse::<i64>()
                .map_err(|_| ApiError::NotFound("session not found".to_string()))?;
            let client = backend.client().await?;
            tgx_core::api::raw_tl::reset_authorization(&client, hash, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            Ok(())
        })
    }
}

fn invocation_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::from(CoreError::from_message(error.to_string()))
}

fn anyhow_error(error: anyhow::Error) -> ApiError {
    ApiError::from(CoreError::from_message(error.to_string()))
}

fn session_peer_bare(id: SessionPeerId) -> i64 {
    if id.kind() == SessionPeerKind::UserSelf {
        id.bot_api_dialog_id()
    } else {
        id.bare_id()
    }
}

fn convert_user(user: &GrammersUser) -> Peer {
    let id = user.id();
    let mut display_name = user.first_name().unwrap_or_default().to_string();
    if let Some(last) = user.last_name() {
        if !display_name.is_empty() {
            display_name.push(' ');
        }
        display_name.push_str(last);
    }
    Peer {
        id: PeerId(session_peer_bare(id)),
        kind: PeerKind::User,
        username: user.username().map(str::to_string),
        display_name,
        phone: None,
        avatar_ref: None,
    }
}

fn account_id_from_user(user: &GrammersUser) -> AccountId {
    AccountId(session_peer_bare(user.id()).to_string())
}

fn convert_peer(peer: &GrammersPeer) -> Peer {
    let id = peer.id();
    let kind = match id.kind() {
        SessionPeerKind::User | SessionPeerKind::UserSelf => PeerKind::User,
        SessionPeerKind::Chat => PeerKind::Group,
        SessionPeerKind::Channel => PeerKind::Channel,
    };
    Peer {
        id: PeerId(session_peer_bare(id)),
        kind,
        username: peer.username().map(str::to_string),
        display_name: peer.name().unwrap_or_default().to_string(),
        phone: None,
        avatar_ref: None,
    }
}

fn convert_dialog(dialog: &grammers_client::peer::Dialog) -> Dialog {
    let peer = convert_peer(dialog.peer());
    let last_message = dialog.last_message.as_ref().map(convert_message);
    let (folder_id, pinned, unread_count, read_inbox_max_id, read_outbox_max_id) = match &dialog.raw
    {
        grammers_client::tl::enums::Dialog::Dialog(raw) => (
            raw.folder_id.map(FolderId),
            raw.pinned,
            raw.unread_count.max(0) as u32,
            raw.read_inbox_max_id,
            raw.read_outbox_max_id,
        ),
        grammers_client::tl::enums::Dialog::Folder(raw) => (
            None,
            raw.pinned,
            (raw.unread_muted_messages_count + raw.unread_unmuted_messages_count).max(0) as u32,
            raw.top_message,
            raw.top_message,
        ),
    };
    let last_message_id = last_message.as_ref().map(|message| message.id);
    let last_message_date = last_message.as_ref().map(|message| message.date);
    Dialog {
        peer_id: peer.id,
        folder_id,
        pinned,
        unread_count,
        read_inbox_max_id,
        read_outbox_max_id,
        last_message_id,
        last_message_date,
        mute_until: None,
        sort_key: last_message_date.unwrap_or_default(),
    }
}

fn convert_message(message: &grammers_client::message::Message) -> Message {
    let peer_id = PeerId(session_peer_bare(message.peer_id()));
    let sender_id = message.sender_id().map(|id| PeerId(session_peer_bare(id)));
    let media = message.media().as_ref().and_then(convert_media);
    let entities = message
        .fmt_entities()
        .map(|entities| {
            entities
                .iter()
                .filter_map(convert_entity)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Message {
        id: MessageId(message.id()),
        peer_id,
        sender_id,
        date: message.date().timestamp(),
        edit_date: message.edit_date().map(|date| date.timestamp()),
        text: message.text().to_string(),
        entities,
        media,
        reply_to_message_id: message.reply_to_message_id().map(MessageId),
        grouped_id: message.grouped_id(),
        forward_from: None,
        outbound: message.outgoing(),
        service: message.action().map(|action| format!("{:?}", action)),
        send_state: tgx_core::model::SendState::Sent,
        local_id: None,
    }
}

fn convert_entity(entity: &grammers_client::tl::enums::MessageEntity) -> Option<MessageEntity> {
    use grammers_client::tl::enums::MessageEntity as Entity;
    let (kind, offset, length, url) = match entity {
        Entity::Bold(value) => ("bold", value.offset, value.length, None),
        Entity::Italic(value) => ("italic", value.offset, value.length, None),
        Entity::Underline(value) => ("underline", value.offset, value.length, None),
        Entity::Strike(value) => ("strike", value.offset, value.length, None),
        Entity::Code(value) => ("code", value.offset, value.length, None),
        Entity::Pre(value) => ("pre", value.offset, value.length, None),
        Entity::TextUrl(value) => (
            "text_url",
            value.offset,
            value.length,
            Some(value.url.clone()),
        ),
        Entity::Url(value) => ("url", value.offset, value.length, None),
        Entity::Mention(value) => ("mention", value.offset, value.length, None),
        Entity::Hashtag(value) => ("hashtag", value.offset, value.length, None),
        Entity::Spoiler(value) => ("spoiler", value.offset, value.length, None),
        _ => return None,
    };
    Some(MessageEntity {
        kind: kind.to_string(),
        offset: offset.max(0) as u32,
        length: length.max(0) as u32,
        url,
    })
}

fn convert_media(media: &GrammersMedia) -> Option<Media> {
    let kind = match media {
        GrammersMedia::Photo(_) => MediaKind::Photo,
        GrammersMedia::Document(_) => MediaKind::Document,
        GrammersMedia::Sticker(_) => MediaKind::Sticker,
        GrammersMedia::Contact(_) => MediaKind::Document,
        GrammersMedia::Poll(_) => MediaKind::Document,
        GrammersMedia::Geo(_) => MediaKind::Document,
        GrammersMedia::Dice(_) => MediaKind::Document,
        GrammersMedia::Venue(_) => MediaKind::Document,
        GrammersMedia::GeoLive(_) => MediaKind::Document,
        GrammersMedia::WebPage(_) => MediaKind::Document,
        _ => MediaKind::Unknown,
    };
    Some(Media {
        id: MediaId("grammers".to_string()),
        kind,
        mime_type: None,
        size: None,
        file_name: None,
        width: None,
        height: None,
        duration: None,
        downloadable: !matches!(kind, MediaKind::Unknown),
    })
}

fn convert_update(update: GrammersUpdate) -> Option<BackendUpdate> {
    match update {
        GrammersUpdate::NewMessage(message) => {
            Some(BackendUpdate::MessageUpsert(convert_message(&message)))
        }
        GrammersUpdate::MessageEdited(message) => {
            Some(BackendUpdate::MessageEdited(convert_message(&message)))
        }
        GrammersUpdate::MessageDeleted(deletion) => {
            let channel_id = deletion.channel_id();
            let peer_id = PeerId(channel_id.unwrap_or(0));
            let first = deletion.messages().first().copied();
            first.map(|message_id| BackendUpdate::MessageDeleted {
                peer_id,
                message_id: MessageId(message_id),
            })
        }
        GrammersUpdate::Raw(raw) => match raw.raw {
            grammers_client::tl::enums::Update::ReadHistoryInbox(update) => {
                Some(BackendUpdate::ReadInbox {
                    peer_id: PeerId(session_peer_bare(SessionPeerId::from(update.peer))),
                    max_message_id: MessageId(update.max_id),
                })
            }
            grammers_client::tl::enums::Update::UserTyping(update) => {
                let typing = !matches!(
                    update.action,
                    grammers_client::tl::enums::SendMessageAction::SendMessageCancelAction
                );
                Some(BackendUpdate::Typing {
                    peer_id: PeerId(update.user_id),
                    typing,
                })
            }
            _ => None,
        },
        _ => None,
    }
}
