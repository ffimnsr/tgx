use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::process::Command;

pub const JSON_SCHEMA_VERSION: u32 = 1;

static LOGGER: OnceLock<Option<Arc<StructuredLogger>>> = OnceLock::new();
static SETTINGS: OnceLock<OutputSettings> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputMode {
    Json,
    Human,
}

#[derive(Clone, Copy, Debug)]
pub struct OutputSettings {
    pub mode: OutputMode,
    pub quiet: bool,
    pub no_progress: bool,
}

pub fn init_output(settings: OutputSettings, path: Option<PathBuf>) -> Result<()> {
    let _ = SETTINGS.set(settings);
    let logger = match path {
        Some(path) => Some(Arc::new(StructuredLogger::new(path)?)),
        None => None,
    };

    let _ = LOGGER.set(logger);
    Ok(())
}

pub fn settings() -> OutputSettings {
    *SETTINGS.get().unwrap_or(&OutputSettings {
        mode: OutputMode::Json,
        quiet: false,
        no_progress: false,
    })
}

pub fn command_output(command: &str, data: Value) -> Value {
    json!({
        "schema_version": JSON_SCHEMA_VERSION,
        "command": command,
        "data": data,
    })
}

pub fn event_output(command: &str, event: &str, data: Value) -> Value {
    json!({
        "schema_version": JSON_SCHEMA_VERSION,
        "command": command,
        "event": event,
        "timestamp_unix": unix_timestamp(),
        "data": data,
    })
}

pub fn annotate_payload(payload: Value) -> Value {
    match payload {
        Value::Object(mut map) => {
            map.insert(
                "schema_version".to_string(),
                Value::Number(JSON_SCHEMA_VERSION.into()),
            );
            Value::Object(map)
        }
        other => other,
    }
}

