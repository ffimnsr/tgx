use std::path::Path;

use grammers_client::media::Downloadable;
use tgx_core::thumbnail::MIN_USABLE_THUMBNAIL_DIM;

use crate::thumbnail_cache::usable_cached_thumbnail_size;

use super::*;

const THUMB_MIN_IDEAL_DIM: i32 = 320;
const THUMB_MAX_IDEAL_DIM: i32 = 800;

fn thumb_max_dim(thumb: &PhotoSize) -> Option<i32> {
    match thumb {
        PhotoSize::Size(size) => Some(size.width.max(size.height)),
        PhotoSize::Progressive(size) => Some(size.width.max(size.height)),
        PhotoSize::Cached(size) => Some(size.width.max(size.height)),
        PhotoSize::Stripped(_) | PhotoSize::Empty(_) | PhotoSize::Path(_) => None,
    }
}

/// Select the index of the best thumbnail size for chat bubbles without
/// downloading full-resolution originals (`y`/`w`, 1280–2560px) when a medium
/// preview (`m`/`x`, 320–800px) exists.
fn select_thumbnail_index(candidates: &[(Option<i32>, usize)]) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }

    // 1. Prefer the sharpest preview within the bubble-friendly 320..=800px band.
    if let Some(index) = candidates
        .iter()
        .enumerate()
        .filter_map(|(idx, (dim, size))| {
            let dim = (*dim)?;
            (THUMB_MIN_IDEAL_DIM..=THUMB_MAX_IDEAL_DIM)
                .contains(&dim)
                .then_some((dim, *size, idx))
        })
        .max_by_key(|(dim, size, _)| (*dim, *size))
        .map(|(_, _, idx)| idx)
    {
        return Some(index);
    }

    // 2. Otherwise pick the smallest preview larger than 800px (avoiding 2560px when 1280px exists).
    if let Some(index) = candidates
        .iter()
        .enumerate()
        .filter_map(|(idx, (dim, size))| {
            let dim = (*dim)?;
            (dim > THUMB_MAX_IDEAL_DIM).then_some((dim, *size, idx))
        })
        .min_by_key(|(dim, size, _)| (*dim, *size))
        .map(|(_, _, idx)| idx)
    {
        return Some(index);
    }

    // 3. Fall back to the largest smaller thumbnail (e.g. stickers, video thumbs, stripped).
    candidates
        .iter()
        .enumerate()
        .max_by_key(|(_, (dim, size))| (dim.unwrap_or(0), *size))
        .map(|(idx, _)| idx)
}

/// Select the best thumbnail size for chat bubbles without downloading
/// full-resolution originals (`y`/`w`, 1280–2560px) when a medium preview
/// (`m`/`x`, 320–800px) exists.
pub(crate) fn select_thumbnail(thumbs: Vec<PhotoSize>) -> Option<PhotoSize> {
    let mut candidates: Vec<PhotoSize> = thumbs
        .into_iter()
        .filter(|thumb| {
            !matches!(thumb, PhotoSize::Empty(_) | PhotoSize::Path(_)) && thumb.size() > 0
        })
        .collect();
    let specs: Vec<(Option<i32>, usize)> = candidates
        .iter()
        .map(|thumb| (thumb_max_dim(thumb), thumb.size()))
        .collect();
    let index = select_thumbnail_index(&specs)?;
    Some(candidates.swap_remove(index))
}

