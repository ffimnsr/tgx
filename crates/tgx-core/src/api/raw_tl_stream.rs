//! Raw TL adapter for progressive chunked media streaming via `upload.getFile`
//! (TD-415).

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use grammers_client::media::Media as GrammersMedia;
use grammers_client::tl;
use grammers_client::{Client, InvocationError};
use grammers_session::types::PeerRef;

use crate::model::MessageId;
use crate::timeout::run_request;

/// Default Telegram-aligned streaming chunk size (256 KiB; divides 1 MiB and
/// is a multiple of 4 KiB as required by `upload.getFile`).
pub const MEDIA_STREAM_CHUNK_SIZE: usize = 256 * 1024;
const MIN_ALIGN: u64 = 4096;
const MAX_CHUNK_SIZE: usize = 1024 * 1024;

/// Resolved document location for range streaming. Cached by callers so
/// sequential chunk requests do not re-fetch message metadata every time.
#[derive(Debug, Clone)]
pub struct MediaFileLocation {
    pub location: tl::enums::InputFileLocation,
    pub dc_id: i32,
    pub total_size: Option<u64>,
}

/// A single byte range fetched via `upload.getFile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamChunk {
    pub offset: u64,
    pub bytes: Vec<u8>,
    pub total_size: Option<u64>,
    pub eof: bool,
}

/// Align an arbitrary byte offset down to the nearest `chunk_size` boundary
/// (always a multiple of 4 KiB).
pub fn align_stream_offset(offset: u64, chunk_size: usize) -> u64 {
    let step = (chunk_size as u64).max(MIN_ALIGN);
    let aligned_step = (step / MIN_ALIGN) * MIN_ALIGN;
    (offset / aligned_step) * aligned_step
}

/// Normalize a requested limit into a valid Telegram `upload.getFile` chunk size
/// (power-of-two multiple of 4 KiB up to 1 MiB).
pub fn normalize_stream_limit(limit: usize) -> usize {
    let clamped = limit.clamp(MIN_ALIGN as usize, MAX_CHUNK_SIZE);
    let mut size = MIN_ALIGN as usize;
    while size * 2 <= clamped {
        size *= 2;
    }
    size
}

/// Resolve the document file location of a message once so subsequent chunks
/// can be fetched directly without an extra `getMessages` request.
pub async fn resolve_media_file_location(
    client: &Client,
    peer_ref: PeerRef,
    message_id: MessageId,
    timeout: Option<Duration>,
) -> Result<MediaFileLocation> {
    let messages = run_request(
        timeout,
        "Media lookup timed out",
        client.get_messages_by_id(peer_ref, &[message_id.0]),
    )
    .await
    .context("Failed to look up message for media streaming")??;

    let message = messages
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| anyhow!("Message {} not found for streaming", message_id))?;

    let media = message
        .media()
        .ok_or_else(|| anyhow!("Message {} has no streamable media", message_id))?;

    match media {
        GrammersMedia::Document(doc) => {
            let Some(tl::enums::Document::Document(raw_doc)) = doc.raw.document else {
                return Err(anyhow!("Document payload is empty"));
            };
            let location = tl::enums::InputFileLocation::InputDocumentFileLocation(
                tl::types::InputDocumentFileLocation {
                    id: raw_doc.id,
                    access_hash: raw_doc.access_hash,
                    file_reference: raw_doc.file_reference,
                    thumb_size: String::new(),
                },
            );
            Ok(MediaFileLocation {
                location,
                dc_id: raw_doc.dc_id,
                total_size: u64::try_from(raw_doc.size).ok(),
            })
        }
        _ => Err(anyhow!("Media type does not support range streaming")),
    }
}

