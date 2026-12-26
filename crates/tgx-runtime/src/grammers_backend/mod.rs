use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken};
use grammers_client::media::{InputMedia, PhotoSize};
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer as GrammersPeer;
use grammers_client::sender::UpdatesConfiguration;
use grammers_client::Client;
use grammers_session::types::{PeerId as SessionPeerId, PeerRef};
use tokio::sync::{mpsc, Semaphore};

use tgx_core::api::{ApiError, ConnectionState, HistoryDirection};
use tgx_core::auth::SessionOptions;
use tgx_core::client::ResilientClient;
use tgx_core::error::CoreError;
use tgx_core::model::{
    AccountId, CallDiscardReason, CallId, CallSession, Folder, FolderId, GroupCallConnection,
    GroupCallParticipantEdit, Message, MessageId, Peer, PeerId,
};

use crate::avatars::{
    avatar_cache_dir, avatar_file_path, cached_avatar_path, spawn_avatar_downloads, user_photo_id,
    AvatarDownloadJob,
};
use crate::backend::{
    BackendUpdate, BoxFuture, CommentPage, DialogPage, DownloadProgressCallback, EmailCodeInfo,
    HistoryPage, PasswordOutcome, QrLoginOutcome, RuntimeBackend, SessionInfo, SignInOutcome,
    UpdateEnvelope,
};
use crate::convert::{account_id_from_user, convert_message, convert_update, convert_user};

const REQUEST_TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const MAX_CONCURRENT_THUMBNAIL_DOWNLOADS: usize = 4;
const MAX_CONCURRENT_STREAM_CHUNKS: usize = 6;
const MAX_CACHED_THUMB_LOCATIONS: usize = 2048;

