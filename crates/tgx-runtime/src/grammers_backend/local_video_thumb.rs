//! Local first-frame thumbnail extraction for video documents that Telegram
//! stores without server-side thumbnails (for example `.mkv` sent as a file).
//!
//! Telegram only attaches `thumbs` to documents it classified as video during
//! upload. Files uploaded as plain documents keep `video/x-matroska` MIME and
//! no `DocumentAttributeVideo` / `thumbs`, so chat previews stay empty forever.
//! Fetch a small leading prefix through the existing range streaming API and
//! let GStreamer decode its first frame into a cached JPEG.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use grammers_client::media::{Document, Media};
use grammers_client::message::Message;
use grammers_client::Client;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use tgx_core::api::raw_tl_stream::{
    fetch_media_chunk_at, media_file_location, MEDIA_STREAM_CHUNK_SIZE,
};

use super::{anyhow_error, REQUEST_TIMEOUT};
use tgx_core::api::ApiError;

/// Bound total prefix traffic per thumbnail attempt. First frames of streamable
/// containers (Matroska/WebM) normally decode from the first chunk.
const MAX_LOCAL_THUMB_PREFIX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LOCAL_THUMB_PREFIX_ATTEMPTS: usize = 3;
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(8);
const JPEG_QUALITY: i32 = 85;

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "webm", "mp4", "m4v", "mov", "avi", "flv", "3gp", "ts", "mts", "m2ts", "mpg", "mpeg",
    "ogv", "wmv",
];

static GST_INIT: OnceLock<Result<(), String>> = OnceLock::new();
static PREFIX_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn ensure_gst_initialized() -> Result<(), String> {
    GST_INIT
        .get_or_init(|| gst::init().map_err(|error| format!("GStreamer init failed: {error}")))
        .clone()
}

fn extension_is_video(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

/// True when a document has video-like metadata even though Telegram attached
/// no thumbnail to preview.
pub(super) fn is_local_video_thumbnail_candidate(media: &Media) -> bool {
    let Media::Document(Document { raw }) = media else {
        return false;
    };
    let Some(grammers_client::tl::enums::Document::Document(document)) = &raw.document else {
        return false;
    };
    let mime_video = document
        .mime_type
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("video/"));
    let named_video = document.attributes.iter().any(|attribute| {
        matches!(
            attribute,
            grammers_client::tl::enums::DocumentAttribute::Filename(filename)
                if extension_is_video(&filename.file_name)
        )
    });
    mime_video || named_video
}

