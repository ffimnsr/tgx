// ── verified download orchestration ───────────────────────────────────────────

use anyhow::{bail, Context, Result};
use grammers_client::media::Downloadable;
use grammers_client::Client;
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::fs;
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt, BufWriter};
use tokio::task::JoinSet;

use super::client::{run_request, ResilientClient};
use super::retry::{is_file_reference_error, prepare_retry, retryable_delay};
use super::transfer::{
    DownloadOutcome, ParallelChunkResult, ParallelDownloadContext, PreparedDownload,
    ResolvedDownloadTarget, SingleDownloadRequest, StreamDownloadConfig, DOWNLOAD_CHUNK_SIZE,
    MAX_PARALLEL_CHUNK_SIZE, PARALLEL_DOWNLOAD_THRESHOLD,
};
use super::transfer_path::partial_download_path;
use super::types::{CollisionPolicy, RetryConfig};

pub(crate) async fn stream_download_verified<D: Downloadable + Clone + Send + Sync + 'static>(
    client: &ResilientClient,
    downloadable: &D,
    target: &ResolvedDownloadTarget,
    request: &SingleDownloadRequest,
    msg_id: i32,
    shutdown: &AtomicBool,
) -> Result<DownloadOutcome> {
    let mut redownloaded = false;
    loop {
        let outcome = stream_download(
            client,
            downloadable,
            &target.out_path,
            StreamDownloadConfig {
                msg_id,
                total_bytes: target.expected_size,
                collision: if redownloaded {
                    CollisionPolicy::Overwrite
                } else {
                    request.collision
                },
                retry: request.retry,
                parallel_chunks: request.parallel_chunks,
                keep_partial: request.keep_partial,
                request_timeout: request.timeouts.request_timeout,
            },
            shutdown,
        )
        .await?;
        match verify_size_match(&target.out_path, target.expected_size) {
            Ok(()) => return Ok(outcome),
            Err(_error) if request.redownload_on_mismatch && !redownloaded => {
                redownloaded = true;
                if fs::try_exists(&target.out_path).await.unwrap_or(false) {
                    let _ = fs::remove_file(&target.out_path).await;
                }
                let partial = partial_download_path(&target.out_path);
                if fs::try_exists(&partial).await.unwrap_or(false) {
                    let _ = fs::remove_file(&partial).await;
                }
                crate::output::stderrln(format!(
                    "Size mismatch for '{}', redownloading from scratch.",
                    target.out_path.display()
                ));
                continue;
            }
            Err(error) => return Err(error),
        }
    }
}

fn verify_size_match(out_path: &Path, expected_size: u64) -> Result<()> {
    if expected_size == 0 {
        return Ok(());
    }

    let actual_size = std::fs::metadata(out_path)
        .with_context(|| format!("Failed to inspect '{}'", out_path.display()))?
        .len();
    if actual_size != expected_size {
        bail!(
            "Downloaded file '{}' has size {} but Telegram reported {}",
            out_path.display(),
            actual_size,
            expected_size
        );
    }

    Ok(())
}

// ── stream download ────────────────────────────────────────────────────────────

