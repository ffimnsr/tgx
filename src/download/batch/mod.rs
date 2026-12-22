//! Batch download orchestration: input parsing (text/CSV/JSONL), streaming
//! input, job scheduling, checkpointing, and manifest replay.
//!
//! Batch input is now streamed rather than buffered entirely in memory: a
//! background task reads and parses the source file or stdin line-by-line and
//! sends parsed [`BatchEntry`] items through a bounded channel.  Downloads
//! begin as soon as the first entries arrive, so large stdin/file jobs no
//! longer stall waiting for the full input to be read.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::fs;
use tokio::io::{self, AsyncBufReadExt, AsyncRead, BufReader};
use tokio::task::JoinSet;

use super::client::{DownloadCaches, ResilientClient};
use super::resolver::MessageSelectorArgs;
use super::transfer::{download_one, SingleDownloadRequest};
use super::types::{
    BatchFailureMode, BatchInputFormat, CaptionSidecarFormat, CollisionPolicy, MediaVariant,
    OutputLayout, RetryConfig, TimeoutConfig,
};
use crate::link::parse_link;
use crate::manifest::{
    append_manifest_record, open_manifest_writer, read_manifest_records, ManifestRecord,
};

// ── batch source types ─────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum BatchSource {
    File(PathBuf),
    Stdin,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BatchLineRange {
    from_line: Option<usize>,
    to_line: Option<usize>,
}

impl BatchLineRange {
    pub(crate) fn new(from_line: Option<usize>, to_line: Option<usize>) -> Result<Self> {
        if matches!(from_line, Some(0)) {
            bail!("--from-line must be at least 1");
        }
        if matches!(to_line, Some(0)) {
            bail!("--to-line must be at least 1");
        }

        Ok(Self { from_line, to_line })
    }

    pub(crate) fn contains(self, line_number: usize) -> bool {
        if self.from_line.is_some_and(|from| line_number < from) {
            return false;
        }
        if self.to_line.is_some_and(|to| line_number > to) {
            return false;
        }
        true
    }

    fn past_end(self, line_number: usize) -> bool {
        self.to_line.is_some_and(|to| line_number > to)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BatchEntry {
    pub(crate) line_number: usize,
    pub(crate) link: String,
}

pub(crate) struct BatchContext {
    pub(crate) source: BatchSource,
    pub(crate) out_dir: PathBuf,
    pub(crate) include_comments: bool,
    pub(crate) collision: CollisionPolicy,
    pub(crate) retry: RetryConfig,
    pub(crate) jobs: usize,
    pub(crate) input_format: BatchInputFormat,
    pub(crate) failure_mode: BatchFailureMode,
    pub(crate) max_failures: Option<usize>,
    pub(crate) line_range: BatchLineRange,
    pub(crate) checkpoint: PathBuf,
    pub(crate) dry_run: bool,
    pub(crate) success_hook: Option<String>,
    pub(crate) failure_hook: Option<String>,
    pub(crate) archive_path: Option<PathBuf>,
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
    pub(crate) no_album: bool,
}

pub(crate) struct ManifestReplayContext {
    pub(crate) manifest_path: PathBuf,
    pub(crate) out_dir: PathBuf,
    pub(crate) include_comments: bool,
    pub(crate) collision: CollisionPolicy,
    pub(crate) retry: RetryConfig,
    pub(crate) jobs: usize,
    pub(crate) failure_mode: BatchFailureMode,
    pub(crate) max_failures: Option<usize>,
    pub(crate) checkpoint: PathBuf,
    pub(crate) dry_run: bool,
    pub(crate) success_hook: Option<String>,
    pub(crate) failure_hook: Option<String>,
    pub(crate) archive_path: Option<PathBuf>,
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
    pub(crate) no_album: bool,
}

pub(crate) struct LinkJobContext<'a> {
    client: &'a Arc<ResilientClient>,
    entries: tokio::sync::mpsc::Receiver<Result<BatchEntry>>,
    out_dir: &'a Path,
    include_comments: bool,
    collision: CollisionPolicy,
    retry: RetryConfig,
    jobs: usize,
    failure_mode: BatchFailureMode,
    max_failures: Option<usize>,
    checkpoint_path: &'a Path,
    dry_run: bool,
    success_hook: Option<&'a str>,
    failure_hook: Option<&'a str>,
    archive_path: Option<&'a Path>,
    media_variant: MediaVariant,
    name_template: Option<&'a str>,
    output_layout: OutputLayout,
    metadata_sidecar: bool,
    caption_sidecar: Option<CaptionSidecarFormat>,
    hash: bool,
    redownload_on_mismatch: bool,
    print_path_only: bool,
    parallel_chunks: usize,
    keep_partial: bool,
    timeouts: TimeoutConfig,
    no_album: bool,
    caches: Arc<DownloadCaches>,
    shutdown: Arc<AtomicBool>,
}

#[derive(Debug)]
pub(crate) struct BatchTaskResult {
    line_number: usize,
    link: String,
    result: Result<Value>,
}

pub(crate) struct BatchResultContext<'a> {
    _checkpoint_path: &'a Path,
    writer: &'a mut fs::File,
    success_count: &'a mut usize,
    failure_count: &'a mut usize,
    dry_run: bool,
    success_hook: Option<&'a str>,
    failure_hook: Option<&'a str>,
    archive_path: Option<&'a Path>,
}

