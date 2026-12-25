//! Local-only chat folders: JSON persistence, folder/entry management, and
//! manager modal state.
//!
//! Local folders stay on this device and are scoped by account id like
//! bookmarks. They can hold existing chats plus public channels, groups, and
//! users added by `@username` without joining them. Persistence is a single
//! `local_folders.json` beside the app config.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tgx_core::model::{Peer, PeerId};

use crate::app::App;
use crate::deep_links::{parse_deep_link, DeepLinkAction};

pub const LOCAL_FOLDER_FILE_NAME: &str = "local_folders.json";
pub const MAX_LOCAL_FOLDERS_PER_ACCOUNT: usize = 50;
pub const MAX_LOCAL_FOLDER_ENTRIES: usize = 500;
pub const LOCAL_FOLDER_NAME_MAX_CHARS: usize = 64;
const LOCAL_FOLDER_FILE_VERSION: u32 = 1;

/// Stable per-account local folder identifier. IDs are positive; the chat-list
/// persistence layer encodes them as negative `FolderId` values so they never
/// collide with Telegram dialog filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalFolderId(pub i32);

impl std::fmt::Display for LocalFolderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFolderEntry {
    pub peer: Peer,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFolder {
    pub id: LocalFolderId,
    pub name: String,
    #[serde(default)]
    pub entries: Vec<LocalFolderEntry>,
    #[serde(default)]
    pub created_at: i64,
}

impl LocalFolder {
    pub fn contains_peer(&self, peer_id: PeerId) -> bool {
        self.entries.iter().any(|entry| entry.peer.id == peer_id)
    }