/// Fetch one aligned byte range using an already resolved file location.
pub async fn fetch_media_chunk_at(
    client: &Client,
    source: &MediaFileLocation,
    offset: u64,
    limit: usize,
    timeout: Option<Duration>,
) -> Result<StreamChunk> {
    let aligned_limit = normalize_stream_limit(limit);
    let aligned_offset = (offset / MIN_ALIGN) * MIN_ALIGN;

    let req = tl::functions::upload::GetFile {
        precise: true,
        cdn_supported: false,
        location: source.location.clone(),
        offset: i64::try_from(aligned_offset).context("Stream offset overflow")?,
        limit: aligned_limit as i32,
    };

    let mut dc_id = source.dc_id;
    let mut req = req;
    let response = loop {
        match run_request(
            timeout,
            "Media chunk request timed out",
            client.invoke_in_dc(dc_id, &req),
        )
        .await
        .context("Failed to fetch media stream chunk")?
        {
            Ok(response) => break response,
            Err(InvocationError::Rpc(error)) if error.name == "AUTH_KEY_UNREGISTERED" => {
                import_authorization(client, dc_id, timeout).await?;
                continue;
            }
            Err(InvocationError::Rpc(error)) if error.code == 303 => {
                let Some(next_dc) = error.value else {
                    return Err(anyhow!("FILE_MIGRATE error without target DC"));
                };
                dc_id = next_dc as i32;
                req = tl::functions::upload::GetFile {
                    precise: true,
                    cdn_supported: false,
                    location: source.location.clone(),
                    offset: i64::try_from(aligned_offset).context("Stream offset overflow")?,
                    limit: aligned_limit as i32,
                };
                continue;
            }
            Err(error) => return Err(error.into()),
        }
    };

    let bytes = match response {
        tl::enums::upload::File::File(f) => f.bytes,
        tl::enums::upload::File::CdnRedirect(_) => {
            return Err(anyhow!(
                "CDN redirect is not supported for direct streaming"
            ));
        }
    };

    let total_size = source.total_size;
    let eof = bytes.len() < aligned_limit
        || total_size
            .is_some_and(|total| aligned_offset.saturating_add(bytes.len() as u64) >= total);

    Ok(StreamChunk {
        offset: aligned_offset,
        bytes,
        total_size,
        eof,
    })
}

async fn import_authorization(
    client: &Client,
    target_dc_id: i32,
    timeout: Option<Duration>,
) -> Result<()> {
    let exported = run_request(
        timeout,
        "Authorization export timed out",
        client.invoke(&tl::functions::auth::ExportAuthorization {
            dc_id: target_dc_id,
        }),
    )
    .await
    .context("Failed to export authorization")??;
    let tl::enums::auth::ExportedAuthorization::Authorization(auth) = exported;
    run_request(
        timeout,
        "Authorization import timed out",
        client.invoke_in_dc(
            target_dc_id,
            &tl::functions::auth::ImportAuthorization {
                id: auth.id,
                bytes: auth.bytes,
            },
        ),
    )
    .await
    .context("Failed to import authorization")??;
    Ok(())
}

/// Fetch one aligned byte range for the document attached to `message_id`.
pub async fn fetch_media_chunk(
    client: &Client,
    peer_ref: PeerRef,
    message_id: MessageId,
    offset: u64,
    limit: usize,
    timeout: Option<Duration>,
) -> Result<StreamChunk> {
    let source = resolve_media_file_location(client, peer_ref, message_id, timeout).await?;
    fetch_media_chunk_at(client, &source, offset, limit, timeout).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_offsets_and_normalizes_chunk_limits() {
        assert_eq!(align_stream_offset(0, MEDIA_STREAM_CHUNK_SIZE), 0);
        assert_eq!(align_stream_offset(1024, MEDIA_STREAM_CHUNK_SIZE), 0);
        assert_eq!(
            align_stream_offset(300_000, MEDIA_STREAM_CHUNK_SIZE),
            MEDIA_STREAM_CHUNK_SIZE as u64
        );
        assert_eq!(normalize_stream_limit(100), 4096);
        assert_eq!(normalize_stream_limit(200_000), 131_072);
        assert_eq!(normalize_stream_limit(MEDIA_STREAM_CHUNK_SIZE), 262_144);
        assert_eq!(normalize_stream_limit(10 * 1024 * 1024), 1024 * 1024);
    }
}