// ── batch source helpers ───────────────────────────────────────────────────────

pub(crate) fn resolve_batch_source(
    args: &super::types::DownloadArgs,
) -> Result<Option<BatchSource>> {
    if let Some(path) = &args.file_list {
        return Ok(Some(if path == Path::new("-") {
            BatchSource::Stdin
        } else {
            BatchSource::File(path.clone())
        }));
    }

    if args.link.is_none()
        && args.peer.is_none()
        && args.msg_id.is_none()
        && args.retry_from.is_none()
        && !std::io::stdin().is_terminal()
    {
        return Ok(Some(BatchSource::Stdin));
    }

    Ok(None)
}

pub(crate) fn checkpoint_path_for_batch_source(
    source: &BatchSource,
    override_path: Option<PathBuf>,
) -> PathBuf {
    if let Some(path) = override_path {
        return path;
    }

    match source {
        BatchSource::File(path) => checkpoint_path_for(path, None),
        BatchSource::Stdin => PathBuf::from("stdin.checkpoint.jsonl"),
    }
}

pub(crate) fn normalize_link_key(link: &str) -> String {
    use crate::link::ParsedLink;
    match parse_link(link.trim()) {
        Ok(ParsedLink::Username { username, msg_id }) => {
            format!("username:{}:{}", username.to_ascii_lowercase(), msg_id)
        }
        Ok(ParsedLink::Channel { channel_id, msg_id }) => {
            format!("channel:{}:{}", channel_id, msg_id)
        }
        Err(_) => link.trim().to_string(),
    }
}

pub(crate) fn checkpoint_path_for(list_path: &Path, override_path: Option<PathBuf>) -> PathBuf {
    if let Some(path) = override_path {
        return path;
    }

    let base_name = list_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "batch".to_string());
    list_path.with_file_name(format!("{}.checkpoint.jsonl", base_name))
}

mod input;
mod jobs;

pub(crate) use input::*;
pub(crate) use jobs::*;

// ── batch run-level entry points ───────────────────────────────────────────────

