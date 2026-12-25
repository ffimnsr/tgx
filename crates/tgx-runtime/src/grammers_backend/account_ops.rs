//! Existing account/profile/session and media helper implementations moved
//! out of `impl_backend.rs` to keep that file below the 1K LOC threshold.

use tgx_core::api::ApiError;
use tgx_core::model::{Folder, FolderId, Message, MessageId, Peer, PeerId};

use super::*;

impl GrammersBackend {
    pub(super) async fn update_profile_impl(
        &self,
        first_name: Option<String>,
        last_name: Option<String>,
        bio: Option<String>,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        tgx_core::api::raw_tl::update_profile(&client, first_name, last_name, bio, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)
    }

    pub(super) async fn load_sessions_impl(&self) -> Result<Vec<SessionInfo>, ApiError> {
        let client = self.client().await?;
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
    }

    pub(super) async fn terminate_session_impl(&self, session_id: String) -> Result<(), ApiError> {
        let hash = session_id
            .parse::<i64>()
            .map_err(|_| ApiError::NotFound("session not found".to_string()))?;
        let client = self.client().await?;
        tgx_core::api::raw_tl::reset_authorization(&client, hash, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        Ok(())
    }

    pub(super) async fn load_folders_impl(&self) -> Result<Vec<Folder>, ApiError> {
        let client = self.client().await?;
        tgx_core::api::raw_tl::get_folders(&client, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)
    }

    pub(super) async fn set_folder_peer_impl(
        &self,
        folder_id: FolderId,
        peer_id: PeerId,
        include: bool,
    ) -> Result<Vec<Folder>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        tgx_core::api::raw_tl::set_folder_peer(
            &client,
            folder_id,
            peer_id,
            peer_ref,
            include,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)
    }

    pub(super) async fn search_global_impl(&self, query: String) -> Result<Vec<Message>, ApiError> {
        let client = self.client().await?;
        let mut iter = client.search_all_messages().query(&query);
        let mut messages = Vec::new();
        while let Some(message) = iter.next().await.map_err(invocation_error)? {
            messages.push(convert_message(&message));
            if messages.len() >= 50 {
                break;
            }
        }
        Ok(messages)
    }

    pub(super) async fn search_in_chat_impl(
        &self,
        peer_id: PeerId,
        query: String,
    ) -> Result<Vec<Message>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let mut iter = client.search_messages(peer_ref).query(&query);
        let mut messages = Vec::new();
        while let Some(message) = iter.next().await.map_err(invocation_error)? {
            messages.push(convert_message(&message));
            if messages.len() >= 50 {
                break;
            }
        }
        Ok(messages)
    }

    pub(super) async fn load_self_impl(&self) -> Result<Peer, ApiError> {
        let client = self.client().await?;
        let me = client.get_me().await.map_err(invocation_error)?;
        let mut peer = convert_user(&me);
        let avatar_dir = avatar_cache_dir();
        let photo_id = user_photo_id(&me);
        if let Some(cached) = cached_avatar_path(&avatar_dir, peer.id, photo_id) {
            peer.avatar_ref = Some(cached);
        } else if let Some(pid) = photo_id {
            let target = avatar_file_path(&avatar_dir, peer.id, pid);
            let grammers_peer = GrammersPeer::User(me);
            if let Ok(Some(chat_photo)) = grammers_peer.photo(false).await {
                spawn_avatar_downloads(
                    client,
                    self.inner.updates_tx.clone(),
                    self.inner.avatar_in_flight.clone(),
                    vec![AvatarDownloadJob {
                        peer: peer.clone(),
                        photo: chat_photo,
                        target,
                    }],
                );
            }
        }
        Ok(peer)
    }

    pub(super) async fn send_typing_impl(&self, peer_id: PeerId) -> Result<(), ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        client
            .action(peer_ref)
            .oneshot(grammers_client::tl::types::SendMessageTypingAction {})
            .await
            .map_err(invocation_error)?;
        Ok(())
    }

    pub(super) async fn stream_media_chunk_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        limit: u32,
    ) -> Result<tgx_core::api::raw_tl_stream::StreamChunk, ApiError> {
        use tgx_core::api::raw_tl_stream::{fetch_media_chunk_at, resolve_media_file_location};

        let _permit = self
            .inner
            .stream_semaphore
            .acquire()
            .await
            .map_err(|_| ApiError::Internal("stream limiter closed".to_string()))?;

        let client = self.client().await?;
        let key = (peer_id.0, message_id.0);
        let source = {
            let mut cached = self.inner.stream_locations.lock().await;
            match cached.get(&key).cloned() {
                Some(source) => source,
                None => {
                    let peer_ref = self.resolve_peer_ref(peer_id).await?;
                    let source =
                        resolve_media_file_location(&client, peer_ref, message_id, REQUEST_TIMEOUT)
                            .await
                            .map_err(anyhow_error)?;
                    cached.insert(key, source.clone());
                    source
                }
            }
        };

        let result =
            fetch_media_chunk_at(&client, &source, offset, limit as usize, REQUEST_TIMEOUT).await;
        match result {
            Ok(chunk) => Ok(chunk),
            Err(error) if is_file_reference_error(&error) => {
                self.inner.stream_locations.lock().await.remove(&key);
                let peer_ref = self.resolve_peer_ref(peer_id).await?;
                let refreshed =
                    resolve_media_file_location(&client, peer_ref, message_id, REQUEST_TIMEOUT)
                        .await
                        .map_err(anyhow_error)?;
                let chunk = fetch_media_chunk_at(
                    &client,
                    &refreshed,
                    offset,
                    limit as usize,
                    REQUEST_TIMEOUT,
                )
                .await
                .map_err(anyhow_error)?;
                self.inner
                    .stream_locations
                    .lock()
                    .await
                    .insert(key, refreshed);
                Ok(chunk)
            }
            Err(error) => Err(anyhow_error(error)),
        }
    }
}

fn is_file_reference_error(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}").to_ascii_uppercase();
    text.contains("FILE_REFERENCE") || text.contains("FILE_ID_INVALID")
}
