use super::*;

// ── streaming batch input ──────────────────────────────────────────────────────

/// Spawn a background task that reads the batch source and sends parsed
/// [`BatchEntry`] items through a bounded channel.  The channel buffer limits
/// how much input is held in memory at once; the producer blocks when the
/// consumer (job scheduler) is busy.
pub(crate) fn spawn_batch_entry_stream(
    source: BatchSource,
    input_format: BatchInputFormat,
    line_range: BatchLineRange,
) -> tokio::sync::mpsc::Receiver<Result<BatchEntry>> {
    // 512-entry buffer: large enough to keep the job queue fed without
    // buffering the entire input for a large file or stdin stream.
    let (tx, rx) = tokio::sync::mpsc::channel(512);
    tokio::spawn(async move {
        if let Err(e) = stream_entries_task(source, input_format, line_range, &tx).await {
            let _ = tx.send(Err(e)).await;
        }
    });
    rx
}

/// Convert a `Vec<BatchEntry>` into a channel receiver so that both the
/// streaming (live source) and the in-memory (manifest replay) paths share a
/// single [`run_link_jobs`] implementation.
pub(crate) fn vec_to_entry_receiver(
    entries: Vec<BatchEntry>,
) -> tokio::sync::mpsc::Receiver<Result<BatchEntry>> {
    let (tx, rx) = tokio::sync::mpsc::channel(entries.len().max(1));
    for entry in entries {
        // Channel capacity equals entry count, so this never blocks.
        let _ = tx.try_send(Ok(entry));
    }
    rx
}

pub(crate) async fn stream_entries_task(
    source: BatchSource,
    input_format: BatchInputFormat,
    line_range: BatchLineRange,
    tx: &tokio::sync::mpsc::Sender<Result<BatchEntry>>,
) -> Result<()> {
    let reader: Box<dyn AsyncRead + Unpin + Send> = match &source {
        BatchSource::File(path) => Box::new(
            fs::File::open(path)
                .await
                .with_context(|| format!("Cannot open file list '{}'", path.display()))?,
        ),
        BatchSource::Stdin => Box::new(io::stdin()),
    };

    let mut lines = BufReader::new(reader).lines();
    let mut line_number = 0usize;

    // Resolve the format: extension or content-sniff of the first non-empty line.
    let mut format = input_format;
    if matches!(format, BatchInputFormat::Auto) {
        if let BatchSource::File(path) = &source {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                format = match ext.to_ascii_lowercase().as_str() {
                    "csv" => BatchInputFormat::Csv,
                    "jsonl" | "ndjson" => BatchInputFormat::Jsonl,
                    _ => format,
                };
            }
        }
    }

    // If still Auto, sniff from the first non-empty line.
    let mut peeked: Option<(usize, String)> = None;
    if matches!(format, BatchInputFormat::Auto) {
        while let Some(line) = lines.next_line().await? {
            line_number += 1;
            let trimmed = line.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            format = if trimmed.starts_with('{') || trimmed.starts_with('"') {
                BatchInputFormat::Jsonl
            } else if trimmed.contains(',') {
                BatchInputFormat::Csv
            } else {
                BatchInputFormat::Text
            };
            peeked = Some((line_number, line));
            break;
        }
        if matches!(format, BatchInputFormat::Auto) {
            // Source was entirely empty.
            return Ok(());
        }
    }

    // State for CSV header detection.
    let mut csv_header_processed = false;
    let mut csv_selected_column: Option<usize> = None;

    // Process any peeked line first, then the rest of the stream.
    let mut process = |ln: usize, text: &str| -> Option<Result<BatchEntry>> {
        if !line_range.contains(ln) {
            return None;
        }
        parse_line(
            ln,
            text,
            format,
            &mut csv_header_processed,
            &mut csv_selected_column,
            &line_range,
        )
    };

    if let Some((ln, text)) = peeked {
        if let Some(result) = process(ln, &text) {
            if tx.send(result).await.is_err() {
                return Ok(());
            }
        }
    }

    while let Some(line) = lines.next_line().await? {
        line_number += 1;
        if line_range.past_end(line_number) {
            break;
        }
        if let Some(result) = process(line_number, &line) {
            if tx.send(result).await.is_err() {
                break;
            }
        }
    }

    Ok(())
}