    pub fn entry(&self, peer_id: PeerId) -> Option<&LocalFolderEntry> {
        self.entries.iter().find(|entry| entry.peer.id == peer_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFolderNotice {
    pub text: String,
    pub is_error: bool,
}

impl LocalFolderNotice {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLocalFolderAdd {
    pub folder_id: LocalFolderId,
    pub username: String,
    pub started_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalFolderAddTarget {
    Username(String),
    Peer(PeerId),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalFoldersState {
    pub path: PathBuf,
    accounts: BTreeMap<String, LocalFolderAccount>,
    pub open: bool,
    pub selected: Option<LocalFolderId>,
    pub name_input: String,
    pub rename_input: String,
    pub add_input: String,
    pub pending_add: Option<PendingLocalFolderAdd>,
    pub notice: Option<LocalFolderNotice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
struct LocalFolderAccount {
    #[serde(default)]
    next_id: i64,
    #[serde(default)]
    folders: Vec<LocalFolder>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LocalFolderFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    accounts: BTreeMap<String, LocalFolderAccount>,
}

fn default_version() -> u32 {
    LOCAL_FOLDER_FILE_VERSION
}

impl LocalFoldersState {
    pub fn load(path: PathBuf) -> Self {
        let accounts = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<LocalFolderFile>(&raw).ok())
            .map(|file| normalize_accounts(file.accounts))
            .unwrap_or_default();
        Self {
            path,
            accounts,
            ..Self::default()
        }
    }

    pub fn folders_for_account(&self, account_id: &str) -> &[LocalFolder] {
        self.accounts
            .get(account_id)
            .map(|account| account.folders.as_slice())
            .unwrap_or(&[])
    }

    pub fn folder(&self, account_id: &str, folder_id: LocalFolderId) -> Option<&LocalFolder> {
        self.folders_for_account(account_id)
            .iter()
            .find(|folder| folder.id == folder_id)
    }

    pub fn folder_name(&self, account_id: &str, folder_id: LocalFolderId) -> Option<String> {
        self.folder(account_id, folder_id)
            .map(|folder| folder.name.clone())
    }

    pub fn selected_folder(&self, account_id: &str) -> Option<&LocalFolder> {
        let id = self.selected?;
        self.folder(account_id, id)
    }

    pub fn contains(&self, account_id: &str, folder_id: LocalFolderId, peer_id: PeerId) -> bool {
        self.folder(account_id, folder_id)
            .is_some_and(|folder| folder.contains_peer(peer_id))
    }

    pub fn create_folder(
        &mut self,
        account_id: &str,
        name: &str,
        now: i64,
    ) -> Result<LocalFolderId, String> {
        let name = normalize_folder_name(name)?;
        let mut accounts = self.accounts.clone();
        let account = accounts.entry(account_id.to_string()).or_default();
        if account.folders.len() >= MAX_LOCAL_FOLDERS_PER_ACCOUNT {
            return Err("Local folder limit reached".to_string());
        }
        if account
            .folders
            .iter()
            .any(|folder| folder.name.eq_ignore_ascii_case(&name))
        {
            return Err("A local folder with that name already exists".to_string());
        }
        let next = account.next_id.max(1);
        if next > i64::from(i32::MAX) {
            return Err("Local folder id limit reached".to_string());
        }
        let id = LocalFolderId(next as i32);
        account.next_id = next + 1;
        account.folders.push(LocalFolder {
            id,
            name,
            entries: Vec::new(),
            created_at: now,
        });
        self.write_accounts(&accounts)?;
        self.accounts = accounts;
        Ok(id)
    }

    pub fn rename_folder(
        &mut self,
        account_id: &str,
        folder_id: LocalFolderId,
        name: &str,
    ) -> Result<bool, String> {
        let name = normalize_folder_name(name)?;
        let mut accounts = self.accounts.clone();
        let account = accounts
            .get_mut(account_id)
            .ok_or_else(|| "Local folder not found".to_string())?;
        if account
            .folders
            .iter()
            .any(|folder| folder.id != folder_id && folder.name.eq_ignore_ascii_case(&name))
        {
            return Err("A local folder with that name already exists".to_string());
        }
        let folder = account
            .folders
            .iter_mut()
            .find(|folder| folder.id == folder_id)
            .ok_or_else(|| "Local folder not found".to_string())?;
        if folder.name == name {
            return Ok(false);
        }
        folder.name = name;
        self.write_accounts(&accounts)?;
        self.accounts = accounts;
        Ok(true)
    }

    pub fn delete_folder(
        &mut self,
        account_id: &str,
        folder_id: LocalFolderId,
    ) -> Result<bool, String> {
        let mut accounts = self.accounts.clone();
        let Some(account) = accounts.get_mut(account_id) else {
            return Ok(false);
        };
        let before = account.folders.len();
        account.folders.retain(|folder| folder.id != folder_id);
        if account.folders.len() == before {
            return Ok(false);
        }
        self.write_accounts(&accounts)?;
        self.accounts = accounts;
        Ok(true)
    }

    pub fn add_peer(
        &mut self,
        account_id: &str,
        folder_id: LocalFolderId,
        peer: Peer,
        now: i64,
    ) -> Result<bool, String> {
        if peer.id.0 == 0 {
            return Err("Chat is not available for local folders".to_string());
        }
        let mut accounts = self.accounts.clone();
        let account = accounts
            .get_mut(account_id)
            .ok_or_else(|| "Local folder not found".to_string())?;
        let folder = account
            .folders
            .iter_mut()
            .find(|folder| folder.id == folder_id)
            .ok_or_else(|| "Local folder not found".to_string())?;
        if let Some(existing) = folder
            .entries
            .iter_mut()
            .find(|entry| entry.peer.id == peer.id)
        {
            if existing.peer != peer {
                existing.peer = peer;
                self.write_accounts(&accounts)?;
                self.accounts = accounts;
            }
            return Ok(false);
        }
        if folder.entries.len() >= MAX_LOCAL_FOLDER_ENTRIES {
            return Err("Local folder is full".to_string());
        }
        folder.entries.push(LocalFolderEntry {
            peer,
            added_at: now,
        });
        self.write_accounts(&accounts)?;
        self.accounts = accounts;
        Ok(true)
    }

    pub fn remove_peer(
        &mut self,
        account_id: &str,
        folder_id: LocalFolderId,
        peer_id: PeerId,
    ) -> Result<bool, String> {
        let mut accounts = self.accounts.clone();
        let Some(account) = accounts.get_mut(account_id) else {
            return Ok(false);
        };
        let Some(folder) = account
            .folders
            .iter_mut()
            .find(|folder| folder.id == folder_id)
        else {
            return Ok(false);
        };
        let before = folder.entries.len();
        folder.entries.retain(|entry| entry.peer.id != peer_id);
        if folder.entries.len() == before {
            return Ok(false);
        }
        self.write_accounts(&accounts)?;
        self.accounts = accounts;
        Ok(true)
    }

    /// Reset manager inputs and make sure the selected folder still belongs to
    /// the active account.
    pub fn prepare_open(&mut self, account_id: &str) {
        let folders = self.folders_for_account(account_id);
        let selected_exists = self
            .selected
            .is_some_and(|id| folders.iter().any(|folder| folder.id == id));
        if !selected_exists {
            self.selected = folders.first().map(|folder| folder.id);
        }
        self.rename_input = self
            .selected_folder(account_id)
            .map(|folder| folder.name.clone())
            .unwrap_or_default();
        self.name_input.clear();
        self.add_input.clear();
        self.pending_add = None;
        self.notice = None;
    }

    pub fn select(&mut self, account_id: &str, folder_id: LocalFolderId) -> bool {
        let Some(name) = self
            .folder(account_id, folder_id)
            .map(|folder| folder.name.clone())
        else {
            return false;
        };
        self.selected = Some(folder_id);
        self.rename_input = name;
        self.notice = None;
        true
    }

    fn write_accounts(
        &self,
        accounts: &BTreeMap<String, LocalFolderAccount>,
    ) -> Result<(), String> {
        write_accounts_file(&self.path, accounts)
    }
}

fn write_accounts_file(
    path: &Path,
    accounts: &BTreeMap<String, LocalFolderAccount>,
) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    let file = LocalFolderFile {
        version: LOCAL_FOLDER_FILE_VERSION,
        accounts: accounts.clone(),
    };
    let rendered = serde_json::to_string_pretty(&file)
        .map_err(|error| format!("could not encode local folders: {error}"))?;
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temp, rendered)
        .map_err(|error| format!("could not write {}: {error}", temp.display()))?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("could not replace {}: {error}", path.display())
    })
}

fn normalize_accounts(
    accounts: BTreeMap<String, LocalFolderAccount>,
) -> BTreeMap<String, LocalFolderAccount> {
    let mut normalized = BTreeMap::new();
    for (account_id, mut account) in accounts {
        let mut seen_folders = HashSet::new();
        let mut max_id = 0i64;
        let folders = account
            .folders
            .into_iter()
            .filter_map(|mut folder| {
                let name = normalize_folder_name(&folder.name).ok()?;
                if folder.id.0 <= 0 || !seen_folders.insert(folder.id) {
                    return None;
                }
                max_id = max_id.max(i64::from(folder.id.0));
                let mut seen_peers = HashSet::new();
                folder
                    .entries
                    .retain(|entry| entry.peer.id.0 != 0 && seen_peers.insert(entry.peer.id));
                folder.entries.truncate(MAX_LOCAL_FOLDER_ENTRIES);
                folder.name = name;
                Some(folder)
            })
            .take(MAX_LOCAL_FOLDERS_PER_ACCOUNT)
            .collect();
        account.folders = folders;
        account.next_id = account.next_id.max(max_id + 1).max(1);
        normalized.insert(account_id, account);
    }
    normalized
}

fn normalize_folder_name(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("Folder name contains invalid characters".to_string());
    }
    let name = raw.trim();
    if name.is_empty() {
        return Err("Folder name cannot be empty".to_string());
    }
    if name.chars().count() > LOCAL_FOLDER_NAME_MAX_CHARS {
        return Err(format!(
            "Folder name must be {LOCAL_FOLDER_NAME_MAX_CHARS} characters or fewer"
        ));
    }
    Ok(name.to_string())
}

fn valid_username(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Parse an `@username`, bare username, t.me/username link, or a known t.me/c
/// link into a local folder add target.
pub fn parse_local_folder_add_target(input: &str) -> Result<LocalFolderAddTarget, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter an @username or t.me link".to_string());
    }
    if trimmed.len() > 2048
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("Enter an @username or t.me link".to_string());
    }
    if let Some(name) = trimmed.strip_prefix('@') {
        if valid_username(name) {
            return Ok(LocalFolderAddTarget::Username(name.to_string()));
        }
        return Err("Enter a valid @username".to_string());
    }
    if valid_username(trimmed) {
        return Ok(LocalFolderAddTarget::Username(trimmed.to_string()));
    }
    match parse_deep_link(trimmed) {
        DeepLinkAction::OpenChat {
            username: Some(username),
            ..
        }
        | DeepLinkAction::OpenMessage {
            username: Some(username),
            ..
        } => Ok(LocalFolderAddTarget::Username(username)),
        DeepLinkAction::OpenChat {
            peer_id: Some(peer_id),
            ..
        }
        | DeepLinkAction::OpenMessage {
            peer_id: Some(peer_id),
            ..
        } => Ok(LocalFolderAddTarget::Peer(peer_id)),
        DeepLinkAction::Join { .. } => Err(
            "Invite links require joining; use a public @username or t.me link instead".to_string(),
        ),
        DeepLinkAction::ExternalUrl { .. } => {
            Err("Only Telegram @usernames and t.me links are supported".to_string())
        }
        DeepLinkAction::OpenChat {
            username: None,
            peer_id: None,
        }
        | DeepLinkAction::OpenMessage {
            username: None,
            peer_id: None,
            ..
        }
        | DeepLinkAction::Unsupported { .. } => {
            Err("Unsupported link; use an @username or t.me/username".to_string())
        }
    }
}

