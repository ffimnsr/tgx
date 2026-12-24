use super::*;

// ── job loop ───────────────────────────────────────────────────────────────────

pub(crate) async fn run_link_jobs(mut ctx: LinkJobContext<'_>) -> Result<()> {
    let LinkJobContext {
        client,
        ref mut entries,
        out_dir,
        include_comments,
        collision,
        retry,
        jobs,
        failure_mode,
        max_failures,
        checkpoint_path,
        dry_run,
        success_hook,
        failure_hook,
        archive_path,
        media_variant,
        name_template,
        output_layout,
        metadata_sidecar,
        caption_sidecar,
        hash,
        redownload_on_mismatch,
        print_path_only,
        parallel_chunks,
        keep_partial,
        timeouts,
        no_album,
        ref caches,
        ref shutdown,
    } = ctx;

    let completed_links = load_completed_links(checkpoint_path).await?;
    let mut writer = open_manifest_writer(checkpoint_path).await?;
    let mut join_set: JoinSet<BatchTaskResult> = JoinSet::new();
    let mut success_count = 0usize;
    let mut failure_count = 0usize;
    let mut skipped_count = 0usize;
    let mut checkpoint_skip_count = 0usize;
    let mut duplicate_skip_count = 0usize;
    let mut seen_links = HashSet::new();
    let mut stop_scheduling = false;
    let client_handle = client.clone();

    while let Some(item) = entries.recv().await {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }

        let entry = match item {
            Ok(entry) => entry,
            Err(e) => {
                crate::output::stderrln(format!("Failed to parse batch entry: {:#}", e));
                failure_count += 1;
                if should_stop_batch(failure_mode, max_failures, failure_count) {
                    break;
                }
                continue;
            }
        };

        // Drain tasks until we have room under the concurrency limit.
        while join_set.len() >= jobs {
            let Some(task_result) = join_set.join_next().await else {
                break;
            };
            let finished = task_result?;
            handle_batch_result(
                finished,
                BatchResultContext {
                    _checkpoint_path: checkpoint_path,
                    writer: &mut writer,
                    success_count: &mut success_count,
                    failure_count: &mut failure_count,
                    dry_run,
                    success_hook,
                    failure_hook,
                    archive_path,
                },
            )
            .await?;
            if should_stop_batch(failure_mode, max_failures, failure_count) {
                stop_scheduling = true;
                break;
            }
        }

        if stop_scheduling {
            break;
        }

        let line_number = entry.line_number;
        let link = entry.link;
        let normalized = normalize_link_key(&link);

        if completed_links.contains(&normalized) {
            checkpoint_skip_count += 1;
            continue;
        }

        if !seen_links.insert(normalized) {
            duplicate_skip_count += 1;
            let value = json!({
                "status": "skipped",
                "canonical_source_link": link,
                "reason": "duplicate input",
                "line_number": line_number,
                "print_path_only": print_path_only,
            });
            append_manifest_record(
                &mut writer,
                &ManifestRecord {
                    index: line_number,
                    link,
                    status: "skipped".to_string(),
                    file: None,
                    error: Some("duplicate input".to_string()),
                    timestamp_unix: crate::output::unix_timestamp(),
                    canonical_source_link: None,
                },
            )
            .await?;
            skipped_count += 1;
            crate::output::log_event("download", "item_skipped", &value)?;
            emit_download_result(&value)?;
            continue;
        }

        let request = SingleDownloadRequest {
            selector: MessageSelectorArgs {
                link: Some(link.clone()),
                peer: None,
                msg_id: None,
                include_comments,
                no_album,
            },
            out_dir: out_dir.to_path_buf(),
            collision,
            retry,
            dry_run,
            media_variant,
            name_template: name_template.map(ToOwned::to_owned),
            output_layout,
            metadata_sidecar,
            caption_sidecar,
            hash,
            redownload_on_mismatch,
            print_path_only,
            parallel_chunks,
            keep_partial,
            timeouts,
            continue_on_error: matches!(failure_mode, BatchFailureMode::ContinueOnError),
        };
        let task_client = client_handle.clone();
        let task_shutdown = shutdown.clone();
        let task_caches = Arc::clone(caches);
        join_set.spawn(async move {
            BatchTaskResult {
                line_number,
                link,
                result: download_one(&task_client, &request, &task_shutdown, &task_caches).await,
            }
        });
    }

    // Drain remaining in-flight tasks.
    while let Some(task_result) = join_set.join_next().await {
        let finished = task_result?;
        handle_batch_result(
            finished,
            BatchResultContext {
                _checkpoint_path: checkpoint_path,
                writer: &mut writer,
                success_count: &mut success_count,
                failure_count: &mut failure_count,
                dry_run,
                success_hook,
                failure_hook,
                archive_path,
            },
        )
        .await?;
    }

    if shutdown.load(Ordering::SeqCst) {
        bail!(
            "Batch interrupted with {} succeeded, {} skipped, {} failed, {} restored from checkpoint.",
            success_count,
            skipped_count,
            failure_count,
            checkpoint_skip_count + duplicate_skip_count
        );
    }

    if failure_count > 0 {
        bail!(
            "Batch download completed with {} succeeded, {} skipped, {} restored from checkpoint or dedupe, and {} failed.",
            success_count,
            skipped_count,
            checkpoint_skip_count + duplicate_skip_count,
            failure_count
        );
    }

    let summary = json!({
        "status": "completed",
        "succeeded": success_count,
        "skipped": skipped_count,
        "checkpoint_skipped": checkpoint_skip_count,
        "dedupe_skipped": duplicate_skip_count,
        "failed": failure_count,
        "checkpoint": checkpoint_path.display().to_string(),
        "dry_run": dry_run,
    });
    crate::output::log_event("download", "batch_completed", &summary)?;
    emit_download_result(&summary)?;
    Ok(())
}

