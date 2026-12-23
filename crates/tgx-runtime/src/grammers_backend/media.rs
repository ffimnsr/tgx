//! Media and message mutation operations for the grammers backend.

use super::*;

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