/// Generate a JPEG thumbnail from the first decodable frame of a remote video
/// document. Returns `Ok(None)` when the document is not video-like, the prefix
/// is not decodable (for example codec plugins are missing), or the first frame
/// is not present in the bounded prefix.
pub(super) async fn generate_local_video_thumbnail(
    client: &Client,
    message: &Message,
    target_path: &str,
) -> Result<Option<u64>, ApiError> {
    let Some(media) = message.media() else {
        return Ok(None);
    };
    if !is_local_video_thumbnail_candidate(&media) {
        return Ok(None);
    }
    let location = media_file_location(&media).map_err(anyhow_error)?;
    if let Some(parent) = Path::new(target_path).parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| ApiError::Media(error.to_string()))?;
    }

    let prefix_path = PathBuf::from(format!(
        "{target_path}.video_prefix.{}.{}",
        std::process::id(),
        PREFIX_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut prefix = Vec::new();
    let mut next_offset = 0u64;
    let mut eof = false;
    let mut attempts = 0usize;

    loop {
        if prefix.len() >= MAX_LOCAL_THUMB_PREFIX_BYTES || eof {
            break;
        }
        let remaining_budget = MAX_LOCAL_THUMB_PREFIX_BYTES.saturating_sub(prefix.len());
        let limit = if attempts == 0 {
            MEDIA_STREAM_CHUNK_SIZE
        } else {
            remaining_budget
        }
        .min(remaining_budget)
        .max(1);
        let chunk = match fetch_media_chunk_at(
            client,
            &location,
            next_offset,
            limit,
            REQUEST_TIMEOUT,
        )
        .await
        {
            Ok(chunk) => chunk,
            Err(error) => {
                let _ = tokio::fs::remove_file(&prefix_path).await;
                return Err(ApiError::Media(error.to_string()));
            }
        };
        if chunk.bytes.is_empty() {
            break;
        }
        if chunk.offset > prefix.len() as u64 {
            break;
        }
        let overlap = (prefix.len() as u64 - chunk.offset) as usize;
        if overlap < chunk.bytes.len() {
            prefix.extend_from_slice(&chunk.bytes[overlap..]);
        }
        next_offset = chunk.offset.saturating_add(chunk.bytes.len() as u64);
        eof = chunk.eof;

        if tokio::fs::write(&prefix_path, &prefix).await.is_err() {
            break;
        }
        let source = prefix_path.clone();
        let extracted =
            tokio::task::spawn_blocking(move || extract_first_frame_jpeg(&source, EXTRACT_TIMEOUT))
                .await
                .unwrap_or_else(|error| Err(format!("thumbnail worker failed: {error}")));

        match extracted {
            Ok(Some(jpeg)) if !jpeg.is_empty() => {
                let result = write_thumbnail_file(target_path, &jpeg).await;
                let _ = tokio::fs::remove_file(&prefix_path).await;
                return result.map(Some);
            }
            Ok(Some(_)) | Ok(None) => {}
            Err(error) => {
                tracing::debug!(error = %error, "local video thumbnail extraction failed");
                let _ = tokio::fs::remove_file(&prefix_path).await;
                return Ok(None);
            }
        }

        attempts += 1;
        if attempts >= MAX_LOCAL_THUMB_PREFIX_ATTEMPTS {
            break;
        }
    }

    let _ = tokio::fs::remove_file(&prefix_path).await;
    Ok(None)
}

async fn write_thumbnail_file(target_path: &str, bytes: &[u8]) -> Result<u64, ApiError> {
    let part_path = format!("{target_path}.part");
    tokio::fs::write(&part_path, bytes)
        .await
        .map_err(|error| ApiError::Media(error.to_string()))?;
    tokio::fs::rename(&part_path, target_path)
        .await
        .map_err(|error| ApiError::Media(error.to_string()))?;
    Ok(bytes.len() as u64)
}

fn file_path_to_uri(path: &Path) -> Result<String, String> {
    let raw = path
        .to_str()
        .ok_or_else(|| "video prefix path is not valid UTF-8".to_string())?;
    let mut encoded = String::with_capacity(raw.len() + 8);
    encoded.push_str("file://");
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            other => {
                use std::fmt::Write;
                let _ = write!(encoded, "%{other:02X}");
            }
        }
    }
    Ok(encoded)
}

fn build_jpeg_sink(appsink: &gst_app::AppSink) -> Result<gst::Element, String> {
    let bin = gst::Bin::new();
    let convert = gst::ElementFactory::make("videoconvert")
        .build()
        .map_err(|error| format!("videoconvert unavailable: {error}"))?;
    let scale = gst::ElementFactory::make("videoscale")
        .property("add-borders", false)
        .build()
        .map_err(|error| format!("videoscale unavailable: {error}"))?;
    let caps = gst::Caps::builder("video/x-raw")
        .field("width", gst::IntRange::new(1, 800))
        .field("height", gst::IntRange::new(1, 800))
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build();
    let capsfilter = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
        .map_err(|error| format!("capsfilter unavailable: {error}"))?;
    let encoder = gst::ElementFactory::make("jpegenc")
        .property("quality", JPEG_QUALITY)
        .build()
        .map_err(|error| format!("jpegenc unavailable: {error}"))?;
    let sink: gst::Element = appsink.clone().upcast();
    bin.add_many([&convert, &scale, &capsfilter, &encoder, &sink])
        .map_err(|error| format!("failed to populate JPEG sink bin: {error}"))?;
    gst::Element::link_many([&convert, &scale, &capsfilter, &encoder, &sink])
        .map_err(|error| format!("failed to link JPEG sink bin: {error}"))?;
    let Some(sink_pad) = convert.static_pad("sink") else {
        return Err("videoconvert has no sink pad".to_string());
    };
    let ghost = gst::GhostPad::with_target(&sink_pad)
        .map_err(|error| format!("failed to create thumbnail sink pad: {error}"))?;
    bin.add_pad(&ghost)
        .map_err(|error| format!("failed to attach thumbnail sink pad: {error}"))?;
    Ok(bin.upcast())
}

