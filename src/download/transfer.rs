//! Media download I/O: streaming, parallel chunks, collision handling, sidecars,
//! file naming and output-path resolution.

use anyhow::{bail, Context, Result};
use grammers_client::media::Document;
use grammers_client::message::Message;
use grammers_client::Client;
use indicatif::ProgressBar;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tokio::fs;

use super::client::ResilientClient;
use super::describe::{canonical_source_link, describe_peer};
use super::resolver::{
    fetch_messages_with_retry, refetch_message, warn_about_ambiguous_selector, MessageSelectorArgs,
};
use super::retry::is_file_reference_error;
use super::transfer_path::{
    collision_policy_name, inspect_output_collision, partial_download_path, resolve_download_target,
};
use super::transfer_stream::stream_download_verified;
use super::types::{
    CaptionSidecarFormat, CollisionPolicy, MediaVariant, OutputLayout, RetryConfig, TimeoutConfig,
};

pub(crate) const DOWNLOAD_CHUNK_SIZE: i32 = 128 * 1024;
pub(crate) const MAX_PARALLEL_CHUNK_SIZE: i32 = 512 * 1024;
pub(crate) const PARALLEL_DOWNLOAD_THRESHOLD: u64 = 10 * 1024 * 1024;
/// Telegram file references can expire during very long transfers, so allow a
/// few refresh-and-resume cycles per item before giving up.
const MAX_REFERENCE_REFRESHES: u32 = 5;

// ── request struct ─────────────────────────────────────────────────────────────

#[derive(Clone)]
pub(crate) struct SingleDownloadRequest {
    pub(crate) selector: MessageSelectorArgs,
    pub(crate) out_dir: PathBuf,
    pub(crate) collision: CollisionPolicy,
    pub(crate) retry: RetryConfig,
    pub(crate) dry_run: bool,
    pub(crate) media_variant: MediaVariant,
    pub(crate) name_template: Option<String>,
    pub(crate) output_layout: OutputLayout,
    pub(crate) metadata_sidecar: bool,
    pub(crate) caption_sidecar: Option<CaptionSidecarFormat>,
    pub(crate) hash: bool,
    pub(crate) redownload_on_mismatch: bool,
    pub(crate) print_path_only: bool,
    pub(crate) parallel_chunks: usize,
    pub(crate) keep_partial: bool,
    pub(crate) timeouts: TimeoutConfig,
    pub(crate) continue_on_error: bool,
}

// ── media types ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct ResolvedDownloadTarget {
    pub(crate) out_path: PathBuf,
    pub(crate) filename: String,
    pub(crate) media_type: String,
    pub(crate) mime_type: String,
    pub(crate) expected_size: u64,
    pub(crate) canonical_source_link: Option<String>,
    pub(crate) grouped_id: Option<i64>,
    pub(crate) caption: String,
    pub(crate) metadata: Value,
}

#[derive(Debug, Clone)]
pub(crate) enum DownloadSource {
    Document(Document),
    Photo(grammers_client::media::Photo),
}

impl DownloadSource {
    pub(crate) fn expected_size(&self) -> u64 {
        match self {
            Self::Document(doc) => doc.size().unwrap_or(0) as u64,
            Self::Photo(photo) => photo.size().unwrap_or(0) as u64,
        }
    }

    pub(crate) fn mime_type(&self) -> String {
        match self {
            Self::Document(doc) => doc
                .mime_type()
                .unwrap_or("application/octet-stream")
                .to_string(),
            Self::Photo(_) => "image/jpeg".to_string(),
        }
    }

    pub(crate) fn media_type(&self) -> &'static str {
        match self {
            Self::Document(_) => "document",
            Self::Photo(_) => "photo",
        }
    }
}

pub(crate) enum DownloadOutcome {
    Downloaded { resumed: bool },
    SkippedExisting,
}

pub(crate) enum PreparedDownload {
    Ready {
        file: fs::File,
        initial_bytes: u64,
        resumed: bool,
    },
    SkippedExisting,
}

