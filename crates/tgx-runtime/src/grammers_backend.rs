use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken, UpdatesConfiguration};
use grammers_client::media::InputMedia;
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer as GrammersPeer;
use grammers_client::Client;
use grammers_session::types::{PeerId as SessionPeerId, PeerRef};
use tokio::sync::mpsc;

use tgx_core::api::{ApiError, ConnectionState, HistoryDirection};
use tgx_core::auth::SessionOptions;
use tgx_core::client::ResilientClient;
use tgx_core::error::CoreError;
use tgx_core::model::{AccountId, Folder, FolderId, Message, MessageId, Peer, PeerId};

use crate::avatars::{
    avatar_cache_dir, avatar_file_path, cached_avatar_path, peer_photo_id, spawn_avatar_downloads,
    user_photo_id, AvatarDownloadJob,
};
use crate::backend::{
    BackendUpdate, BoxFuture, DialogPage, HistoryPage, PasswordOutcome, RuntimeBackend,
    SessionInfo, SignInOutcome, UpdateEnvelope,
};
use crate::convert::{
    account_id_from_user, convert_dialog, convert_message, convert_peer, convert_update,
    convert_user, dialog_preview,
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
                    Err(error) => {
                        let is_transport_drop = matches!(
                            error,
                            grammers_client::InvocationError::Io(_)
                                | grammers_client::InvocationError::Dropped
                        );
                        if !is_transport_drop {
                            tracing::warn!(
                                error = %error,
                                "ignoring non-transport update stream error"
                            );
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            continue;
                        }
                        tracing::warn!(error = %error, "update stream disconnected, reconnecting");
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
            let mut avatar_jobs = Vec::new();
            let avatar_dir = avatar_cache_dir();
            let limit = limit.max(1) as usize;
            while let Some(dialog) = iter.next().await.map_err(invocation_error)? {
                if dialogs.len() >= limit {
                    break;
                }
                let mut model_peer = convert_peer(dialog.peer());
                let peer_id = model_peer.id;
                backend.cache_peer_ref(peer_id, dialog.peer_ref());

                let photo_id = peer_photo_id(dialog.peer());
                if let Some(cached) = cached_avatar_path(&avatar_dir, peer_id, photo_id) {
                    model_peer.avatar_ref = Some(cached);
                } else if let Some(pid) = photo_id {
                    if let Some(chat_photo) = dialog.peer().photo(false).await {
                        avatar_jobs.push(AvatarDownloadJob {
                            peer: model_peer.clone(),
                            photo: chat_photo,
                            target: avatar_file_path(&avatar_dir, peer_id, pid),
                        });
                    }
                }

                if let Some(preview) = dialog_preview(&dialog) {
                    let _ = backend.inner.updates_tx.try_send(UpdateEnvelope {
                        cursor: None,
                        payload: BackendUpdate::DialogPreview { peer_id, preview },
                    });
                }

                peers.push(model_peer);
                dialogs.push(convert_dialog(&dialog));
            }
            spawn_avatar_downloads(client, backend.inner.updates_tx.clone(), avatar_jobs);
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
            let mut peer = convert_user(&me);
            let avatar_dir = avatar_cache_dir();
            let photo_id = user_photo_id(&me);
            if let Some(cached) = cached_avatar_path(&avatar_dir, peer.id, photo_id) {
                peer.avatar_ref = Some(cached);
            } else if let Some(pid) = photo_id {
                let target = avatar_file_path(&avatar_dir, peer.id, pid);
                let grammers_peer = GrammersPeer::User(me);
                if let Some(chat_photo) = grammers_peer.photo(false).await {
                    spawn_avatar_downloads(
                        client,
                        backend.inner.updates_tx.clone(),
                        vec![AvatarDownloadJob {
                            peer: peer.clone(),
                            photo: chat_photo,
                            target,
                        }],
                    );
                }
            }
            Ok(peer)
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
