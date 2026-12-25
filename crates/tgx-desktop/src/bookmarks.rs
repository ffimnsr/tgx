//! Local per-account message bookmarks: JSON persistence, manager state, and
//! JSON/Markdown export.
//!
//! Bookmarks stay on this device. Entries are scoped by account id so
//! switching accounts in the desktop shell shows only that account's saved
//! messages. Persistence is a single `bookmarks.json` beside the app config.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tgx_core::filename::{choose_suffix_output_path, safe_output_path, sanitize_filename};
use tgx_core::model::{Message, MessageId, Peer, PeerId};

use crate::app::App;

pub const BOOKMARK_FILE_NAME: &str = "bookmarks.json";
pub const MAX_BOOKMARKS_PER_ACCOUNT: usize = 5000;
const BOOKMARK_FILE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkExportFormat {
    Json,
    Markdown,
}

impl BookmarkExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Markdown => "md",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkEntry {
    pub account_id: String,
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub chat_name: String,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub date: i64,
    #[serde(default)]
    pub saved_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl BookmarkEntry {
    pub fn new(
        message: &Message,
        peer: Option<&Peer>,
        link: Option<String>,
        account_id: String,
        saved_at: i64,
    ) -> Self {
        let chat_name = peer
            .map(|peer| peer.display_name.trim())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Chat {}", message.peer_id.0));
        let preview = message.preview_line().unwrap_or_default();
        Self {
            account_id,
            peer_id: message.peer_id,
            message_id: message.id,
            chat_name,
            preview,
            text: message.text.clone(),
            date: message.date,
            saved_at,
            link,
        }
    }

    fn same_key(&self, account_id: &str, peer_id: PeerId, message_id: MessageId) -> bool {
        self.account_id == account_id && self.peer_id == peer_id && self.message_id == message_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkNotice {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BookmarkState {
    pub path: PathBuf,
    pub entries: Vec<BookmarkEntry>,
    pub open: bool,
    pub notice: Option<BookmarkNotice>,
    pub last_export_path: Option<PathBuf>,
}

impl BookmarkState {
    pub fn load(path: PathBuf) -> Self {
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<BookmarkFile>(&raw).ok())
            .map(|file| normalize_entries(file.bookmarks))
            .unwrap_or_default();
        Self {
            path,
            entries,
            ..Self::default()
        }
    }

    pub fn entries_for_account(&self, account_id: &str) -> Vec<&BookmarkEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.account_id == account_id)
            .collect()
    }

    pub fn contains(&self, account_id: &str, peer_id: PeerId, message_id: MessageId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.same_key(account_id, peer_id, message_id))
    }

    pub fn account_count(&self, account_id: &str) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.account_id == account_id)
            .count()
    }

    pub fn toggle(&mut self, entry: BookmarkEntry) -> Result<bool, String> {
        if entry.message_id.0 <= 0 {
            return Err("Message is not available for bookmarks".to_string());
        }
        let mut next = self.entries.clone();
        let existing = next
            .iter()
            .position(|item| item.same_key(&entry.account_id, entry.peer_id, entry.message_id));
        let added = if let Some(index) = existing {
            next.remove(index);
            false
        } else {
            let count = next
                .iter()
                .filter(|item| item.account_id == entry.account_id)
                .count();
            if count >= MAX_BOOKMARKS_PER_ACCOUNT {
                return Err("Bookmark limit reached".to_string());
            }
            next.push(entry);
            sort_entries(&mut next);
            true
        };
        write_entries(&self.path, &next)?;
        self.entries = next;
        Ok(added)
    }

    pub fn remove(
        &mut self,
        account_id: &str,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Result<bool, String> {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.same_key(account_id, peer_id, message_id))
        else {
            return Ok(false);
        };
        let mut next = self.entries.clone();
        next.remove(index);
        write_entries(&self.path, &next)?;
        self.entries = next;
        Ok(true)
    }

    pub fn clear_account(&mut self, account_id: &str) -> Result<usize, String> {
        let before = self.entries.len();
        let next: Vec<BookmarkEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.account_id != account_id)
            .cloned()
            .collect();
        let removed = before.saturating_sub(next.len());
        if removed == 0 {
            return Ok(0);
        }
        write_entries(&self.path, &next)?;
        self.entries = next;
        Ok(removed)
    }

    pub fn export(
        &self,
        format: BookmarkExportFormat,
        account_id: &str,
        directory: &Path,
        now: i64,
    ) -> Result<PathBuf, String> {
        match format {
            BookmarkExportFormat::Json => self.export_json(account_id, directory, now),
            BookmarkExportFormat::Markdown => self.export_markdown(account_id, directory, now),
        }
    }

    pub fn export_json(
        &self,
        account_id: &str,
        directory: &Path,
        now: i64,
    ) -> Result<PathBuf, String> {
        let bookmarks = self.entries_for_account(account_id);
        let target = export_target(directory, account_id, now, BookmarkExportFormat::Json)?;
        let document = BookmarkExport {
            exported_at: now,
            account_id,
            count: bookmarks.len(),
            bookmarks,
        };
        let rendered = serde_json::to_string_pretty(&document)
            .map_err(|error| format!("could not encode bookmarks: {error}"))?;
        fs::write(&target, rendered)
            .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        Ok(target)
    }

    pub fn export_markdown(
        &self,
        account_id: &str,
        directory: &Path,
        now: i64,
    ) -> Result<PathBuf, String> {
        let bookmarks = self.entries_for_account(account_id);
        let target = export_target(directory, account_id, now, BookmarkExportFormat::Markdown)?;
        let mut out = String::new();
        out.push_str("# Telegram Bookmarks\n\n");
        let _ = writeln!(out, "- Exported: {}", format_timestamp(now));
        let _ = writeln!(
            out,
            "- Account: {}",
            if account_id.is_empty() {
                "local"
            } else {
                account_id
            }
        );
        let _ = writeln!(out, "- Messages: {}\n", bookmarks.len());
        for entry in bookmarks {
            let _ = writeln!(
                out,
                "## {} — {}",
                one_line(&entry.chat_name),
                format_timestamp(entry.date)
            );
            out.push('\n');
            let _ = writeln!(out, "- Saved: {}", format_timestamp(entry.saved_at));
            let _ = writeln!(out, "- Message ID: {}", entry.message_id.0);
            if let Some(link) = entry.link.as_deref().filter(|link| !link.is_empty()) {
                let _ = writeln!(out, "- Link: {link}");
            }
            out.push('\n');
            let body = if entry.text.trim().is_empty() {
                entry.preview.trim()
            } else {
                entry.text.trim()
            };
            if body.is_empty() {
                out.push_str("_(no text content)_\n\n");
            } else {
                for line in body.lines() {
                    let _ = writeln!(out, "> {}", line.trim_end());
                }
                out.push('\n');
            }
        }
        fs::write(&target, out)
            .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        Ok(target)
    }
}