/// Run batch downloads, streaming source input rather than loading it all into
/// memory.
///
/// Channel and peer references are cached across entries in shared thread-safe
/// memory.  No upfront prefetch is performed; individual downloads fetch and
/// cache their own messages, so large batches start immediately.
pub(crate) async fn run_batch_downloads(
    client: &Arc<ResilientClient>,
    ctx: BatchContext,
    shutdown: Arc<AtomicBool>,
    caches: Arc<DownloadCaches>,
) -> Result<()> {
    let entries_rx = spawn_batch_entry_stream(ctx.source, ctx.input_format, ctx.line_range);

    run_link_jobs(LinkJobContext {
        client,
        entries: entries_rx,
        out_dir: &ctx.out_dir,
        include_comments: ctx.include_comments,
        collision: ctx.collision,
        retry: ctx.retry,
        jobs: ctx.jobs,
        failure_mode: ctx.failure_mode,
        max_failures: ctx.max_failures,
        checkpoint_path: &ctx.checkpoint,
        dry_run: ctx.dry_run,
        success_hook: ctx.success_hook.as_deref(),
        failure_hook: ctx.failure_hook.as_deref(),
        archive_path: ctx.archive_path.as_deref(),
        media_variant: ctx.media_variant,
        name_template: ctx.name_template.as_deref(),
        output_layout: ctx.output_layout,
        metadata_sidecar: ctx.metadata_sidecar,
        caption_sidecar: ctx.caption_sidecar,
        hash: ctx.hash,
        redownload_on_mismatch: ctx.redownload_on_mismatch,
        print_path_only: ctx.print_path_only,
        parallel_chunks: ctx.parallel_chunks,
        keep_partial: ctx.keep_partial,
        timeouts: ctx.timeouts,
        no_album: ctx.no_album,
        caches,
        shutdown,
    })
    .await
}

pub(crate) async fn run_manifest_replay(
    client: &Arc<ResilientClient>,
    ctx: ManifestReplayContext,
    shutdown: Arc<AtomicBool>,
    caches: Arc<DownloadCaches>,
) -> Result<()> {
    let entries = load_failed_links(&ctx.manifest_path).await?;
    if entries.is_empty() {
        crate::output::write_command_output(
            "download",
            json!({
                "status": "completed",
                "mode": "retry-from",
                "succeeded": 0,
                "skipped": 0,
                "checkpoint_skipped": 0,
                "failed": 0,
                "checkpoint": ctx.checkpoint.display().to_string(),
                "source_manifest": ctx.manifest_path.display().to_string(),
                "message": "No failed links found in manifest",
            }),
        )?;
        return Ok(());
    }

    let entries_rx = vec_to_entry_receiver(entries);

    run_link_jobs(LinkJobContext {
        client,
        entries: entries_rx,
        out_dir: &ctx.out_dir,
        include_comments: ctx.include_comments,
        collision: ctx.collision,
        retry: ctx.retry,
        jobs: ctx.jobs,
        failure_mode: ctx.failure_mode,
        max_failures: ctx.max_failures,
        checkpoint_path: &ctx.checkpoint,
        dry_run: ctx.dry_run,
        success_hook: ctx.success_hook.as_deref(),
        failure_hook: ctx.failure_hook.as_deref(),
        archive_path: ctx.archive_path.as_deref(),
        media_variant: ctx.media_variant,
        name_template: ctx.name_template.as_deref(),
        output_layout: ctx.output_layout,
        metadata_sidecar: ctx.metadata_sidecar,
        caption_sidecar: ctx.caption_sidecar,
        hash: ctx.hash,
        redownload_on_mismatch: ctx.redownload_on_mismatch,
        print_path_only: ctx.print_path_only,
        parallel_chunks: ctx.parallel_chunks,
        keep_partial: ctx.keep_partial,
        timeouts: ctx.timeouts,
        no_album: ctx.no_album,
        caches,
        shutdown,
    })
    .await
}