/// Parse a single line according to the resolved format.
/// Returns `None` for lines that should be silently skipped (empty, comments,
/// out-of-range).  Returns `Some(Ok(_))` for valid entries and `Some(Err(_))`
/// for parse failures.
pub(crate) fn parse_line(
    line_number: usize,
    text: &str,
    format: BatchInputFormat,
    csv_header_processed: &mut bool,
    csv_selected_column: &mut Option<usize>,
    _line_range: &BatchLineRange,
) -> Option<Result<BatchEntry>> {
    match format {
        BatchInputFormat::Text | BatchInputFormat::Auto => {
            let link = text.trim();
            if link.is_empty() || link.starts_with('#') {
                return None;
            }
            Some(Ok(BatchEntry {
                line_number,
                link: link.to_string(),
            }))
        }
        BatchInputFormat::Csv => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            let row = match parse_csv_record(trimmed) {
                Ok(row) => row,
                Err(e) => {
                    return Some(Err(
                        e.context(format!("Invalid CSV row at line {}", line_number))
                    ))
                }
            };
            if !*csv_header_processed {
                *csv_header_processed = true;
                if let Some((index, _)) = row.iter().enumerate().find(|(_, cell)| {
                    matches!(
                        cell.trim().to_ascii_lowercase().as_str(),
                        "link" | "url" | "message_link" | "message_url"
                    )
                }) {
                    *csv_selected_column = Some(index);
                    return None; // header row — skip
                }
            }
            extract_csv_link(&row, *csv_selected_column)
                .map(|link| Ok(BatchEntry { line_number, link }))
        }
        BatchInputFormat::Jsonl => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            let value: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(e) => {
                    return Some(Err(anyhow::anyhow!(
                        "Invalid JSONL entry at line {}: {}",
                        line_number,
                        e
                    )))
                }
            };
            let link = match value {
                Value::String(s) => s,
                Value::Object(map) => {
                    match ["link", "url", "message_link", "message_url"]
                        .into_iter()
                        .find_map(|key| map.get(key).and_then(Value::as_str))
                        .map(ToOwned::to_owned)
                    {
                        Some(s) => s,
                        None => {
                            return Some(Err(anyhow::anyhow!(
                                "JSONL entry at line {} must be a string or object containing link/url/message_link/message_url",
                                line_number
                            )))
                        }
                    }
                }
                _ => {
                    return Some(Err(anyhow::anyhow!(
                        "JSONL entry at line {} must be a string or object",
                        line_number
                    )))
                }
            };
            Some(Ok(BatchEntry {
                line_number,
                link: link.trim().to_string(),
            }))
        }
    }
}

// ── CSV helpers (kept for direct use in tests) ─────────────────────────────────

pub(crate) fn parse_csv_record(line: &str) -> Result<Vec<String>> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(field.trim().to_string());
                field.clear();
            }
            _ => field.push(ch),
        }
    }

    if in_quotes {
        bail!("Unterminated quoted CSV field");
    }

    fields.push(field.trim().to_string());
    Ok(fields)
}

pub(crate) fn is_probably_link(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with("https://t.me/")
        || trimmed.starts_with("http://t.me/")
        || parse_link(trimmed).is_ok()
}

pub(crate) fn extract_csv_link(row: &[String], selected_column: Option<usize>) -> Option<String> {
    if let Some(index) = selected_column {
        return row
            .get(index)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned);
    }

    row.iter()
        .find(|value| is_probably_link(value))
        .or_else(|| row.iter().find(|value| !value.trim().is_empty()))
        .map(|value| value.trim().to_string())
}

// ── batch entry loading (only used in tests) ──────────────────────────────────

#[cfg(test)]
/// A source line — used in unit tests that exercise the parsers directly.
#[derive(Debug, Clone)]
pub(crate) struct SourceLine {
    pub(crate) line_number: usize,
    pub(crate) text: String,
}

#[cfg(test)]
pub(crate) fn parse_text_batch_entries(
    lines: &[SourceLine],
    line_range: BatchLineRange,
) -> Vec<BatchEntry> {
    lines
        .iter()
        .filter(|line| line_range.contains(line.line_number))
        .filter_map(|line| {
            let link = line.text.trim();
            if link.is_empty() || link.starts_with('#') {
                return None;
            }
            Some(BatchEntry {
                line_number: line.line_number,
                link: link.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn parse_csv_batch_entries(
    lines: &[SourceLine],
    line_range: BatchLineRange,
) -> Result<Vec<BatchEntry>> {
    let mut entries = Vec::new();
    let mut selected_column = None;
    let mut header_processed = false;

    for line in lines
        .iter()
        .filter(|line| line_range.contains(line.line_number))
    {
        if line.text.trim().is_empty() {
            continue;
        }

        let row = parse_csv_record(&line.text)
            .with_context(|| format!("Invalid CSV row at line {}", line.line_number))?;
        if !header_processed {
            header_processed = true;
            if let Some((index, _)) = row.iter().enumerate().find(|(_, cell)| {
                matches!(
                    cell.trim().to_ascii_lowercase().as_str(),
                    "link" | "url" | "message_link" | "message_url"
                )
            }) {
                selected_column = Some(index);
                continue;
            }
        }

        if let Some(link) = extract_csv_link(&row, selected_column) {
            entries.push(BatchEntry {
                line_number: line.line_number,
                link,
            });
        }
    }

    Ok(entries)
}

#[cfg(test)]
pub(crate) fn parse_jsonl_batch_entries(
    lines: &[SourceLine],
    line_range: BatchLineRange,
) -> Result<Vec<BatchEntry>> {
    let mut entries = Vec::new();

    for line in lines
        .iter()
        .filter(|line| line_range.contains(line.line_number))
    {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }

        let value: Value = serde_json::from_str(trimmed)
            .with_context(|| format!("Invalid JSONL entry at line {}", line.line_number))?;
        let link = match value {
            Value::String(link) => link,
            Value::Object(map) => ["link", "url", "message_link", "message_url"]
                .into_iter()
                .find_map(|key| map.get(key).and_then(Value::as_str))
                .map(ToOwned::to_owned)
                .with_context(|| {
                    format!(
                        "JSONL entry at line {} must be a string or object containing link/url/message_link/message_url",
                        line.line_number
                    )
                })?,
            _ => {
                bail!(
                    "JSONL entry at line {} must be a string or object",
                    line.line_number
                )
            }
        };

        entries.push(BatchEntry {
            line_number: line.line_number,
            link: link.trim().to_string(),
        });
    }

    Ok(entries)
}