async fn stream_download<D: Downloadable + Clone + Send + Sync + 'static>(
    client: &ResilientClient,
    downloadable: &D,
    out_path: &Path,
    config: StreamDownloadConfig,
    shutdown: &AtomicBool,
) -> Result<DownloadOutcome> {
    let temp_path = partial_download_path(out_path);

    let prepared = prepare_output_file(out_path, &temp_path, config.collision).await?;
    let (file, initial_bytes, resumed) = match prepared {
        PreparedDownload::Ready {
            file,
            initial_bytes,
            resumed,
        } => (file, initial_bytes, resumed),
        PreparedDownload::SkippedExisting => return Ok(DownloadOutcome::SkippedExisting),
    };
    if resumed && initial_bytes > config.total_bytes && config.total_bytes > 0 {
        bail!(
            "Partial file '{}' is larger than the expected download size.",
            temp_path.display()
        );
    }

    let pb = make_progress_bar(
        config.total_bytes,
        initial_bytes,
        config.parallel_chunks,
        config.msg_id,
    );
    update_progress_status(&pb, 0, None, config.parallel_chunks);

    if config.parallel_chunks > 1
        && config.total_bytes >= PARALLEL_DOWNLOAD_THRESHOLD
        && initial_bytes == 0
        && downloadable.to_raw_input_location().is_some()
    {
        let parallel_client = client.client().await;
        return parallel_stream_download(ParallelDownloadContext {
            client: parallel_client,
            downloadable: downloadable.clone(),
            file,
            out_path,
            temp_path: &temp_path,
            total_bytes: config.total_bytes,
            retry: config.retry,
            parallel_chunks: config.parallel_chunks,
            keep_partial: config.keep_partial,
            request_timeout: config.request_timeout,
            pb,
            shutdown,
        })
        .await;
    }

    let mut written_bytes = initial_bytes;
    let mut attempt = 0u32;
    let mut total_retry_count = 0u32;
    let mut writer = BufWriter::with_capacity(MAX_PARALLEL_CHUNK_SIZE as usize, file);
    loop {
        if shutdown.load(Ordering::SeqCst) {
            pb.abandon_with_message(format!(
                "Interrupted; kept partial download '{}'",
                temp_path.display()
            ));
            writer.flush().await.ok();
            bail!("Interrupted by Ctrl+C");
        }

        let current_client = client.client().await;
        let mut download = current_client
            .iter_download(downloadable)
            .chunk_size(DOWNLOAD_CHUNK_SIZE);
        if written_bytes > 0 {
            if written_bytes % (DOWNLOAD_CHUNK_SIZE as u64) != 0 {
                pb.abandon_with_message(format!(
                    "Partial download '{}' is misaligned and cannot be resumed safely.",
                    temp_path.display()
                ));
                bail!(
                    "Partial download '{}' is misaligned and cannot be resumed safely.",
                    temp_path.display()
                );
            }
            download = download.skip_chunks((written_bytes / DOWNLOAD_CHUNK_SIZE as u64) as i32);
        }

        loop {
            if shutdown.load(Ordering::SeqCst) {
                pb.abandon_with_message(format!(
                    "Interrupted; kept partial download '{}'",
                    temp_path.display()
                ));
                writer.flush().await.ok();
                bail!("Interrupted by Ctrl+C");
            }

            client.wait_for_pacing().await;
            match run_request(config.request_timeout, "Chunk download timed out", async {
                download
                    .next()
                    .await
                    .map_err(|error| anyhow::anyhow!("Download error: {}", error))
            })
            .await?
            {
                Ok(Some(chunk)) => {
                    writer
                        .write_all(&chunk)
                        .await
                        .with_context(|| format!("Failed to write to '{}'", temp_path.display()))?;
                    written_bytes += chunk.len() as u64;
                    pb.inc(chunk.len() as u64);
                    attempt = 0;
                    update_progress_status(&pb, total_retry_count, None, config.parallel_chunks);
                }
                Ok(None) => {
                    writer
                        .flush()
                        .await
                        .with_context(|| format!("Failed to flush '{}'", temp_path.display()))?;
                    let mut file = writer.into_inner();
                    file.flush()
                        .await
                        .with_context(|| format!("Failed to flush '{}'", temp_path.display()))?;
                    drop(file);
                    fs::rename(&temp_path, out_path).await.with_context(|| {
                        format!(
                            "Failed to move completed download from '{}' to '{}'",
                            temp_path.display(),
                            out_path.display()
                        )
                    })?;
                    pb.finish_with_message(format!("Saved to '{}'", out_path.display()));
                    return Ok(DownloadOutcome::Downloaded { resumed });
                }
                Err(error) => {
                    attempt += 1;
                    total_retry_count += 1;
                    let error = anyhow::anyhow!("Download error: {}", error);
                    if let Some(delay) = retryable_delay(&error, attempt, config.retry) {
                        writer.flush().await.ok();
                        prepare_retry(client, &error, delay).await?;
                        update_progress_status(
                            &pb,
                            total_retry_count,
                            Some(delay),
                            config.parallel_chunks,
                        );
                        if crate::output::progress_enabled() {
                            pb.println(format!(
                                "Transient download error for '{}', retrying in {} ms (attempt {}/{}).",
                                out_path.display(),
                                delay.as_millis(),
                                attempt,
                                config.retry.retries
                            ));
                        }
                        break;
                    }

                    if is_file_reference_error(&error.to_string()) {
                        // The caller refreshes the media reference and resumes; keep the partial
                        // file even when the user did not ask to keep partials.
                        pb.abandon_with_message(
                            "Media reference expired; refreshing and resuming.",
                        );
                        writer.flush().await.ok();
                        return Err(error);
                    }

                    finalize_partial_failure(&pb, &temp_path, config.keep_partial).await;
                    writer.flush().await.ok();
                    return Err(error);
                }
            }
        }
    }
}

// ── parallel download ──────────────────────────────────────────────────────────