pub(crate) async fn handle_batch_result(
    result: BatchTaskResult,
    ctx: BatchResultContext<'_>,
) -> Result<()> {
    let BatchResultContext {
        _checkpoint_path: _,
        writer,
        success_count,
        failure_count,
        dry_run,
        success_hook,
        failure_hook,
        archive_path,
    } = ctx;

    match result.result {
        Ok(value) => {
            let status = value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("downloaded")
                .to_string();
            let file = value
                .get("file")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let canonical = value
                .get("canonical_source_link")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            if !dry_run {
                append_manifest_record(
                    writer,
                    &ManifestRecord {
                        index: result.line_number,
                        link: result.link.clone(),
                        status: status.clone(),
                        file,
                        error: None,
                        timestamp_unix: crate::output::unix_timestamp(),
                        canonical_source_link: canonical,
                    },
                )
                .await?;
            }

            *success_count += 1;
            maybe_archive_result(archive_path, &value)?;
            crate::output::log_event("download", "item_completed", &value)?;
            crate::output::run_hook(success_hook, "download", "item_completed", &value).await?;
            emit_download_result(&value)?;
        }
        Err(error) => {
            *failure_count += 1;
            let failure_value = json!({
                "status": "failed",
                "canonical_source_link": result.link,
                "error": format!("{:#}", error),
                "line_number": result.line_number,
            });

            if !dry_run {
                append_manifest_record(
                    writer,
                    &ManifestRecord {
                        index: result.line_number,
                        link: result.link.clone(),
                        status: "failed".to_string(),
                        file: None,
                        error: Some(format!("{:#}", error)),
                        timestamp_unix: crate::output::unix_timestamp(),
                        canonical_source_link: None,
                    },
                )
                .await?;
            }

            crate::output::log_event("download", "item_failed", &failure_value)?;
            crate::output::run_hook(failure_hook, "download", "item_failed", &failure_value)
                .await?;
            crate::output::stderrln(format!(
                "[{}] ERROR {}: {}",
                result.line_number,
                result.link,
                failure_value["error"].as_str().unwrap_or_default()
            ));
        }
    }

    Ok(())
}

pub(crate) fn should_stop_batch(
    failure_mode: BatchFailureMode,
    max_failures: Option<usize>,
    failure_count: usize,
) -> bool {
    if matches!(failure_mode, BatchFailureMode::FailFast) && failure_count > 0 {
        return true;
    }

    max_failures.is_some_and(|limit| failure_count >= limit)
}

pub(crate) fn emit_download_result(value: &Value) -> Result<()> {
    if value
        .get("print_path_only")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        if let Some(items) = value.get("items").and_then(Value::as_array) {
            for item in items {
                if item.get("status").and_then(Value::as_str) == Some("failed") {
                    continue;
                }
                if let Some(path) = item.get("file").and_then(Value::as_str) {
                    println!("{}", path);
                }
            }
            return Ok(());
        }
        if let Some(path) = value.get("file").and_then(Value::as_str) {
            println!("{}", path);
            return Ok(());
        }
    }

    crate::output::write_command_output("download", value.clone())
}

pub(crate) fn maybe_archive_result(path: Option<&Path>, value: &Value) -> Result<()> {
    let Some(path) = path else {
        return Ok(());
    };

    crate::output::archive_append(
        path,
        &json!({
            "timestamp_unix": crate::output::unix_timestamp(),
            "item": value,
        }),
    )
}

pub(crate) async fn load_completed_links(path: &Path) -> Result<HashSet<String>> {
    let mut completed = HashSet::new();
    let records = match read_manifest_records(path).await {
        Ok(records) => records,
        Err(error) if format!("{:#}", error).contains("does not exist") => return Ok(completed),
        Err(error) => return Err(error),
    };
    for entry in records {
        if entry.status == "downloaded" {
            completed.insert(normalize_link_key(&entry.link));
        }
    }

    Ok(completed)
}

pub(crate) async fn load_failed_links(path: &Path) -> Result<Vec<BatchEntry>> {
    let records = read_manifest_records(path).await?;
    let mut failed = Vec::new();
    let mut index = 0usize;

    for entry in records {
        if entry.status == "failed" {
            index += 1;
            failed.push(BatchEntry {
                line_number: index,
                link: entry.link,
            });
        }
    }

    Ok(failed)
}