impl App {
    pub fn bookmark_account_key(&self) -> String {
        self.active_account
            .as_ref()
            .map(|account| account.0.clone())
            .unwrap_or_default()
    }

    pub fn active_bookmarks(&self) -> Vec<&BookmarkEntry> {
        self.bookmarks
            .entries_for_account(&self.bookmark_account_key())
    }

    pub fn active_bookmark_count(&self) -> usize {
        self.bookmarks.account_count(&self.bookmark_account_key())
    }

    pub fn is_message_bookmarked(&self, peer_id: PeerId, message_id: MessageId) -> bool {
        self.bookmarks
            .contains(&self.bookmark_account_key(), peer_id, message_id)
    }

    pub fn toggle_message_bookmark(
        &mut self,
        message: &Message,
        saved_at: i64,
    ) -> Result<bool, String> {
        let account_id = self.bookmark_account_key();
        let peer = self.main.chat_list.peer(message.peer_id).cloned();
        let link = crate::message_links::message_link_for(message, peer.as_ref());
        let entry = BookmarkEntry::new(message, peer.as_ref(), link, account_id, saved_at);
        self.bookmarks.toggle(entry)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct BookmarkFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    bookmarks: Vec<BookmarkEntry>,
}

fn default_version() -> u32 {
    BOOKMARK_FILE_VERSION
}

#[derive(Debug, Serialize)]
struct BookmarkExport<'a> {
    exported_at: i64,
    account_id: &'a str,
    count: usize,
    bookmarks: Vec<&'a BookmarkEntry>,
}

fn normalize_entries(mut entries: Vec<BookmarkEntry>) -> Vec<BookmarkEntry> {
    sort_entries(&mut entries);
    let mut seen = HashSet::new();
    entries
        .retain(|entry| seen.insert((entry.account_id.clone(), entry.peer_id, entry.message_id)));
    entries
}

fn sort_entries(entries: &mut [BookmarkEntry]) {
    entries.sort_by(|a, b| {
        b.saved_at
            .cmp(&a.saved_at)
            .then_with(|| b.peer_id.cmp(&a.peer_id))
            .then_with(|| b.message_id.cmp(&a.message_id))
            .then_with(|| a.account_id.cmp(&b.account_id))
    });
}

fn write_entries(path: &Path, entries: &[BookmarkEntry]) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    let file = BookmarkFile {
        version: BOOKMARK_FILE_VERSION,
        bookmarks: entries.to_vec(),
    };
    let rendered = serde_json::to_string_pretty(&file)
        .map_err(|error| format!("could not encode bookmarks: {error}"))?;
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temp, rendered)
        .map_err(|error| format!("could not write {}: {error}", temp.display()))?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("could not replace {}: {error}", path.display())
    })
}