async fn parallel_stream_download<D: Downloadable + Clone + Send + Sync + 'static>(
    ctx: ParallelDownloadContext<'_, D>,
) -> Result<DownloadOutcome> {
    let ParallelDownloadContext {
        client,
        downloadable,
        mut file,
        out_path,
        temp_path,
        total_bytes,
        retry,
        parallel_chunks,
        keep_partial,
        request_timeout,
        pb,
        shutdown,
    } = ctx;
    file.set_len(total_bytes)
        .await
        .with_context(|| format!("Failed to preallocate '{}'", temp_path.display()))?;
    file.seek(SeekFrom::Start(0))
        .await
        .with_context(|| format!("Failed to seek '{}'", temp_path.display()))?;

    let chunk_size = MAX_PARALLEL_CHUNK_SIZE as u64;
    let total_parts = total_bytes.div_ceil(chunk_size);
    let mut join_set = JoinSet::new();
    let mut next_part = 0u64;
    let mut completed_chunks: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut next_write_offset = 0u64;
    let mut total_retry_count = 0u32;

    while next_write_offset < total_bytes {
        while join_set.len() < parallel_chunks && next_part < total_parts {
            let offset = next_part * chunk_size;
            let task_client = client.clone();
            let task_downloadable = downloadable.clone();
            let task_retry = retry;
            let chunk_index = next_part as i32;
            join_set.spawn(async move {
                fetch_parallel_chunk(
                    task_client,
                    task_downloadable,
                    offset,
                    chunk_index,
                    task_retry,
                    request_timeout,
                )
                .await
            });
            next_part += 1;
        }

        if shutdown.load(Ordering::SeqCst) {
            pb.abandon_with_message(format!(
                "Interrupted; kept partial download '{}'",
                temp_path.display()
            ));
            file.flush().await.ok();
            bail!("Interrupted by Ctrl+C");
        }

        let Some(result) = join_set.join_next().await else {
            break;
        };
        let fetched = match result {
            Ok(Ok(fetched)) => fetched,
            Ok(Err(error)) => {
                finalize_partial_failure(&pb, temp_path, keep_partial).await;
                file.flush().await.ok();
                return Err(error);
            }
            Err(error) => {
                finalize_partial_failure(&pb, temp_path, keep_partial).await;
                file.flush().await.ok();
                return Err(error.into());
            }
        };
        total_retry_count += fetched.retry_count;
        update_progress_status(
            &pb,
            total_retry_count,
            fetched.last_backoff,
            parallel_chunks,
        );
        completed_chunks.insert(fetched.offset, fetched.bytes);

        while let Some(bytes) = completed_chunks.remove(&next_write_offset) {
            if file.stream_position().await? != next_write_offset {
                file.seek(SeekFrom::Start(next_write_offset)).await?;
            }
            file.write_all(&bytes)
                .await
                .with_context(|| format!("Failed to write to '{}'", temp_path.display()))?;
            next_write_offset += bytes.len() as u64;
            pb.inc(bytes.len() as u64);
        }
    }

    file.flush()
        .await
        .with_context(|| format!("Failed to flush '{}'", temp_path.display()))?;
    fs::rename(temp_path, out_path).await.with_context(|| {
        format!(
            "Failed to move completed download from '{}' to '{}'",
            temp_path.display(),
            out_path.display()
        )
    })?;
    pb.finish_with_message(format!("Saved to '{}'", out_path.display()));
    Ok(DownloadOutcome::Downloaded { resumed: false })
}