pub(crate) struct StreamDownloadConfig {
    pub(crate) msg_id: i32,
    pub(crate) total_bytes: u64,
    pub(crate) collision: CollisionPolicy,
    pub(crate) retry: RetryConfig,
    pub(crate) parallel_chunks: usize,
    pub(crate) keep_partial: bool,
    pub(crate) request_timeout: Option<Duration>,
}

pub(crate) struct ParallelDownloadContext<'a, D> {
    pub(crate) client: Client,
    pub(crate) downloadable: D,
    pub(crate) file: fs::File,
    pub(crate) out_path: &'a Path,
    pub(crate) temp_path: &'a Path,
    pub(crate) total_bytes: u64,
    pub(crate) retry: RetryConfig,
    pub(crate) parallel_chunks: usize,
    pub(crate) keep_partial: bool,
    pub(crate) request_timeout: Option<Duration>,
    pub(crate) pb: ProgressBar,
    pub(crate) shutdown: &'a AtomicBool,
}

pub(crate) struct ParallelChunkResult {
    pub(crate) offset: u64,
    pub(crate) bytes: Vec<u8>,
    pub(crate) retry_count: u32,
    pub(crate) last_backoff: Option<Duration>,
}

// ── download entry point ───────────────────────────────────────────────────────

pub(crate) async fn download_one(
    client: &ResilientClient,
    request: &SingleDownloadRequest,
    shutdown: &AtomicBool,
    caches: &super::client::DownloadCaches,
) -> Result<Value> {
    let operation = async {
        warn_about_ambiguous_selector(&request.selector);
        let messages = fetch_messages_with_retry(
            client,
            &request.selector,
            request.retry,
            request.timeouts,
            caches,
        )
        .await?;
        if request.dry_run {
            plan_download(&messages, request).await
        } else {
            download_media(client, &messages, request, shutdown).await
        }
    };

    let result = if let Some(timeout) = request.timeouts.item_timeout {
        tokio::time::timeout(timeout, operation)
            .await
            .context("Per-item timeout exceeded")
            .and_then(|result| result)
    } else {
        operation.await
    };

    result.map_err(super::retry::hint_invalid_session)
}