pub fn object_with_optional_fields(
    mut base: Map<String, Value>,
    optional: impl IntoIterator<Item = (&'static str, Option<Value>)>,
) -> Value {
    for (key, value) in optional {
        if let Some(value) = value {
            base.insert(key.to_string(), value);
        }
    }
    Value::Object(base)
}

pub fn write_json_pretty(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub fn write_command_output(command: &str, data: Value) -> Result<()> {
    match settings().mode {
        OutputMode::Json => write_json_pretty(&command_output(command, data)),
        OutputMode::Human => write_human(command, &data),
    }
}

pub fn stderrln(message: impl AsRef<str>) {
    if !settings().quiet {
        eprintln!("{}", message.as_ref());
    }
}

pub fn progress_enabled() -> bool {
    let settings = settings();
    !settings.no_progress && !settings.quiet
}

pub fn log_event(command: &str, event: &str, data: &Value) -> Result<()> {
    let Some(Some(logger)) = LOGGER.get() else {
        return Ok(());
    };

    logger.write(&event_output(command, event, data.clone()))
}

pub async fn run_hook(
    hook: Option<&str>,
    command: &str,
    event: &str,
    payload: &Value,
) -> Result<()> {
    let Some(hook) = hook else {
        return Ok(());
    };

    let payload_json = serde_json::to_string(payload)?;
    let mut process = if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(hook);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(hook);
        cmd
    };

    process
        .env("TGX_COMMAND", command)
        .env("TGX_EVENT", event)
        .env("TGX_SCHEMA_VERSION", JSON_SCHEMA_VERSION.to_string())
        .env("TGX_EVENT_JSON", &payload_json)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let mut child = process
        .spawn()
        .with_context(|| format!("Failed to start hook '{}'", hook))?;

    if let Some(stdin) = child.stdin.as_mut() {
        use tokio::io::AsyncWriteExt;
        stdin.write_all(payload_json.as_bytes()).await?;
    }

    let status = child
        .wait()
        .await
        .with_context(|| format!("Failed to wait for hook '{}'", hook))?;
    if !status.success() {
        anyhow::bail!("Hook '{}' exited with status {}", hook, status);
    }

    Ok(())
}

fn write_human(command: &str, data: &Value) -> Result<()> {
    match command {
        "download" => write_human_download(data),
        "inspect" => write_human_inspect(data),
        "list-chats" => write_human_list_chats(data),
        "resolve" => write_human_resolve(data),
        "whoami" => write_human_whoami(data),
        "session-repair" => write_human_session_repair(data),
        "doctor" => write_human_doctor(data),
        "manifest-export" | "manifest-import" => write_human_manifest(command, data),
        _ => write_json_pretty(&command_output(command, data.clone())),
    }
}

fn write_human_download(data: &Value) -> Result<()> {
    if let Some(items) = data.get("items").and_then(Value::as_array) {
        if items.len() > 1 {
            for item in items {
                let item_status = item.get("status").and_then(Value::as_str).unwrap_or("-");
                let path = item.get("file").and_then(Value::as_str).unwrap_or("-");
                let source = item
                    .get("canonical_source_link")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                if item_status == "failed" {
                    let err = item
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    eprintln!("failed {} {} ({})", path, source, err);
                } else {
                    println!("{} {} {}", item_status, path, source);
                }
            }
            return Ok(());
        }
    }

    if let Some(status) = data.get("status").and_then(Value::as_str) {
        match status {
            "downloaded" | "skipped" | "planned" | "partial" => {
                let path = data.get("file").and_then(Value::as_str).unwrap_or("-");
                let source = data
                    .get("canonical_source_link")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                println!("{} {} {}", status, path, source);
            }
            "failed" => {
                let path = data.get("file").and_then(Value::as_str).unwrap_or("-");
                let source = data
                    .get("canonical_source_link")
                    .and_then(Value::as_str)
                    .unwrap_or("-");
                let err = data.get("error").and_then(Value::as_str).unwrap_or("-");
                eprintln!("failed {} {} ({})", path, source, err);
            }
            "completed" => {
                println!(
                    "completed: {} succeeded, {} skipped, {} failed",
                    data.get("succeeded").and_then(Value::as_u64).unwrap_or(0),
                    data.get("skipped").and_then(Value::as_u64).unwrap_or(0),
                    data.get("failed").and_then(Value::as_u64).unwrap_or(0)
                );
            }
            _ => println!("{}", serde_json::to_string_pretty(data)?),
        }
    } else {
        println!("{}", serde_json::to_string_pretty(data)?);
    }
    Ok(())
}

fn format_media_line(media: &Value) -> String {
    let media_type = media
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let mime = media.get("mime_type").and_then(Value::as_str);
    let filename = media.get("filename").and_then(Value::as_str);
    let size = media
        .get("size")
        .and_then(Value::as_u64)
        .map(|s| format!("{} bytes", s));

    let mut parts = vec![format!("type: {}", media_type)];
    if let Some(f) = filename {
        parts.push(format!("filename: {}", f));
    }
    if let Some(s) = size {
        parts.push(format!("size: {}", s));
    }
    if let Some(m) = mime {
        parts.push(format!("mime: {}", m));
    }
    parts.join(", ")
}

fn write_human_inspect(data: &Value) -> Result<()> {
    if let Some(messages) = data.get("messages").and_then(Value::as_array) {
        let total = messages.len();
        let requested_id = data.get("requested_message_id").and_then(Value::as_i64);
        let grouped_id = data.get("grouped_id").and_then(Value::as_i64);

        if let Some(gid) = grouped_id {
            println!("Album Group ID: {} ({} items)", gid, total);
        } else {
            println!("Messages ({} items)", total);
        }

        for (idx, msg) in messages.iter().enumerate() {
            let msg_id = msg.get("id").and_then(Value::as_i64).unwrap_or(0);
            let is_requested = requested_id == Some(msg_id);
            let req_indicator = if is_requested { " [requested]" } else { "" };

            println!(
                "
  [{}/{}] Message #{}{}:",
                idx + 1,
                total,
                msg_id,
                req_indicator
            );
            if let Some(date) = msg.get("date").and_then(Value::as_str) {
                println!("    Date: {}", date);
            }
            if let Some(src) = msg.get("canonical_source_link").and_then(Value::as_str) {
                println!("    Link: {}", src);
            }
            if let Some(media) = msg.get("media") {
                if !media.is_null() {
                    println!("    Media: {}", format_media_line(media));
                } else {
                    println!("    Media: none");
                }
            }
            if let Some(text) = msg.get("text").and_then(Value::as_str) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    println!("    Text: {}", preview_text(trimmed, 80));
                }
            }
        }
        return Ok(());
    }

    if data.as_object().is_some_and(|map| map.is_empty()) {
        println!("No messages found.");
        return Ok(());
    }

    println!(
        "message {} in {}",
        data.get("id").and_then(Value::as_i64).unwrap_or_default(),
        data.get("peer_id")
            .and_then(Value::as_i64)
            .unwrap_or_default()
    );
    if let Some(text) = data.get("text").and_then(Value::as_str) {
        if !text.is_empty() {
            println!("{}", text);
        }
    }
    Ok(())
}