async fn fetch_parallel_chunk<D: Downloadable + Clone + Send + Sync + 'static>(
    client: Client,
    downloadable: D,
    offset: u64,
    chunk_index: i32,
    retry: RetryConfig,
    request_timeout: Option<Duration>,
) -> Result<ParallelChunkResult> {
    let mut attempt = 0u32;
    let mut retry_count = 0u32;
    let mut last_backoff = None;

    loop {
        let mut download = client
            .iter_download(&downloadable)
            .chunk_size(MAX_PARALLEL_CHUNK_SIZE)
            .skip_chunks(chunk_index);
        match run_request(request_timeout, "Parallel chunk request timed out", async {
            download
                .next()
                .await
                .map_err(|error| anyhow::anyhow!("Download error: {}", error))
        })
        .await
        {
            Ok(Ok(Some(bytes))) => {
                return Ok(ParallelChunkResult {
                    offset,
                    bytes,
                    retry_count,
                    last_backoff,
                });
            }
            Ok(Ok(None)) => {
                return Ok(ParallelChunkResult {
                    offset,
                    bytes: Vec::new(),
                    retry_count,
                    last_backoff,
                });
            }
            Ok(Err(anyhow_error)) | Err(anyhow_error) => {
                attempt += 1;
                retry_count += 1;
                if let Some(delay) = retryable_delay(&anyhow_error, attempt, retry) {
                    last_backoff = Some(delay);
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(anyhow_error);
            }
        }
    }
}

pub(crate) async fn prepare_output_file(
    out_path: &Path,
    temp_path: &Path,
    collision: CollisionPolicy,
) -> Result<PreparedDownload> {
    let out_exists = fs::try_exists(out_path)
        .await
        .with_context(|| format!("Failed to inspect '{}'", out_path.display()))?;
    let temp_exists = fs::try_exists(temp_path)
        .await
        .with_context(|| format!("Failed to inspect '{}'", temp_path.display()))?;

    if out_exists {
        match collision {
            CollisionPolicy::Error => {
                bail!(
                    "Refusing to overwrite existing file '{}'. Use --skip-existing, --overwrite, or --resume.",
                    out_path.display()
                );
            }
            CollisionPolicy::SkipExisting | CollisionPolicy::Resume => {
                return Ok(PreparedDownload::SkippedExisting);
            }
            CollisionPolicy::Overwrite => {
                fs::remove_file(out_path)
                    .await
                    .with_context(|| format!("Failed to remove '{}'", out_path.display()))?;
            }
            CollisionPolicy::SuffixExisting => {}
        }
    }

    if temp_exists {
        match collision {
            CollisionPolicy::Error => {
                bail!(
                    "Temporary download file '{}' already exists. Use --resume or --overwrite.",
                    temp_path.display()
                );
            }
            CollisionPolicy::SkipExisting => {
                return Ok(PreparedDownload::SkippedExisting);
            }
            CollisionPolicy::Overwrite => {
                fs::remove_file(temp_path)
                    .await
                    .with_context(|| format!("Failed to remove '{}'", temp_path.display()))?;
            }
            CollisionPolicy::Resume => {
                let meta = fs::metadata(temp_path)
                    .await
                    .with_context(|| format!("Failed to inspect '{}'", temp_path.display()))?;
                let file = OpenOptions::new()
                    .append(true)
                    .open(temp_path)
                    .await
                    .with_context(|| format!("Failed to reopen '{}'", temp_path.display()))?;
                return Ok(PreparedDownload::Ready {
                    file,
                    initial_bytes: meta.len(),
                    resumed: true,
                });
            }
            CollisionPolicy::SuffixExisting => {}
        }
    }

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp_path)
        .await
        .with_context(|| format!("Failed to create file '{}'", temp_path.display()))?;

    Ok(PreparedDownload::Ready {
        file,
        initial_bytes: 0,
        resumed: false,
    })
}

// ── progress bar ───────────────────────────────────────────────────────────────

fn make_progress_bar(
    total_bytes: u64,
    initial_bytes: u64,
    parallel_chunks: usize,
    msg_id: i32,
) -> ProgressBar {
    if !crate::output::progress_enabled() {
        return ProgressBar::hidden();
    }

    if total_bytes > 0 {
        let pb = ProgressBar::new(total_bytes);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} {prefix}[{elapsed_precise}] [{wide_bar:.cyan/blue}] {bytes}/{total_bytes} @ {bytes_per_sec} ({eta}) {msg}",
            )
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("#>-"),
        );
        pb.set_prefix(format!("[{}] ", msg_id));
        pb.set_position(initial_bytes);
        update_progress_status(&pb, 0, None, parallel_chunks);
        pb
    } else {
        let pb = ProgressBar::new_spinner();
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} {prefix}[{elapsed_precise}] {bytes} downloaded @ {bytes_per_sec} {msg}",
            )
            .unwrap_or_else(|_| ProgressStyle::default_spinner()),
        );
        pb.set_prefix(format!("[{}] ", msg_id));
        pb.inc(initial_bytes);
        update_progress_status(&pb, 0, None, parallel_chunks);
        pb
    }
}

fn update_progress_status(
    pb: &ProgressBar,
    total_retries: u32,
    backoff: Option<Duration>,
    parallel_chunks: usize,
) {
    let mode = if parallel_chunks > 1 {
        format!("parallel={}", parallel_chunks)
    } else {
        "parallel=off".to_string()
    };
    let backoff_text = backoff
        .map(|delay| format!(" backoff={}ms", delay.as_millis()))
        .unwrap_or_default();
    pb.set_message(format!(
        "retries={}{} {}",
        total_retries, backoff_text, mode
    ));
}

async fn finalize_partial_failure(pb: &ProgressBar, temp_path: &Path, keep_partial: bool) {
    if keep_partial {
        pb.abandon_with_message(format!(
            "Failed; kept partial download '{}'",
            temp_path.display()
        ));
        return;
    }

    match fs::remove_file(temp_path).await {
        Ok(()) => pb.abandon_with_message(format!(
            "Failed; removed partial download '{}'",
            temp_path.display()
        )),
        Err(_) => pb.abandon_with_message(format!(
            "Failed; partial download may remain at '{}'",
            temp_path.display()
        )),
    }
}