impl App {
    pub fn active_local_folders(&self) -> &[LocalFolder] {
        self.local_folders
            .folders_for_account(&self.bookmark_account_key())
    }

    /// Push the active account's local folders into the chat-list state.
    pub fn sync_local_folders_to_chat_list(&mut self) {
        let account = self.bookmark_account_key();
        let folders = self.local_folders.folders_for_account(&account).to_vec();
        self.main.chat_list.apply_local_folders(folders);
    }

    /// Complete a pending manager add once the runtime resolves an `@username`.
    pub(crate) fn handle_local_folder_peer_resolved(
        &mut self,
        username: &str,
        peer: Option<&Peer>,
    ) -> bool {
        let normalized = username.trim().trim_start_matches('@');
        let Some(pending) = self.local_folders.pending_add.clone() else {
            return false;
        };
        if !pending.username.eq_ignore_ascii_case(normalized) {
            return false;
        }
        self.local_folders.pending_add = None;
        let account = self.bookmark_account_key();
        let folder_name = self
            .local_folders
            .folder_name(&account, pending.folder_id)
            .unwrap_or_else(|| "local folder".to_string());
        let Some(peer) = peer.cloned() else {
            let text = format!("Could not resolve @{normalized}");
            self.local_folders.notice = Some(LocalFolderNotice::error(text.clone()));
            self.push_text_toast(text, None, Instant::now());
            return true;
        };
        let label = peer
            .username
            .clone()
            .unwrap_or_else(|| normalized.to_string());
        let now = tgx_core::session::unix_timestamp() as i64;
        match self
            .local_folders
            .add_peer(&account, pending.folder_id, peer.clone(), now)
        {
            Ok(true) => {
                self.local_folders.add_input.clear();
                self.local_folders.notice = Some(LocalFolderNotice::info(format!(
                    "Added @{label} to {folder_name}"
                )));
                self.main.chat_list.set_peers(vec![peer]);
                self.sync_local_folders_to_chat_list();
                self.push_text_toast(
                    format!("Added @{label} to {folder_name}"),
                    None,
                    Instant::now(),
                );
            }
            Ok(false) => {
                self.local_folders.notice = Some(LocalFolderNotice::info(format!(
                    "@{label} is already in {folder_name}"
                )));
            }
            Err(error) => {
                let text = format!("Could not add @{label}: {error}");
                self.local_folders.notice = Some(LocalFolderNotice::error(text.clone()));
                self.push_text_toast(text, None, Instant::now());
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::PeerKind;

    fn peer(id: i64, name: &str, username: Option<&str>) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::Channel,
            username: username.map(str::to_string),
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    #[test]
    fn folders_persist_per_account_with_create_rename_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCAL_FOLDER_FILE_NAME);
        let mut state = LocalFoldersState::load(path.clone());
        let first = state.create_folder("1", "News", 100).unwrap();
        let second = state.create_folder("2", "Work", 101).unwrap();
        let third = state.create_folder("1", "More", 102).unwrap();
        assert!(first.0 > 0 && second.0 > 0);
        assert_ne!(first, third);
        assert!(state.create_folder("1", "news", 102).is_err());
        assert!(state.create_folder("1", "  ", 103).is_err());
        assert!(state
            .add_peer("1", first, peer(10, "Daily", Some("daily")), 110)
            .unwrap());
        assert!(!state
            .add_peer("1", first, peer(10, "Daily Updated", Some("daily")), 111)
            .unwrap());
        assert!(state.rename_folder("1", first, "World News").unwrap());
        assert_eq!(state.folder_name("1", first).as_deref(), Some("World News"));

        let reloaded = LocalFoldersState::load(path.clone());
        assert_eq!(reloaded.folders_for_account("1").len(), 2);
        assert_eq!(
            reloaded.folder_name("1", first).as_deref(),
            Some("World News")
        );
        assert_eq!(
            reloaded
                .folder("1", first)
                .unwrap()
                .entry(PeerId(10))
                .unwrap()
                .peer
                .display_name,
            "Daily Updated"
        );
        assert_eq!(reloaded.folders_for_account("2").len(), 1);
        assert!(reloaded.folders_for_account("3").is_empty());
        assert!(reloaded.contains("1", first, PeerId(10)));
        assert!(!reloaded.contains("2", second, PeerId(10)));

        let mut state = LocalFoldersState::load(path);
        assert!(state.delete_folder("1", first).unwrap());
        assert!(!state.delete_folder("1", first).unwrap());
        assert_eq!(state.folders_for_account("1").len(), 1);
        assert_eq!(state.folders_for_account("2").len(), 1);
    }

    #[test]
    fn corrupt_file_loads_empty_and_remove_peer_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCAL_FOLDER_FILE_NAME);
        fs::write(&path, "{not json").unwrap();
        let mut state = LocalFoldersState::load(path.clone());
        assert!(state.folders_for_account("1").is_empty());
        let id = state.create_folder("1", "Saved", 1).unwrap();
        assert!(state
            .add_peer("1", id, peer(7, "Seven", Some("seven")), 2)
            .unwrap());
        assert!(state.remove_peer("1", id, PeerId(7)).unwrap());
        assert!(!state.remove_peer("1", id, PeerId(7)).unwrap());
        let reloaded = LocalFoldersState::load(path);
        assert!(reloaded.folder("1", id).unwrap().entries.is_empty());
    }

    #[test]
    fn prepare_open_and_select_reset_manager_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = LocalFoldersState::load(dir.path().join(LOCAL_FOLDER_FILE_NAME));
        assert!(state.folders_for_account("1").is_empty());
        let first = state.create_folder("1", "Alpha", 1).unwrap();
        let second = state.create_folder("1", "Beta", 2).unwrap();
        state.name_input = "draft".into();
        state.add_input = " @someone ".into();
        state.notice = Some(LocalFolderNotice::error("old"));
        state.selected = Some(LocalFolderId(999));
        state.prepare_open("1");
        assert_eq!(state.selected, Some(first));
        assert_eq!(state.rename_input, "Alpha");
        assert!(state.name_input.is_empty());
        assert!(state.add_input.is_empty());
        assert!(state.notice.is_none());
        assert!(state.select("1", second));
        assert_eq!(state.selected, Some(second));
        assert_eq!(state.rename_input, "Beta");
        assert!(!state.select("1", LocalFolderId(999)));
    }

    #[test]
    fn add_target_parser_handles_usernames_links_and_rejections() {
        assert_eq!(
            parse_local_folder_add_target("@Durov").unwrap(),
            LocalFolderAddTarget::Username("Durov".into())
        );
        assert_eq!(
            parse_local_folder_add_target("durov").unwrap(),
            LocalFolderAddTarget::Username("durov".into())
        );
        assert_eq!(
            parse_local_folder_add_target("https://t.me/durov/42").unwrap(),
            LocalFolderAddTarget::Username("durov".into())
        );
        assert_eq!(
            parse_local_folder_add_target("t.me/c/12345/8").unwrap(),
            LocalFolderAddTarget::Peer(PeerId(12345))
        );
        assert!(parse_local_folder_add_target("").is_err());
        assert!(parse_local_folder_add_target("@bad name").is_err());
        assert!(parse_local_folder_add_target("https://t.me/+invite").is_err());
        assert!(parse_local_folder_add_target("https://example.com/durov").is_err());
    }

    #[test]
    fn normalization_repairs_ids_and_duplicate_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(LOCAL_FOLDER_FILE_NAME);
        let file = LocalFolderFile {
            version: 1,
            accounts: BTreeMap::from([(
                "1".to_string(),
                LocalFolderAccount {
                    next_id: 0,
                    folders: vec![
                        LocalFolder {
                            id: LocalFolderId(3),
                            name: "  Trips  ".into(),
                            entries: vec![
                                LocalFolderEntry {
                                    peer: peer(1, "One", None),
                                    added_at: 1,
                                },
                                LocalFolderEntry {
                                    peer: peer(1, "One dup", None),
                                    added_at: 2,
                                },
                                LocalFolderEntry {
                                    peer: peer(0, "Zero", None),
                                    added_at: 3,
                                },
                            ],
                            created_at: 0,
                        },
                        LocalFolder {
                            id: LocalFolderId(3),
                            name: "Duplicate id".into(),
                            entries: Vec::new(),
                            created_at: 0,
                        },
                        LocalFolder {
                            id: LocalFolderId(0),
                            name: "Bad id".into(),
                            entries: Vec::new(),
                            created_at: 0,
                        },
                    ],
                },
            )]),
        };
        fs::write(&path, serde_json::to_string(&file).unwrap()).unwrap();
        let mut state = LocalFoldersState::load(path);
        let folders = state.folders_for_account("1");
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Trips");
        assert_eq!(folders[0].entries.len(), 1);
        let next = state.create_folder("1", "Next", 10).unwrap();
        assert_eq!(next, LocalFolderId(4));
    }
}