fn extract_first_frame_jpeg(
    prefix_path: &Path,
    timeout: Duration,
) -> Result<Option<Vec<u8>>, String> {
    ensure_gst_initialized()?;
    let uri = file_path_to_uri(prefix_path)?;
    let playbin = gst::ElementFactory::make("playbin")
        .property("uri", uri)
        .build()
        .map_err(|error| format!("failed to construct GStreamer playbin: {error}"))?;
    let appsink = gst_app::AppSink::builder()
        .caps(&gst::Caps::builder("image/jpeg").build())
        .drop(true)
        .max_buffers(1)
        .sync(false)
        .build();
    let video_sink = build_jpeg_sink(&appsink)?;
    playbin.set_property("video-sink", &video_sink);
    if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
        playbin.set_property("audio-sink", &fakesink);
    }
    playbin
        .set_state(gst::State::Playing)
        .map_err(|error| format!("failed to start GStreamer thumbnail pipeline: {error:?}"))?;

    let bus = playbin.bus();
    let deadline = Instant::now() + timeout;
    let mut frame = None;
    let mut failure = None;
    loop {
        if let Some(sample) = appsink.try_pull_sample(gst::ClockTime::from_mseconds(100)) {
            if let Some(buffer) = sample.buffer() {
                if let Ok(map) = buffer.map_readable() {
                    frame = Some(map.as_slice().to_vec());
                    break;
                }
            }
        }
        if let Some(bus) = &bus {
            while let Some(message) = bus.pop() {
                match message.view() {
                    gst::MessageView::Error(error) => {
                        failure = Some(error.error().to_string());
                        break;
                    }
                    gst::MessageView::Eos(_) => {
                        failure = Some("end of stream before first frame".to_string());
                        break;
                    }
                    _ => {}
                }
            }
        }
        if failure.is_some() || appsink.is_eos() || Instant::now() >= deadline {
            break;
        }
    }
    let _ = playbin.set_state(gst::State::Null);

    if let Some(frame) = frame {
        Ok(Some(frame))
    } else {
        if let Some(error) = failure {
            tracing::debug!(error = %error, "local video thumbnail could not decode a frame");
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document_media(mime_type: &str, file_name: &str) -> Media {
        let document = grammers_client::tl::types::Document {
            id: 1,
            access_hash: 1,
            file_reference: Vec::new(),
            date: 0,
            mime_type: mime_type.to_string(),
            size: 1,
            thumbs: None,
            video_thumbs: None,
            dc_id: 1,
            attributes: vec![grammers_client::tl::enums::DocumentAttribute::Filename(
                grammers_client::tl::types::DocumentAttributeFilename {
                    file_name: file_name.to_string(),
                },
            )],
        };
        Media::from_raw(grammers_client::tl::enums::MessageMedia::Document(
            grammers_client::tl::types::MessageMediaDocument {
                nopremium: false,
                spoiler: false,
                video: false,
                round: false,
                voice: false,
                document: Some(grammers_client::tl::enums::Document::Document(document)),
                alt_documents: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            },
        ))
        .expect("document media")
    }

    #[test]
    fn detects_video_documents_by_mime_or_extension() {
        assert!(is_local_video_thumbnail_candidate(&document_media(
            "video/x-matroska",
            "clip.bin"
        )));
        assert!(is_local_video_thumbnail_candidate(&document_media(
            "application/octet-stream",
            "clip.MKV"
        )));
        assert!(!is_local_video_thumbnail_candidate(&document_media(
            "application/pdf",
            "report.pdf"
        )));
    }

    #[test]
    fn extracts_first_frame_jpeg_from_generated_video() {
        if ensure_gst_initialized().is_err() {
            return;
        }
        if gst::ElementFactory::find("matroskamux").is_none()
            || gst::ElementFactory::find("videoconvert").is_none()
            || gst::ElementFactory::find("jpegenc").is_none()
        {
            return;
        }
        let dir = tempfile::TempDir::new().unwrap();
        let video_path = dir.path().join("sample.mkv");
        let pipeline = format!(
            "videotestsrc num-buffers=2 ! video/x-raw,width=64,height=48 ! videoconvert ! matroskamux ! filesink location={}",
            video_path.display()
        );
        let Ok(pipeline) = gst::parse::launch(&pipeline) else {
            return;
        };
        let _ = pipeline.set_state(gst::State::Playing);
        let bus = pipeline.bus().expect("generated video pipeline bus");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match bus.pop_filtered(&[gst::MessageType::Eos, gst::MessageType::Error]) {
                Some(message) => match message.view() {
                    gst::MessageView::Eos(_) => break,
                    gst::MessageView::Error(error) => {
                        panic!("generated video pipeline failed: {}", error.error())
                    }
                    _ => {}
                },
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        let _ = pipeline.set_state(gst::State::Null);
        assert!(video_path.exists(), "generated video file missing");

        let jpeg = extract_first_frame_jpeg(&video_path, Duration::from_secs(5))
            .expect("extract")
            .expect("frame");
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        let dims = tgx_core::thumbnail::jpeg_dimensions(&jpeg).expect("jpeg dims");
        assert_eq!(dims, (64, 48));
    }
}