fn write_human_list_chats(data: &Value) -> Result<()> {
    match data.get("chats").and_then(Value::as_array) {
        Some(chats) if !chats.is_empty() => {
            println!("ID\tKIND\tNAME");
            for chat in chats {
                println!(
                    "{}\t{}\t{}",
                    chat.get("id").and_then(Value::as_i64).unwrap_or_default(),
                    chat.get("kind").and_then(Value::as_str).unwrap_or("-"),
                    chat.get("name").and_then(Value::as_str).unwrap_or("-")
                );
            }
        }
        _ => println!("No chats found."),
    }
    Ok(())
}

fn write_human_resolve(data: &Value) -> Result<()> {
    for line in format_human_resolve(data) {
        println!("{}", line);
    }
    Ok(())
}

fn format_human_resolve(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(input) = data.get("input").and_then(Value::as_str) {
        let input_type = data
            .get("input_type")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        lines.push(format!("input: {} ({})", input, input_type));
    }

    let peer = data
        .get("peer")
        .filter(|value| value.is_object())
        .or_else(|| {
            data.get("message")
                .and_then(|message| message.get("peer"))
                .filter(|value| value.is_object())
        });
    if let Some(peer) = peer {
        lines.push(format!("peer: {}", format_peer_summary(peer)));
    }

    if let Some(message) = data.get("message").filter(|value| value.is_object()) {
        let id = message.get("id").and_then(Value::as_i64).unwrap_or(0);
        lines.push(format!("message: #{}", id));
        if let Some(link) = message
            .get("canonical_source_link")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            lines.push(format!("  link: {}", link));
        }
        if let Some(date) = message.get("date").and_then(Value::as_str) {
            lines.push(format!("  date: {}", date));
        }
        if let Some(text) = message.get("text").and_then(Value::as_str) {
            let text = text.trim();
            if !text.is_empty() {
                lines.push(format!("  text: {}", preview_text(text, 120)));
            }
        }
        if let Some(media) = message.get("media").filter(|value| !value.is_null()) {
            lines.push(format!("  media: {}", format_media_line(media)));
        }
    }

    lines
}

fn format_peer_summary(peer: &Value) -> String {
    let kind = peer.get("type").and_then(Value::as_str).unwrap_or("peer");
    let name = peer.get("name").and_then(Value::as_str).unwrap_or("-");
    let id = peer.get("id").and_then(Value::as_i64).unwrap_or_default();
    let username = peer
        .get("username")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let mut summary = format!("{} {} (id: {})", kind, name, id);
    if let Some(username) = username {
        summary.push_str(&format!(" @{}", username));
    }
    summary
}

fn preview_text(text: &str, max_chars: usize) -> String {
    let first_line = text.lines().next().unwrap_or_default();
    if first_line.chars().count() > max_chars {
        format!(
            "{}...",
            first_line.chars().take(max_chars).collect::<String>()
        )
    } else {
        first_line.to_string()
    }
}

fn write_human_whoami(data: &Value) -> Result<()> {
    for line in format_human_whoami(data) {
        println!("{}", line);
    }
    Ok(())
}

fn format_human_whoami(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let first_name = data
        .get("first_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let last_name = data
        .get("last_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let full_name = format!("{} {}", first_name, last_name);
    let full_name = full_name.trim();
    if !full_name.is_empty() {
        lines.push(format!("name: {}", full_name));
    }
    if let Some(username) = data
        .get("username")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("username: @{}", username));
    }
    if let Some(id) = data.get("id").and_then(Value::as_i64) {
        lines.push(format!("id: {}", id));
    }
    if let Some(phone) = data
        .get("phone")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("phone: {}", phone));
    }
    lines
}

fn write_human_session_repair(data: &Value) -> Result<()> {
    let cleared = data
        .get("cleared_dc_keys")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if cleared == 0 {
        println!("Session is healthy; no cached datacenter keys to clear.");
    } else {
        println!(
            "Repaired session: cleared {} cached datacenter key(s); they will be re-exported on next use.",
            cleared
        );
    }
    Ok(())
}

fn write_human_doctor(data: &Value) -> Result<()> {
    for line in format_human_doctor(data) {
        println!("{}", line);
    }
    Ok(())
}