pub(crate) async fn download_media(
    client: &ResilientClient,
    messages: &[Message],
    request: &SingleDownloadRequest,
    shutdown: &AtomicBool,
) -> Result<Value> {
    let mut items = Vec::new();
    let mut first_error: Option<anyhow::Error> = None;

    for message in messages {
        let resolved = match resolve_download_target(request, message).await {
            Ok(res) => res,
            Err(e) => {
                let e = super::retry::hint_invalid_session(e);
                if request.continue_on_error {
                    crate::output::stderrln(format!(
                        "Download error for message #{}: {:#}",
                        message.id(),
                        e
                    ));
                    items.push(json!({
                        "status": "failed",
                        "message_id": message.id(),
                        "peer_id": message.peer_id().bot_api_dialog_id(),
                        "canonical_source_link": canonical_source_link(message),
                        "error": format!("{:#}", e),
                    }));
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                    continue;
                } else {
                    return Err(e);
                }
            }
        };

        let Some((target, mut source)) = resolved else {
            continue;
        };

        let mut reference_refreshes = 0u32;
        let mut retry_request: Option<SingleDownloadRequest> = None;
        let outcome_result = loop {
            let active_request = retry_request.as_ref().unwrap_or(request);
            let result = match &source {
                DownloadSource::Document(doc) => {
                    stream_download_verified(
                        client,
                        doc,
                        &target,
                        active_request,
                        message.id(),
                        shutdown,
                    )
                    .await
                }
                DownloadSource::Photo(photo) => {
                    stream_download_verified(
                        client,
                        photo,
                        &target,
                        active_request,
                        message.id(),
                        shutdown,
                    )
                    .await
                }
            };

            match result {
                Ok(outcome) => break Ok(outcome),
                Err(error)
                    if reference_refreshes < MAX_REFERENCE_REFRESHES
                        && is_file_reference_error(&error.to_string()) =>
                {
                    reference_refreshes += 1;
                    match refetch_message(client, message, request.timeouts).await {
                        Ok(fresh_message) => {
                            match resolve_download_target(active_request, &fresh_message).await {
                                Ok(Some((_, fresh_source))) => {
                                    crate::output::stderrln(format!(
                                        "Media reference expired for message #{}; refreshed it and resuming.",
                                        message.id()
                                    ));
                                    // A preallocated parallel partial cannot be resumed safely.
                                    if request.parallel_chunks > 1 {
                                        let partial = partial_download_path(&target.out_path);
                                        let _ = fs::remove_file(&partial).await;
                                    }
                                    // Retries resume our partial even if the user's collision
                                    // policy would normally reject an existing temp file.
                                    let mut next_request = request.clone();
                                    if matches!(next_request.collision, CollisionPolicy::Error) {
                                        next_request.collision = CollisionPolicy::Resume;
                                    }
                                    retry_request = Some(next_request);
                                    source = fresh_source;
                                    continue;
                                }
                                Ok(None) => break Err(error),
                                Err(refresh_error) => {
                                    crate::output::stderrln(format!(
                                        "Failed to refresh media for message #{}: {:#}",
                                        message.id(),
                                        refresh_error
                                    ));
                                    break Err(error);
                                }
                            }
                        }
                        Err(refresh_error) => {
                            crate::output::stderrln(format!(
                                "Failed to refresh media for message #{}: {:#}",
                                message.id(),
                                refresh_error
                            ));
                            break Err(error);
                        }
                    }
                }
                Err(error) => break Err(error),
            }
        };

        let outcome = match outcome_result {
            Ok(outcome) => outcome,
            Err(e) => {
                let e = super::retry::hint_invalid_session(e);
                if request.continue_on_error {
                    crate::output::stderrln(format!(
                        "Download error for '{}': {:#}",
                        target.out_path.display(),
                        e
                    ));
                    items.push(json!({
                        "status": "failed",
                        "message_id": message.id(),
                        "peer_id": message.peer_id().bot_api_dialog_id(),
                        "canonical_source_link": target.canonical_source_link,
                        "file": target.out_path.display().to_string(),
                        "filename": target.filename,
                        "error": format!("{:#}", e),
                    }));
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                    continue;
                } else {
                    return Err(e);
                }
            }
        };

        let mut item = download_result_value(
            message,
            &target.out_path,
            target.filename.clone(),
            &target.mime_type,
            target.expected_size,
            outcome,
        );
        augment_item_result(&mut item, &target, message, request).await?;
        items.push(item);
    }

    if !items.is_empty()
        && items
            .iter()
            .all(|item| item.get("status").and_then(Value::as_str) == Some("failed"))
    {
        if let Some(err) = first_error {
            return Err(err);
        }
    }

    summarize_download_items(items, request)
}

pub(crate) async fn plan_download(
    messages: &[Message],
    request: &SingleDownloadRequest,
) -> Result<Value> {
    let mut items = Vec::new();
    for message in messages {
        let Some((target, _source)) = resolve_download_target(request, message).await? else {
            continue;
        };
        let collision_result =
            inspect_output_collision(&target.out_path, request.collision).await?;
        items.push(json!({
            "status": "planned",
            "message_id": message.id(),
            "peer_id": message.peer_id().bot_api_dialog_id(),
            "canonical_source_link": target.canonical_source_link,
            "file": target.out_path.display().to_string(),
            "filename": target.filename,
            "mime_type": target.mime_type,
            "size": target.expected_size,
            "media_type": target.media_type,
            "grouped_id": target.grouped_id,
            "collision_policy": collision_policy_name(request.collision),
            "collision_result": collision_result,
            "dry_run": true,
        }));
    }

    summarize_download_items(items, request)
}