fn export_target(
    directory: &Path,
    account_id: &str,
    now: i64,
    format: BookmarkExportFormat,
) -> Result<PathBuf, String> {
    fs::create_dir_all(directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    let account = if account_id.is_empty() {
        "local".to_string()
    } else {
        sanitize_filename(account_id)
    };
    let extension = format.extension();
    let base = safe_output_path(
        directory,
        &format!("tgx-bookmarks-{account}-{now}.{extension}"),
    )?;
    choose_suffix_output_path(&base, |path| path.exists())
}

/// Format a Unix timestamp (UTC) as `YYYY-MM-DD HH:MM UTC` without external
/// date dependencies.
pub fn format_timestamp(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86_400);
    let seconds = timestamp.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        seconds / 3600,
        (seconds % 3600) / 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Media, MediaId, MediaKind, PeerKind, SendState};

    fn message(id: i32, peer_id: i64, text: &str) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(peer_id),
            sender_id: None,
            date: 1_700_000_000,
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    fn peer(id: i64, name: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::Channel,
            username: None,
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn entry(account: &str, peer_id: i64, id: i32, text: &str, saved_at: i64) -> BookmarkEntry {
        let message = message(id, peer_id, text);
        let peer = peer(peer_id, "Saved Chat");
        BookmarkEntry::new(
            &message,
            Some(&peer),
            Some(format!("https://t.me/c/{peer_id}/{id}")),
            account.to_string(),
            saved_at,
        )
    }

    #[test]
    fn toggle_persists_per_account_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(BOOKMARK_FILE_NAME);
        let mut state = BookmarkState::load(path.clone());
        assert!(state.entries.is_empty());

        assert!(state.toggle(entry("1", 10, 5, "hello", 100)).unwrap());
        assert!(!state.toggle(entry("1", 10, 5, "hello", 100)).unwrap());
        assert!(state.toggle(entry("1", 10, 6, "second", 200)).unwrap());
        assert!(state.toggle(entry("2", 20, 7, "other", 300)).unwrap());
        assert_eq!(state.account_count("1"), 1);
        assert_eq!(state.account_count("2"), 1);
        assert!(state.contains("1", PeerId(10), MessageId(6)));

        let reloaded = BookmarkState::load(path);
        assert_eq!(reloaded.account_count("1"), 1);
        assert_eq!(reloaded.account_count("2"), 1);
        assert_eq!(reloaded.entries[0].text, "other");
        assert_eq!(reloaded.entries_for_account("1")[0].text, "second");
    }

    #[test]
    fn remove_clear_and_corrupt_file_handling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(BOOKMARK_FILE_NAME);
        let mut state = BookmarkState::load(path.clone());
        state.toggle(entry("1", 10, 5, "a", 100)).unwrap();
        state.toggle(entry("1", 10, 6, "b", 200)).unwrap();
        assert!(state.remove("1", PeerId(10), MessageId(5)).unwrap());
        assert!(!state.remove("1", PeerId(10), MessageId(5)).unwrap());
        assert_eq!(state.account_count("1"), 1);
        state.toggle(entry("2", 20, 8, "other", 300)).unwrap();
        assert_eq!(state.clear_account("1").unwrap(), 1);
        assert!(state.entries_for_account("1").is_empty());
        assert_eq!(state.account_count("2"), 1);
        assert_eq!(state.clear_account("2").unwrap(), 1);
        assert!(state.entries.is_empty());

        fs::write(&path, "not json").unwrap();
        assert!(BookmarkState::load(path).entries.is_empty());
    }

    #[test]
    fn media_only_bookmarks_keep_preview_label() {
        let mut message = message(9, 44, "   ");
        message.media = Some(Media {
            id: MediaId("m".into()),
            kind: MediaKind::Video,
            mime_type: None,
            size: None,
            file_name: Some("clip.mkv".into()),
            width: None,
            height: None,
            duration: None,
            downloadable: true,
            waveform: None,
        });
        let bookmark = BookmarkEntry::new(&message, None, None, "1".into(), 10);
        assert_eq!(bookmark.chat_name, "Chat 44");
        assert_eq!(bookmark.preview, "Video");
        assert_eq!(bookmark.text, "   ");
    }

    #[test]
    fn exports_json_and_markdown_and_avoids_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = BookmarkState::load(dir.path().join(BOOKMARK_FILE_NAME));
        state
            .toggle(entry("42", 10, 5, "first line\nsecond line", 100))
            .unwrap();
        state.toggle(entry("42", 10, 6, "second", 200)).unwrap();
        let out_dir = dir.path().join("exports");

        let json_path = state.export_json("42", &out_dir, 500).unwrap();
        let raw = fs::read_to_string(&json_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["count"], 2);
        assert_eq!(parsed["bookmarks"][0]["text"], "second");
        assert_eq!(parsed["bookmarks"][1]["chat_name"], "Saved Chat");
        assert_eq!(parsed["bookmarks"][1]["link"], "https://t.me/c/10/5");

        let json_collision = state.export_json("42", &out_dir, 500).unwrap();
        assert_ne!(json_path, json_collision);
        assert!(json_collision.exists());

        let md_path = state.export_markdown("42", &out_dir, 501).unwrap();
        let markdown = fs::read_to_string(&md_path).unwrap();
        assert!(markdown.contains("# Telegram Bookmarks"));
        assert!(markdown.contains("## Saved Chat"));
        assert!(markdown.contains("> first line"));
        assert!(markdown.contains("> second line"));
        assert!(markdown.contains("https://t.me/c/10/5"));
        assert!(markdown.contains("Messages: 2"));
    }

    #[test]
    fn timestamps_format_utc_without_external_dates() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13 UTC");
    }
}
