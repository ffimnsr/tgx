use std::path::Path;

use super::*;

impl GrammersBackend {
    pub(super) async fn fetch_media_thumbnail(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: &str,
    ) -> Result<Option<u64>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let messages = client
            .get_messages_by_id(peer_ref, &[message_id.0])
            .await
            .map_err(invocation_error)?;
        let Some(message) = messages.into_iter().flatten().next() else {
            return Ok(None);
        };
        let Some(media) = message.media() else {
            return Ok(None);
        };
        let thumbs = match media {
            grammers_client::media::Media::Photo(photo) => photo.thumbs(),
            grammers_client::media::Media::Document(document) => document.thumbs(),
            grammers_client::media::Media::Sticker(sticker) => sticker.document.thumbs(),
            _ => Vec::new(),
        };
        let Some(thumb) = thumbs
            .into_iter()
            .filter(|thumb| {
                !matches!(thumb, PhotoSize::Empty(_) | PhotoSize::Path(_)) && thumb.size() > 0
            })
            .max_by_key(PhotoSize::size)
        else {
            return Ok(None);
        };
        if let Some(parent) = Path::new(target_path).parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| ApiError::Media(error.to_string()))?;
        }
        let part_path = format!("{target_path}.part");
        client
            .download_media(&thumb, &part_path)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
        let size = tokio::fs::metadata(&part_path)
            .await
            .map(|meta| meta.len())
            .unwrap_or(0);
        if size == 0 {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Ok(None);
        }
        tokio::fs::rename(&part_path, target_path)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
        Ok(Some(size))
    }
}