// ── download result helpers ────────────────────────────────────────────────────

pub(crate) fn download_result_value(
    message: &Message,
    out_path: &Path,
    filename: String,
    mime_type: &str,
    expected_size: u64,
    outcome: DownloadOutcome,
) -> Value {
    let actual_size = std::fs::metadata(out_path)
        .map(|meta| meta.len())
        .unwrap_or(expected_size);
    let status = match outcome {
        DownloadOutcome::Downloaded { .. } => "downloaded",
        DownloadOutcome::SkippedExisting => "skipped",
    };
    let resumed = matches!(outcome, DownloadOutcome::Downloaded { resumed: true });

    json!({
        "status": status,
        "file": out_path.display().to_string(),
        "filename": filename,
        "size": actual_size,
        "mime_type": mime_type,
        "message_id": message.id(),
        "peer_id": message.peer_id().bot_api_dialog_id(),
        "canonical_source_link": canonical_source_link(message),
        "resumed": resumed,
    })
}

async fn augment_item_result(
    item: &mut Value,
    target: &ResolvedDownloadTarget,
    message: &Message,
    request: &SingleDownloadRequest,
) -> Result<()> {
    if let Some(object) = item.as_object_mut() {
        object.insert(
            "media_type".to_string(),
            Value::String(target.media_type.clone()),
        );
        object.insert(
            "grouped_id".to_string(),
            target.grouped_id.map(Value::from).unwrap_or(Value::Null),
        );
    }

    if request.hash && item.get("status").and_then(Value::as_str) == Some("downloaded") {
        let sha256 = sha256_file(&target.out_path)?;
        item.as_object_mut()
            .context("download result must be an object")?
            .insert("sha256".to_string(), Value::String(sha256));
    }

    if request.metadata_sidecar {
        let metadata_path = write_metadata_sidecar(target, message, item).await?;
        item.as_object_mut()
            .context("download result must be an object")?
            .insert(
                "metadata_sidecar".to_string(),
                Value::String(metadata_path.display().to_string()),
            );
    }

    if let Some(format) = request.caption_sidecar {
        if !target.caption.is_empty() {
            let caption_path = write_caption_sidecar(target, format).await?;
            item.as_object_mut()
                .context("download result must be an object")?
                .insert(
                    "caption_sidecar".to_string(),
                    Value::String(caption_path.display().to_string()),
                );
        }
    }
    Ok(())
}

pub(crate) fn summarize_download_items(
    items: Vec<Value>,
    request: &SingleDownloadRequest,
) -> Result<Value> {
    if items.is_empty() {
        bail!("No downloadable media matched the selected media variant");
    }

    let first_non_failed = items
        .iter()
        .find(|item| item.get("status").and_then(Value::as_str) != Some("failed"))
        .unwrap_or(&items[0])
        .clone();

    let all_statuses: Vec<&str> = items
        .iter()
        .filter_map(|item| item.get("status").and_then(Value::as_str))
        .collect();
    let status = if all_statuses.iter().all(|s| *s == "planned") {
        "planned"
    } else if all_statuses.iter().all(|s| *s == "skipped") {
        "skipped"
    } else if all_statuses.iter().all(|s| *s == "failed") {
        "failed"
    } else if all_statuses.contains(&"failed") {
        "partial"
    } else {
        "downloaded"
    };
    let files: Vec<Value> = items
        .iter()
        .filter(|item| item.get("status").and_then(Value::as_str) != Some("failed"))
        .filter_map(|item| item.get("file").cloned())
        .collect();

    let mut summary = json!({
        "status": status,
        "item_count": items.len(),
        "files": files,
        "items": items,
        "print_path_only": request.print_path_only,
    });

    if let Some(object) = summary.as_object_mut() {
        for key in [
            "file",
            "filename",
            "mime_type",
            "message_id",
            "peer_id",
            "canonical_source_link",
            "grouped_id",
        ] {
            if let Some(value) = first_non_failed.get(key).cloned() {
                object.insert(key.to_string(), value);
            }
        }
    }

    Ok(summary)
}