fn format_human_doctor(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let healthy = data
        .get("healthy")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    lines.push(format!("healthy: {}", healthy));

    if let Some(config) = data.get("config") {
        let path = config.get("path").and_then(Value::as_str).unwrap_or("-");
        let present = config
            .get("present")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let loadable = config
            .get("loadable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let status = if !present {
            "missing"
        } else if !loadable {
            "invalid"
        } else {
            "ok"
        };
        let mut line = format!("config: {} ({})", status, path);
        if let Some(error) = config.get("error").and_then(Value::as_str) {
            line.push_str(&format!(" - {}", error));
        }
        lines.push(line);
    }

    if let Some(credentials) = data.get("credentials") {
        let api_id = credentials
            .get("api_id_present")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let api_hash = credentials
            .get("api_hash_present")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let api_id_source = data
            .pointer("/environment/telegram_api_id_source")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let api_hash_source = data
            .pointer("/environment/telegram_api_hash_source")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        lines.push(format!(
            "credentials: api_id={} ({}), api_hash={} ({})",
            presence_label(api_id),
            api_id_source,
            presence_label(api_hash),
            api_hash_source
        ));
    }

    if let Some(session) = data.get("session") {
        let path = session.get("path").and_then(Value::as_str).unwrap_or("-");
        let exists = session
            .get("exists")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let lock_exists = session
            .get("lock_exists")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let parent_exists = session
            .get("parent_exists")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        lines.push(format!(
            "session: {} (exists={}, lock={}, parent={})",
            path,
            exists,
            if lock_exists { "present" } else { "clear" },
            if parent_exists { "ok" } else { "missing" }
        ));
    }

    if let Some(authorization) = data.get("authorization") {
        let checked = authorization
            .get("checked")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let authorized = authorization
            .get("authorized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let status = if !checked {
            "unchecked"
        } else if authorized {
            "authorized"
        } else {
            "not authorized"
        };
        let mut line = format!("authorization: {}", status);
        if let Some(error) = authorization.get("error").and_then(Value::as_str) {
            line.push_str(&format!(" - {}", error));
        }
        lines.push(line);
    }

    lines
}

fn presence_label(value: bool) -> &'static str {
    if value {
        "present"
    } else {
        "missing"
    }
}

fn write_human_manifest(command: &str, data: &Value) -> Result<()> {
    println!(
        "{} {} -> {} ({})",
        command,
        data.get("input").and_then(Value::as_str).unwrap_or("-"),
        data.get("output").and_then(Value::as_str).unwrap_or("-"),
        data.get("records").and_then(Value::as_u64).unwrap_or(0)
    );
    Ok(())
}

pub fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct StructuredLogger {
    path: PathBuf,
    file: Mutex<std::fs::File>,
}

impl StructuredLogger {
    fn new(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create log directory '{}'", parent.display())
            })?;
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("Failed to open log file '{}'", path.display()))?;

        Ok(Self {
            path,
            file: Mutex::new(file),
        })
    }

    fn write(&self, value: &Value) -> Result<()> {
        let mut guard = self
            .file
            .lock()
            .map_err(|_| anyhow::anyhow!("Failed to acquire log file lock"))?;
        serde_json::to_writer(&mut *guard, value)
            .with_context(|| format!("Failed to write log file '{}'", self.path.display()))?;
        guard.write_all(b"\n")?;
        guard.flush()?;
        Ok(())
    }
}