#[derive(Default)]
struct AuthTokens {
    login_token: Option<LoginToken>,
    password_token: Option<PasswordToken>,
    phone_number: Option<String>,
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
    sticker_docs: Mutex<HashMap<i64, grammers_client::tl::types::Document>>,
    avatar_in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    thumb_cache: Mutex<HashMap<(i64, i32), PhotoSize>>,
    thumb_semaphore: Arc<Semaphore>,
    stream_semaphore: Arc<Semaphore>,
    stream_locations:
        tokio::sync::Mutex<HashMap<(i64, i32), tgx_core::api::raw_tl_stream::MediaFileLocation>>,
    self_user_id: Mutex<Option<i64>>,
    tracked_calls: Mutex<HashMap<i64, calls::TrackedCall>>,
    group_calls: Mutex<HashMap<i64, tgx_core::model::GroupCallRef>>,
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
                sticker_docs: Mutex::new(HashMap::new()),
                avatar_in_flight: Arc::new(Mutex::new(HashSet::new())),
                thumb_cache: Mutex::new(HashMap::new()),
                thumb_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_THUMBNAIL_DOWNLOADS)),
                stream_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_STREAM_CHUNKS)),
                stream_locations: tokio::sync::Mutex::new(HashMap::new()),
                self_user_id: Mutex::new(None),
                tracked_calls: Mutex::new(HashMap::new()),
                group_calls: Mutex::new(HashMap::new()),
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

    fn is_self_peer(&self, peer_id: PeerId) -> bool {
        self.account_id.0.parse::<i64>().ok() == Some(peer_id.0)
    }

    async fn resolve_peer_ref(&self, peer_id: PeerId) -> Result<PeerRef, ApiError> {
        let self_peer = self.is_self_peer(peer_id);
        if !self_peer {
            if let Ok(cache) = self.inner.peer_cache.lock() {
                if let Some(peer_ref) = cache.get(&peer_id.0) {
                    return Ok(*peer_ref);
                }
            }
        }
        let resilient = self.resilient().await?;
        // Forwarding to Saved Messages must target `inputPeerSelf` rather than
        // a regular user ref, which some accounts/sessions reject.
        if self_peer {
            if let Some(peer_ref) = resilient.peer_ref(SessionPeerId::self_user()).await {
                if let Ok(mut cache) = self.inner.peer_cache.lock() {
                    cache.insert(peer_id.0, peer_ref);
                }
                return Ok(peer_ref);
            }
        }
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

    /// Notify the actor that the server reports a cached message as gone so
    /// stale SQLite/runtime rows are purged instead of showing blank bubbles.
    pub(super) fn notify_message_deleted(&self, peer_id: PeerId, message_id: MessageId) {
        let _ = self.inner.updates_tx.try_send(UpdateEnvelope {
            cursor: None,
            payload: BackendUpdate::MessageDeleted {
                peer_id,
                message_id,
            },
        });
    }

    async fn spawn_update_stream(
        &self,
        client: Client,
        updates: mpsc::Receiver<grammers_session::updates::UpdatesLike>,
    ) {
        let tx = self.inner.updates_tx.clone();
        let backend = self.clone();
        tokio::spawn(async move {
            let mut stream = match client
                .stream_updates(updates, UpdatesConfiguration { catch_up: true })
                .await
            {
                Ok(stream) => stream,
                Err(error) => {
                    tracing::warn!(error = %error, "failed to start update stream");
                    return;
                }
            };
            let mut dirty = false;
            let mut last_sync = tokio::time::Instant::now();
            loop {
                match stream.next().await {
                    Ok(update) => {
                        dirty = true;
                        let extra_markup = match &update {
                            grammers_client::update::Update::NewMessage(msg)
                            | grammers_client::update::Update::MessageEdited(msg) => {
                                msg.reply_markup().map(|raw| {
                                    let converted = convert_message(msg);
                                    BackendUpdate::MessageMarkup {
                                        peer_id: converted.peer_id,
                                        message_id: converted.id,
                                        markup: tgx_core::api::raw_tl_bots::convert_reply_markup(
                                            &raw,
                                        ),
                                    }
                                })
                            }
                            _ => None,
                        };
                        let first_markup = extra_markup.clone();
                        let mut payloads = match update {
                            grammers_client::update::Update::Raw(raw)
                                if matches!(
                                    raw.raw,
                                    grammers_client::tl::enums::Update::PhoneCall(_)
                                ) =>
                            {
                                match raw.raw {
                                    grammers_client::tl::enums::Update::PhoneCall(call_update) => {
                                        backend
                                            .handle_phone_call_update(
                                                &client,
                                                call_update.phone_call,
                                            )
                                            .await
                                    }
                                    _ => Vec::new(),
                                }
                            }
                            other => convert_update(other),
                        };
                        let extra_markup = first_markup;
                        if let Some(payload) = extra_markup {
                            payloads.push(payload);
                        }
                        let mut closed = false;
                        for payload in payloads {
                            let envelope = UpdateEnvelope {
                                cursor: None,
                                payload,
                            };
                            if tx.send(envelope).await.is_err() {
                                closed = true;
                                break;
                            }
                        }
                        if closed {
                            break;
                        }
                        if last_sync.elapsed() >= Duration::from_secs(2) {
                            if let Err(error) = stream.sync_update_state().await {
                                tracing::warn!(error = %error, "failed to persist update state");
                            }
                            dirty = false;
                            last_sync = tokio::time::Instant::now();
                        }
                    }
                    Err(error) => {
                        let is_transport_drop = matches!(
                            error,
                            grammers_client::InvocationError::Io(_)
                                | grammers_client::InvocationError::Dropped(_)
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
            if dirty {
                if let Err(error) = stream.sync_update_state().await {
                    tracing::warn!(error = %error, "failed to persist update state on shutdown");
                }
            }
        });
    }
}

fn is_empty_message(message: &grammers_client::message::Message) -> bool {
    matches!(message.raw, grammers_client::tl::enums::Message::Empty(_))
}

mod account_ops;
#[macro_use]
mod calls;
mod comments;
mod community;
mod history;
mod impl_backend;
#[cfg(feature = "video-thumbnails")]
mod local_video_thumb;
mod media;
mod news;
mod raw_convert;
mod search;
mod search_raw;
mod shared_media;
mod thumbnails;
mod tools;

pub(super) fn invocation_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::from(CoreError::from_message(error.to_string()))
}

pub(super) fn anyhow_error(error: anyhow::Error) -> ApiError {
    ApiError::from(CoreError::from_message(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_peer_matches_account_id() {
        let backend = GrammersBackend::new(
            "777",
            12345,
            "0123456789abcdef0123456789abcdef",
            PathBuf::from("session"),
            SessionOptions::default(),
        );
        assert!(backend.is_self_peer(PeerId(777)));
        assert!(!backend.is_self_peer(PeerId(778)));
    }
}