// ── sidecar helpers ────────────────────────────────────────────────────────────

async fn write_metadata_sidecar(
    target: &ResolvedDownloadTarget,
    message: &Message,
    item: &Value,
) -> Result<PathBuf> {
    let path = sidecar_path(&target.out_path, "json");
    let metadata = json!({
        "message_id": message.id(),
        "peer_id": message.peer_id().bot_api_dialog_id(),
        "grouped_id": message.grouped_id(),
        "chat": message.peer().map(describe_peer),
        "sender": message.sender().map(describe_peer),
        "date": message.date().to_rfc3339(),
        "caption": message.text(),
        "mime_type": target.mime_type,
        "media_type": target.media_type,
        "source_link": target.canonical_source_link,
        "file": target.out_path.display().to_string(),
        "filename": target.filename,
        "result": item,
        "message": target.metadata.clone(),
    });
    fs::write(&path, serde_json::to_vec_pretty(&metadata)?)
        .await
        .with_context(|| format!("Failed to write metadata sidecar '{}'", path.display()))?;
    Ok(path)
}

async fn write_caption_sidecar(
    target: &ResolvedDownloadTarget,
    format: CaptionSidecarFormat,
) -> Result<PathBuf> {
    let (path, bytes) = match format {
        CaptionSidecarFormat::Txt => (
            sidecar_path(&target.out_path, "txt"),
            target.caption.as_bytes().to_vec(),
        ),
        CaptionSidecarFormat::Json => (
            sidecar_path(&target.out_path, "caption.json"),
            serde_json::to_vec_pretty(&json!({
                "caption": target.caption,
                "file": target.out_path.display().to_string(),
                "source_link": target.canonical_source_link,
            }))?,
        ),
    };
    fs::write(&path, bytes)
        .await
        .with_context(|| format!("Failed to write caption sidecar '{}'", path.display()))?;
    Ok(path)
}

fn sidecar_path(out_path: &Path, suffix: &str) -> PathBuf {
    let file_name = out_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download");
    out_path.with_file_name(format!("{}.{}", file_name, suffix))
}

fn sha256_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Failed to read '{}' for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

