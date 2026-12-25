//! Media and message mutation operations for the grammers backend.

use std::sync::Arc;

use grammers_client::media::{Downloadable, InputAudio};
use grammers_client::message::InputMessage;

use super::*;
use crate::backend::DownloadProgressCallback;
use crate::download_engine::{download_segmented, is_file_reference_error, RangeFetcher};
use tgx_core::api::raw_tl_stream::{
    fetch_media_chunk_at, media_file_location, resolve_media_file_location, MediaFileLocation,
};

struct GrammersRangeFetcher {
    client: Client,
    source: MediaFileLocation,
}

impl RangeFetcher for GrammersRangeFetcher {
    fn fetch(
        &self,
        offset: u64,
        limit: usize,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, ApiError>> + Send>>
    {
        let client = self.client.clone();
        let source = self.source.clone();
        Box::pin(async move {
            let chunk = fetch_media_chunk_at(&client, &source, offset, limit, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            if chunk.offset != offset {
                return Err(ApiError::Media(format!(
                    "media range returned offset {} for requested offset {offset}",
                    chunk.offset
                )));
            }
            Ok(chunk.bytes)
        })
    }
}

impl GrammersBackend {
    pub(super) async fn send_media_impl(
        &self,
        peer_id: PeerId,
        media_path: String,
        caption: Option<String>,
    ) -> Result<Message, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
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
    }

    pub(super) async fn send_voice_impl(
        &self,
        peer_id: PeerId,
        path: String,
        duration_secs: u32,
        waveform: Vec<u8>,
    ) -> Result<Message, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let uploaded = client
            .upload_file(&path)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
        let waveform = tgx_core::model::VoiceWaveform::from_telegram_bytes(&waveform);
        let audio = InputAudio::new(uploaded)
            .mime_type("audio/ogg")
            .voice(true)
            .duration(Duration::from_secs(duration_secs.max(1) as u64))
            .waveform(Some(waveform.to_telegram_bytes()));
        let message = client
            .send_message(peer_ref, InputMessage::new().media(audio))
            .await
            .map_err(invocation_error)?;
        Ok(convert_message(&message))
    }

    pub(super) async fn download_media_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> Result<Option<u64>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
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
    }

    pub(super) async fn download_media_file_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
        progress: DownloadProgressCallback,
    ) -> Result<Option<u64>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let target = std::path::PathBuf::from(&target_path);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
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
        let media = message
            .media()
            .ok_or_else(|| ApiError::Media("message has no downloadable media".to_string()))?;
        let key = (peer_id.0, message_id.0);
        let source = match media_file_location(&media) {
            Ok(source) => Some(source),
            Err(_) => self.inner.stream_locations.lock().await.get(&key).cloned(),
        };
        let Some(source) = source else {
            return self
                .download_media_file_fallback(&message, &target_path, &progress)
                .await;
        };
        self.inner
            .stream_locations
            .lock()
            .await
            .insert(key, source.clone());

        let (total_size, source) = match source.total_size {
            Some(size) => (size, source),
            None => {
                return self
                    .download_media_file_fallback(&message, &target_path, &progress)
                    .await;
            }
        };
        let first = download_segmented(
            &target,
            total_size,
            Arc::new(GrammersRangeFetcher {
                client: client.clone(),
                source: source.clone(),
            }),
            Arc::clone(&progress),
        )
        .await;
        let size = match first {
            Ok(size) => size,
            Err(error) if is_file_reference_error(&error) => {
                self.inner.stream_locations.lock().await.remove(&key);
                let refreshed =
                    resolve_media_file_location(&client, peer_ref, message_id, REQUEST_TIMEOUT)
                        .await
                        .map_err(anyhow_error)?;
                let refreshed_size = refreshed.total_size.ok_or_else(|| {
                    ApiError::Media("refreshed media has no known size".to_string())
                })?;
                let size = download_segmented(
                    &target,
                    refreshed_size,
                    Arc::new(GrammersRangeFetcher {
                        client: client.clone(),
                        source: refreshed.clone(),
                    }),
                    Arc::clone(&progress),
                )
                .await?;
                self.inner
                    .stream_locations
                    .lock()
                    .await
                    .insert(key, refreshed);
                size
            }
            Err(error) => return Err(error),
        };
        progress(size, Some(size));
        Ok(Some(size))
    }

    async fn download_media_file_fallback(
        &self,
        message: &grammers_client::message::Message,
        target_path: &str,
        progress: &DownloadProgressCallback,
    ) -> Result<Option<u64>, ApiError> {
        let known_size = message
            .media()
            .and_then(|media| Downloadable::size(&media))
            .and_then(|size| u64::try_from(size).ok());
        progress(0, known_size);
        message
            .download_media(target_path)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
        let size = tokio::fs::metadata(target_path)
            .await
            .ok()
            .map(|meta| meta.len());
        progress(size.unwrap_or(0), size.or(known_size));
        Ok(size)
    }

    pub(super) async fn download_media_thumbnail_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: String,
    ) -> Result<Option<u64>, ApiError> {
        self.fetch_media_thumbnail(peer_id, message_id, &target_path)
            .await
    }

    pub(super) async fn upload_file_impl(
        &self,
        peer_id: PeerId,
        path: String,
    ) -> Result<Message, ApiError> {
        self.send_media_impl(peer_id, path, None).await
    }

    pub(super) async fn send_album_impl(
        &self,
        peer_id: PeerId,
        media_paths: Vec<String>,
    ) -> Result<Vec<Message>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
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
    }

    pub(super) async fn edit_message_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        text: String,
    ) -> Result<Message, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        client
            .edit_message(
                peer_ref,
                message_id.0,
                InputMessage::new().text(text).link_preview(false),
            )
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
    }

    pub(super) async fn delete_messages_impl(
        &self,
        peer_id: PeerId,
        message_ids: Vec<MessageId>,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let ids: Vec<i32> = message_ids.into_iter().map(|id| id.0).collect();
        client
            .delete_messages(peer_ref, &ids)
            .await
            .map_err(invocation_error)?;
        Ok(())
    }

    pub(super) async fn forward_messages_impl(
        &self,
        from_peer: PeerId,
        to_peer: PeerId,
        message_ids: Vec<MessageId>,
    ) -> Result<Vec<Message>, ApiError> {
        let client = self.client().await?;
        let from_ref = self.resolve_peer_ref(from_peer).await?;
        let to_ref = self.resolve_peer_ref(to_peer).await?;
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
    }
}