pub fn archive_append(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create archive directory '{}'", parent.display())
        })?;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("Failed to open archive '{}'", path.display()))?;
    serde_json::to_writer(&mut file, value)
        .with_context(|| format!("Failed to serialize archive entry to '{}'", path.display()))?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_output_pretty_json_golden() {
        let value = command_output(
            "download",
            json!({
                "status": "downloaded",
                "file": "downloads/video.mp4",
            }),
        );

        let rendered = serde_json::to_string_pretty(&value).unwrap();
        let expected = r#"{
  "command": "download",
  "data": {
    "file": "downloads/video.mp4",
    "status": "downloaded"
  },
  "schema_version": 1
}"#;

        assert_eq!(rendered, expected);
    }

    #[test]
    fn test_event_output_json_shape_golden() {
        let value = event_output(
            "download",
            "item_completed",
            json!({
                "status": "downloaded",
                "canonical_source_link": "https://t.me/example/42",
            }),
        );

        let timestamp = value
            .get("timestamp_unix")
            .and_then(Value::as_u64)
            .expect("timestamp_unix");
        assert!(timestamp > 0);

        assert_eq!(
            value,
            json!({
                "schema_version": JSON_SCHEMA_VERSION,
                "command": "download",
                "event": "item_completed",
                "timestamp_unix": timestamp,
                "data": {
                    "status": "downloaded",
                    "canonical_source_link": "https://t.me/example/42",
                }
            })
        );
    }

    #[test]
    fn test_archive_append_jsonl_golden() {
        let path = std::env::temp_dir().join(format!(
            "tgx-archive-{}-{}.jsonl",
            std::process::id(),
            unix_timestamp()
        ));
        let value = json!({
            "schema_version": JSON_SCHEMA_VERSION,
            "command": "download",
            "event": "archive_item",
            "timestamp_unix": 123456789,
            "data": {
                "status": "downloaded",
                "file": "downloads/video.mp4",
            }
        });

        archive_append(&path, &value).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        let expected = "{\"command\":\"download\",\"data\":{\"file\":\"downloads/video.mp4\",\"status\":\"downloaded\"},\"event\":\"archive_item\",\"schema_version\":1,\"timestamp_unix\":123456789}\n";

        assert_eq!(written, expected);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_format_human_doctor_reports_checks() {
        let value = json!({
            "healthy": false,
            "config": {
                "present": true,
                "loadable": true,
                "path": "/tmp/config.toml"
            },
            "environment": {
                "telegram_api_id_source": "env",
                "telegram_api_hash_source": "config"
            },
            "credentials": {
                "api_id_present": true,
                "api_hash_present": false
            },
            "session": {
                "path": "/tmp/session.session",
                "exists": true,
                "lock_exists": true,
                "parent_exists": true
            },
            "authorization": {
                "checked": true,
                "authorized": false,
                "error": "session revoked"
            }
        });

        let lines = format_human_doctor(&value);
        assert_eq!(lines[0], "healthy: false");
        assert!(lines.contains(&"config: ok (/tmp/config.toml)".to_string()));
        assert!(lines
            .contains(&"credentials: api_id=present (env), api_hash=missing (config)".to_string()));
        assert!(lines.iter().any(|line| line
            .contains("session: /tmp/session.session (exists=true, lock=present, parent=ok)")));
        assert!(lines.contains(&"authorization: not authorized - session revoked".to_string()));
    }

    #[test]
    fn test_format_human_doctor_reports_unchecked_authorization() {
        let lines = format_human_doctor(&json!({
            "healthy": false,
            "authorization": {
                "checked": false,
                "authorized": null,
                "error": "Session lock exists"
            }
        }));

        assert!(lines.contains(&"authorization: unchecked - Session lock exists".to_string()));
    }

    #[test]
    fn test_format_human_resolve_renders_username() {
        let lines = format_human_resolve(&json!({
            "input": "@mychannel",
            "input_type": "username",
            "peer": {
                "type": "channel",
                "id": 123456,
                "name": "My Channel",
                "username": "mychannel"
            }
        }));

        assert_eq!(lines[0], "input: @mychannel (username)");
        assert_eq!(lines[1], "peer: channel My Channel (id: 123456) @mychannel");
    }

    #[test]
    fn test_format_human_resolve_renders_message_link() {
        let lines = format_human_resolve(&json!({
            "input": "https://t.me/mychannel/42",
            "input_type": "message_link",
            "message": {
                "id": 42,
                "canonical_source_link": "https://t.me/mychannel/42",
                "date": "2026-01-01T00:00:00+00:00",
                "text": "hello\nignored",
                "media": null,
                "peer": {
                    "type": "channel",
                    "id": 123456,
                    "name": "My Channel",
                    "username": "mychannel"
                }
            }
        }));

        assert!(lines.contains(&"peer: channel My Channel (id: 123456) @mychannel".to_string()));
        assert!(lines.contains(&"message: #42".to_string()));
        assert!(lines.contains(&"  text: hello".to_string()));
        assert!(!lines.iter().any(|line| line.contains("ignored")));
    }

    #[test]
    fn test_format_human_whoami_renders_fields() {
        let lines = format_human_whoami(&json!({
            "id": 123,
            "username": "alice",
            "first_name": "Alice",
            "last_name": "Example",
            "phone": "+123"
        }));

        assert_eq!(
            lines,
            vec![
                "name: Alice Example",
                "username: @alice",
                "id: 123",
                "phone: +123"
            ]
        );
    }

    #[test]
    fn test_preview_text_truncates_by_chars() {
        assert_eq!(preview_text("hello\nworld", 80), "hello");
        assert_eq!(preview_text("abcdef", 3), "abc...");
    }
}