// ── tests ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::transfer_path::{
        choose_suffix_output_path, is_windows_reserved_name, mime_to_ext, safe_output_path,
        sanitize_filename,
    };

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("foo/bar.mp4"), "bar.mp4");
        assert_eq!(sanitize_filename("normal.mkv"), "normal.mkv");
        assert_eq!(sanitize_filename("a:b*c?d"), "a_b_c_d");
        assert_eq!(sanitize_filename("..\\..\\CON .txt"), "_CON.txt");
        assert_eq!(sanitize_filename(" trailing . "), "trailing");
    }

    #[test]
    fn test_mime_to_ext() {
        assert_eq!(mime_to_ext("video/mp4"), ".mp4");
        assert_eq!(mime_to_ext("audio/mpeg"), ".mp3");
        assert_eq!(mime_to_ext("unknown/type"), "");
    }

    #[test]
    fn test_partial_download_path() {
        let path = Path::new("/tmp/video.mp4");
        assert_eq!(
            partial_download_path(path),
            PathBuf::from("/tmp/video.mp4.part")
        );
    }

    #[test]
    fn test_sidecar_path_appends_suffix_to_filename() {
        let path = Path::new("/tmp/video.mp4");
        assert_eq!(
            sidecar_path(path, "json"),
            PathBuf::from("/tmp/video.mp4.json")
        );
        assert_eq!(
            sidecar_path(path, "caption.json"),
            PathBuf::from("/tmp/video.mp4.caption.json")
        );
    }

    #[tokio::test]
    async fn test_choose_suffix_output_path_picks_next_available_name() {
        let base = std::env::temp_dir().join(format!(
            "tgx-suffix-{}-{}",
            std::process::id(),
            crate::output::unix_timestamp()
        ));
        std::fs::create_dir_all(&base).unwrap();

        let path = base.join("video.mp4");
        let path_1 = base.join("video (1).mp4");
        let path_2_part = partial_download_path(&base.join("video (2).mp4"));
        std::fs::write(&path, b"done").unwrap();
        std::fs::write(&path_1, b"done").unwrap();
        std::fs::write(&path_2_part, b"partial").unwrap();

        let candidate = choose_suffix_output_path(&path).await.unwrap();
        assert_eq!(candidate, base.join("video (3).mp4"));

        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path_1);
        let _ = std::fs::remove_file(path_2_part);
        let _ = std::fs::remove_dir(base);
    }

    #[test]
    fn test_safe_output_path_stays_in_output_dir() {
        let out_dir = Path::new("/tmp/downloads");
        let path = safe_output_path(out_dir, "../../secret.txt").unwrap();
        assert_eq!(path, PathBuf::from("/tmp/downloads/secret.txt"));
    }

    #[test]
    fn test_windows_reserved_name_detection() {
        assert!(is_windows_reserved_name("CON"));
        assert!(is_windows_reserved_name("lpt1"));
        assert!(!is_windows_reserved_name("video"));
    }

    #[tokio::test]
    async fn test_inspect_output_collision() {
        let base = std::env::temp_dir().join(format!(
            "tgx-collision-{}-{}",
            std::process::id(),
            crate::output::unix_timestamp()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let out_path = base.join("video.mp4");
        let part_path = partial_download_path(&out_path);

        std::fs::write(&part_path, b"partial").unwrap();
        assert_eq!(
            inspect_output_collision(&out_path, CollisionPolicy::Resume)
                .await
                .unwrap(),
            "resume-partial-file"
        );

        std::fs::remove_file(&part_path).unwrap();
        std::fs::write(&out_path, b"done").unwrap();
        assert_eq!(
            inspect_output_collision(&out_path, CollisionPolicy::SkipExisting)
                .await
                .unwrap(),
            "skip-existing-file"
        );
        assert_eq!(
            inspect_output_collision(&out_path, CollisionPolicy::SuffixExisting)
                .await
                .unwrap(),
            "suffix-existing-file"
        );

        let _ = std::fs::remove_file(out_path);
        let _ = std::fs::remove_dir(base);
    }
    #[test]
    fn test_summarize_download_items_partial_and_failed() {
        let request = SingleDownloadRequest {
            selector: MessageSelectorArgs {
                link: None,
                peer: None,
                msg_id: None,
                include_comments: false,
                no_album: false,
            },
            out_dir: PathBuf::from("downloads"),
            collision: CollisionPolicy::Error,
            retry: RetryConfig::default(),
            dry_run: false,
            media_variant: MediaVariant::Auto,
            name_template: None,
            output_layout: OutputLayout::Flat,
            metadata_sidecar: false,
            caption_sidecar: None,
            hash: false,
            redownload_on_mismatch: false,
            print_path_only: false,
            parallel_chunks: 1,
            keep_partial: false,
            timeouts: TimeoutConfig::default(),
            continue_on_error: true,
        };

        let items = vec![
            json!({
                "status": "downloaded",
                "file": "downloads/item1.mp4",
                "filename": "item1.mp4",
                "message_id": 100,
            }),
            json!({
                "status": "failed",
                "file": "downloads/item2.mp4",
                "filename": "item2.mp4",
                "message_id": 101,
                "error": "LOCATION_INVALID",
            }),
        ];

        let summary = summarize_download_items(items, &request).unwrap();
        assert_eq!(summary["status"], "partial");
        assert_eq!(summary["item_count"], 2);
        let files = summary["files"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], "downloads/item1.mp4");
        assert_eq!(summary["file"], "downloads/item1.mp4");
    }
}