fn ranked_thumbnail_candidates(thumbs: Vec<PhotoSize>) -> Vec<PhotoSize> {
    let mut remaining = thumbs;
    let mut ordered = Vec::new();
    while let Some(next) = select_thumbnail(remaining.clone()) {
        let Some(index) = remaining.iter().position(|candidate| candidate == &next) else {
            break;
        };
        ordered.push(remaining.remove(index));
    }
    if let Some(primary_dim) = ordered.first().and_then(thumb_max_dim) {
        ordered.retain(|thumb| thumb_max_dim(thumb).is_none_or(|dim| dim <= primary_dim));
    }
    ordered
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThumbnailCandidateKind {
    Downloadable,
    InlinePreview,
    StrippedFallback,
}

fn thumbnail_candidate_kind(thumb: &PhotoSize) -> ThumbnailCandidateKind {
    match thumb {
        PhotoSize::Size(_) | PhotoSize::Progressive(_) => ThumbnailCandidateKind::Downloadable,
        PhotoSize::Cached(size)
            if size.width.max(size.height) >= MIN_USABLE_THUMBNAIL_DIM as i32 =>
        {
            ThumbnailCandidateKind::InlinePreview
        }
        _ => ThumbnailCandidateKind::StrippedFallback,
    }
}

/// When a real downloadable preview exists, never fall back to an inline
/// stripped LQIP: return the download error so the request can retry instead
/// of persisting a blurry thumbnail that looks valid.
fn plan_thumbnail_attempts(kinds: &[ThumbnailCandidateKind]) -> Vec<usize> {
    let has_downloadable = kinds.contains(&ThumbnailCandidateKind::Downloadable);
    kinds
        .iter()
        .enumerate()
        .filter(|(_, kind)| {
            !(has_downloadable && **kind == ThumbnailCandidateKind::StrippedFallback)
        })
        .map(|(index, _)| index)
        .collect()
}

fn extract_message_thumbnails(message: &grammers_client::message::Message) -> Vec<PhotoSize> {
    let Some(media) = message.media() else {
        return Vec::new();
    };
    let thumbs = match media {
        grammers_client::media::Media::Photo(photo) => photo.thumbs(),
        grammers_client::media::Media::Document(document) => document.thumbs(),
        grammers_client::media::Media::Sticker(sticker) => sticker.document.thumbs(),
        _ => Vec::new(),
    };
    ranked_thumbnail_candidates(thumbs)
}

impl GrammersBackend {
    pub(super) fn cache_message_thumbnail(
        &self,
        peer_id: PeerId,
        message: &grammers_client::message::Message,
    ) {
        let Some(thumb) = extract_message_thumbnails(message).into_iter().next() else {
            return;
        };
        if let Ok(mut cache) = self.inner.thumb_cache.lock() {
            if cache.len() >= MAX_CACHED_THUMB_LOCATIONS {
                cache.clear();
            }
            cache.insert((peer_id.0, message.id()), thumb);
        }
    }

    pub(super) async fn fetch_media_thumbnail(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        target_path: &str,
    ) -> Result<Option<u64>, ApiError> {
        let _permit = self
            .inner
            .thumb_semaphore
            .acquire()
            .await
            .map_err(|_| ApiError::Internal("thumbnail limiter closed".to_string()))?;

        if let Some(size) = usable_cached_thumbnail_size(Path::new(target_path)).await {
            return Ok(Some(size));
        }

        let key = (peer_id.0, message_id.0);
        let cached = self
            .inner
            .thumb_cache
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned());

        let client = self.client().await?;

        if let Some(thumb) = cached {
            if thumbnail_candidate_kind(&thumb) != ThumbnailCandidateKind::StrippedFallback {
                match write_thumbnail(&client, &thumb, target_path).await {
                    Ok(Some(size)) => return Ok(Some(size)),
                    Ok(None) => {
                        if let Ok(mut cache) = self.inner.thumb_cache.lock() {
                            cache.remove(&key);
                        }
                    }
                    Err(error) if is_thumb_ref_stale(&error) => {
                        if let Ok(mut cache) = self.inner.thumb_cache.lock() {
                            cache.remove(&key);
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let messages = client
            .get_messages_by_id(peer_ref, &[message_id.0])
            .await
            .map_err(invocation_error)?;
        let Some(message) = messages.into_iter().flatten().next() else {
            return Ok(None);
        };
        if crate::grammers_backend::is_empty_message(&message) {
            self.notify_message_deleted(peer_id, message_id);
            return Ok(None);
        }
        let candidates = extract_message_thumbnails(&message);
        if candidates.is_empty() {
            return try_local_video_thumbnail(&client, &message, target_path).await;
        }
        let kinds: Vec<ThumbnailCandidateKind> =
            candidates.iter().map(thumbnail_candidate_kind).collect();
        let attempts = plan_thumbnail_attempts(&kinds);
        let mut last_error = None;
        for index in attempts {
            let thumb = &candidates[index];
            match write_thumbnail(&client, thumb, target_path).await {
                Ok(Some(size)) => {
                    if let Ok(mut cache) = self.inner.thumb_cache.lock() {
                        if cache.len() >= MAX_CACHED_THUMB_LOCATIONS {
                            cache.clear();
                        }
                        cache.insert(key, thumb.clone());
                    }
                    return Ok(Some(size));
                }
                Ok(None) => {
                    last_error = Some(ApiError::Media(
                        "thumbnail download produced an empty file".to_string(),
                    ));
                }
                Err(error) => {
                    last_error = Some(error);
                }
            }
        }
        if let Ok(Some(size)) = try_local_video_thumbnail(&client, &message, target_path).await {
            return Ok(Some(size));
        }
        Err(last_error.unwrap_or_else(|| {
            ApiError::Media("thumbnail download produced an empty file".to_string())
        }))
    }
}

#[cfg(feature = "video-thumbnails")]
async fn try_local_video_thumbnail(
    client: &Client,
    message: &grammers_client::message::Message,
    target_path: &str,
) -> Result<Option<u64>, ApiError> {
    super::local_video_thumb::generate_local_video_thumbnail(client, message, target_path).await
}

#[cfg(not(feature = "video-thumbnails"))]
async fn try_local_video_thumbnail(
    _client: &Client,
    _message: &grammers_client::message::Message,
    _target_path: &str,
) -> Result<Option<u64>, ApiError> {
    Ok(None)
}

async fn write_thumbnail(
    client: &Client,
    thumb: &PhotoSize,
    target_path: &str,
) -> Result<Option<u64>, ApiError> {
    if let Some(parent) = Path::new(target_path).parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
    }
    let part_path = format!("{target_path}.part");
    if let Some(inline_bytes) = thumb.to_data() {
        if inline_bytes.is_empty() {
            return Ok(None);
        }
        tokio::fs::write(&part_path, &inline_bytes)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
    } else {
        client
            .download_media(thumb, &part_path)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
    }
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

fn is_thumb_ref_stale(error: &ApiError) -> bool {
    let text = error.to_string().to_ascii_uppercase();
    text.contains("FILE_REFERENCE") || text.contains("FILE_ID_INVALID")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_thumbnail_prefers_medium_preview_over_full_resolution() {
        let specs = [
            (Some(100), 4_000),
            (Some(320), 18_000),
            (Some(800), 65_000),
            (Some(1280), 240_000),
            (Some(2560), 950_000),
        ];
        assert_eq!(select_thumbnail_index(&specs), Some(2));
    }

    #[test]
    fn select_thumbnail_picks_smallest_oversized_when_no_ideal_band() {
        let specs = [
            (Some(100), 4_000),
            (Some(1280), 240_000),
            (Some(2560), 950_000),
        ];
        assert_eq!(select_thumbnail_index(&specs), Some(1));
    }

    #[test]
    fn select_thumbnail_falls_back_to_largest_small_preview() {
        let specs = [(None, 900), (Some(100), 3_000), (Some(200), 9_000)];
        assert_eq!(select_thumbnail_index(&specs), Some(2));
    }

    #[test]
    fn select_thumbnail_prefers_portrait_medium_preview_over_stripped_inline() {
        let specs = [(None, 804), (Some(320), 14_430)];
        assert_eq!(select_thumbnail_index(&specs), Some(1));
    }

    #[test]
    fn attempts_skip_stripped_fallback_when_downloadable_exists() {
        let kinds = [
            ThumbnailCandidateKind::Downloadable,
            ThumbnailCandidateKind::StrippedFallback,
        ];
        assert_eq!(plan_thumbnail_attempts(&kinds), vec![0]);
    }

    #[test]
    fn attempts_keep_inline_preview_and_stripped_when_no_downloadable() {
        let kinds = [
            ThumbnailCandidateKind::InlinePreview,
            ThumbnailCandidateKind::StrippedFallback,
        ];
        assert_eq!(plan_thumbnail_attempts(&kinds), vec![0, 1]);
    }
}