// ── tests ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_csv_batch_entries_with_header() {
        let entries = parse_csv_batch_entries(
            &[
                SourceLine {
                    line_number: 1,
                    text: "link,label".to_string(),
                },
                SourceLine {
                    line_number: 2,
                    text: "https://t.me/example/1,first".to_string(),
                },
                SourceLine {
                    line_number: 3,
                    text: "https://t.me/example/2,second".to_string(),
                },
            ],
            BatchLineRange::new(None, None).unwrap(),
        )
        .unwrap();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].line_number, 2);
        assert_eq!(entries[0].link, "https://t.me/example/1");
        assert_eq!(entries[1].line_number, 3);
        assert_eq!(entries[1].link, "https://t.me/example/2");
    }

    #[test]
    fn test_parse_jsonl_batch_entries() {
        let entries = parse_jsonl_batch_entries(
            &[
                SourceLine {
                    line_number: 1,
                    text: "\"https://t.me/example/1\"".to_string(),
                },
                SourceLine {
                    line_number: 2,
                    text: "{\"link\":\"https://t.me/example/2\"}".to_string(),
                },
            ],
            BatchLineRange::new(None, None).unwrap(),
        )
        .unwrap();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].link, "https://t.me/example/1");
        assert_eq!(entries[1].link, "https://t.me/example/2");
    }

    #[test]
    fn test_parse_text_batch_entries_respects_line_range() {
        let entries = parse_text_batch_entries(
            &[
                SourceLine {
                    line_number: 1,
                    text: "# comment".to_string(),
                },
                SourceLine {
                    line_number: 2,
                    text: "https://t.me/example/1".to_string(),
                },
                SourceLine {
                    line_number: 3,
                    text: "https://t.me/example/2".to_string(),
                },
            ],
            BatchLineRange::new(Some(3), Some(3)).unwrap(),
        );

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].line_number, 3);
        assert_eq!(entries[0].link, "https://t.me/example/2");
    }

    #[test]
    fn test_should_stop_batch() {
        assert!(should_stop_batch(BatchFailureMode::FailFast, None, 1));
        assert!(should_stop_batch(
            BatchFailureMode::ContinueOnError,
            Some(2),
            2
        ));
        assert!(!should_stop_batch(
            BatchFailureMode::ContinueOnError,
            Some(2),
            1
        ));
    }

    #[test]
    fn test_checkpoint_path_derivation() {
        assert_eq!(
            checkpoint_path_for(Path::new("/tmp/links.txt"), None),
            PathBuf::from("/tmp/links.txt.checkpoint.jsonl")
        );
    }

    #[tokio::test]
    async fn test_load_completed_links() {
        let path = std::env::temp_dir().join(format!(
            "tgx-checkpoint-{}-{}.jsonl",
            std::process::id(),
            crate::output::unix_timestamp()
        ));
        let mut file = open_manifest_writer(&path).await.unwrap();
        append_manifest_record(
            &mut file,
            &ManifestRecord {
                index: 1,
                link: "https://t.me/example/1".to_string(),
                status: "downloaded".to_string(),
                file: Some("/tmp/out.mp4".to_string()),
                error: None,
                timestamp_unix: crate::output::unix_timestamp(),
                canonical_source_link: None,
            },
        )
        .await
        .unwrap();
        append_manifest_record(
            &mut file,
            &ManifestRecord {
                index: 2,
                link: "https://t.me/example/2".to_string(),
                status: "failed".to_string(),
                file: None,
                error: Some("boom".to_string()),
                timestamp_unix: crate::output::unix_timestamp(),
                canonical_source_link: None,
            },
        )
        .await
        .unwrap();

        let links = load_completed_links(&path).await.unwrap();
        assert!(links.contains(&normalize_link_key("https://t.me/example/1")));
        assert!(!links.contains(&normalize_link_key("https://t.me/example/2")));

        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn test_load_failed_links() {
        let path = std::env::temp_dir().join(format!(
            "tgx-failed-links-{}-{}.jsonl",
            std::process::id(),
            crate::output::unix_timestamp()
        ));
        let mut file = open_manifest_writer(&path).await.unwrap();
        append_manifest_record(
            &mut file,
            &ManifestRecord {
                index: 1,
                link: "https://t.me/example/1".to_string(),
                status: "downloaded".to_string(),
                file: Some("/tmp/out.mp4".to_string()),
                error: None,
                timestamp_unix: crate::output::unix_timestamp(),
                canonical_source_link: None,
            },
        )
        .await
        .unwrap();
        append_manifest_record(
            &mut file,
            &ManifestRecord {
                index: 2,
                link: "https://t.me/example/2".to_string(),
                status: "failed".to_string(),
                file: None,
                error: Some("boom".to_string()),
                timestamp_unix: crate::output::unix_timestamp(),
                canonical_source_link: None,
            },
        )
        .await
        .unwrap();

        let links = load_failed_links(&path).await.unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].line_number, 1);
        assert_eq!(links[0].link, "https://t.me/example/2");

        let _ = std::fs::remove_file(path);
    }
}
