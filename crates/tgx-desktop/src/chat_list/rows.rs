//! Chat list row view models and folder tabs.

use tgx_core::api::Command;
pub use tgx_core::model::dialog_matches_folder;
use tgx_core::model::{
    is_archive_folder, Dialog, Folder, FolderId, Message, MessageId, Peer, PeerId,
};
use tgx_core::session::unix_timestamp;

use crate::i18n::MessageKey;
use crate::local_folders::LocalFolderId;

pub const AVATAR_COLORS: [u32; 6] = [0x4A96D6, 0xD95D65, 0x52B052, 0xE28445, 0x8976D6, 0x45A8B8];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    pub peer_id: PeerId,
    pub title: String,
    pub avatar_initials: String,
    pub avatar_color: u32,
    pub avatar_path: Option<String>,
    pub last_message: String,
    pub last_message_time: Option<String>,
    pub unread_count: u32,
    pub pinned: bool,
    pub muted: bool,
    pub typing: bool,
    /// Target message for search-hit rows; regular chat rows use `None`.
    pub message_id: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTab {
    /// Remote Telegram folder id; `None` means All or a local folder.
    pub folder_id: Option<FolderId>,
    /// Set for local-only folders managed on this device.
    pub local_folder_id: Option<LocalFolderId>,
    pub title: String,
    pub chat_count: usize,
    pub unread_count: u32,
    pub active: bool,
}

impl FolderTab {
    pub fn is_local(&self) -> bool {
        self.local_folder_id.is_some()
    }

    pub fn is_all(&self) -> bool {
        self.folder_id.is_none() && self.local_folder_id.is_none()
    }

    pub fn title_key(&self) -> Option<MessageKey> {
        self.is_all().then_some(MessageKey::MainFoldersAll)
    }
}

pub fn avatar_color(peer_id: PeerId) -> u32 {
    let index = (peer_id.0.unsigned_abs() as usize) % AVATAR_COLORS.len();
    AVATAR_COLORS[index]
}

pub fn avatar_initials(title: &str) -> String {
    let mut initials = String::new();
    for word in title.split_whitespace() {
        if let Some(ch) = word.chars().next() {
            initials.extend(ch.to_uppercase());
        }
        if initials.chars().count() == 2 {
            break;
        }
    }
    if initials.is_empty() {
        initials.push('?');
    }
    initials
}

pub fn format_time(timestamp: i64) -> String {
    let secs = timestamp.rem_euclid(86_400);
    format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

pub const MAX_UNREAD_DISPLAY: u32 = 99_999;

pub fn format_unread_count(count: u32) -> String {
    if count > MAX_UNREAD_DISPLAY {
        format!("{MAX_UNREAD_DISPLAY}+")
    } else {
        count.to_string()
    }
}

/// Whether a dialog is muted at `now`.
pub fn dialog_is_muted(dialog: &Dialog, now: i64) -> bool {
    dialog
        .mute_until
        .is_some_and(|until| until > now || until == i64::MAX)
}

pub fn row_for(
    dialog: &Dialog,
    peer: Option<&Peer>,
    preview: Option<&str>,
    typing: bool,
) -> ChatRow {
    let title = peer
        .map(|peer| peer.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Chat {}", dialog.peer_id.0));
    let now = unix_timestamp() as i64;
    let muted = dialog_is_muted(dialog, now);
    ChatRow {
        peer_id: dialog.peer_id,
        title: title.clone(),
        avatar_initials: avatar_initials(&title),
        avatar_color: avatar_color(dialog.peer_id),
        avatar_path: peer.and_then(|peer| peer.avatar_ref.clone()),
        last_message: preview.unwrap_or_default().to_string(),
        last_message_time: dialog.last_message_date.map(format_time),
        unread_count: dialog.unread_count,
        pinned: dialog.pinned,
        muted,
        typing,
        message_id: None,
    }
}

/// Build a chat-row view model for a local-folder peer that is not an
/// existing dialog (for example a public channel added by username without
/// joining).
pub fn local_peer_row_for(peer: &Peer) -> ChatRow {
    let title = peer.display_name.trim().to_string();
    let title = if title.is_empty() {
        format!("Chat {}", peer.id.0)
    } else {
        title
    };
    let detail = peer
        .username
        .as_deref()
        .filter(|username| !username.trim().is_empty())
        .map(|username| format!("@{} · Not joined", username.trim()))
        .unwrap_or_else(|| "Not joined".to_string());
    ChatRow {
        peer_id: peer.id,
        title: title.clone(),
        avatar_initials: avatar_initials(&title),
        avatar_color: avatar_color(peer.id),
        avatar_path: peer.avatar_ref.clone(),
        last_message: detail,
        last_message_time: None,
        unread_count: 0,
        pinned: false,
        muted: false,
        typing: false,
        message_id: None,
    }
}

/// Build a chat-row view model for a global peer search hit that has no local
/// dialog yet (Telegram Desktop's "Global search results" section).
pub fn peer_search_row_for(peer: &Peer) -> ChatRow {
    let title = peer.display_name.trim().to_string();
    let title = if title.is_empty() {
        format!("Chat {}", peer.id.0)
    } else {
        title
    };
    ChatRow {
        peer_id: peer.id,
        title: title.clone(),
        avatar_initials: avatar_initials(&title),
        avatar_color: avatar_color(peer.id),
        avatar_path: peer.avatar_ref.clone(),
        last_message: peer
            .username
            .as_deref()
            .filter(|username| !username.is_empty())
            .map(|username| format!("@{username}"))
            .unwrap_or_default(),
        last_message_time: None,
        unread_count: 0,
        pinned: false,
        muted: false,
        typing: false,
        message_id: None,
    }
}

/// Build a chat-row view model for a message search hit. The row keeps the
/// peer avatar/title while showing the matched message snippet and time so
/// clicking it can jump straight to that message.
pub fn message_row_for(dialog: Option<&Dialog>, peer: Option<&Peer>, message: &Message) -> ChatRow {
    let title = peer
        .map(|peer| peer.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Chat {}", message.peer_id.0));
    let now = unix_timestamp() as i64;
    let muted = dialog.is_some_and(|dialog| dialog_is_muted(dialog, now));
    ChatRow {
        peer_id: message.peer_id,
        title: title.clone(),
        avatar_initials: avatar_initials(&title),
        avatar_color: avatar_color(message.peer_id),
        avatar_path: peer.and_then(|peer| peer.avatar_ref.clone()),
        last_message: message.preview_line().unwrap_or_default(),
        last_message_time: Some(format_time(message.date)),
        unread_count: 0,
        pinned: false,
        muted,
        typing: false,
        message_id: Some(message.id),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatListContextMenu {
    pub peer_id: PeerId,
    pub anchor: Option<(i32, i32)>,
    pub folder_menu_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderMenuItem {
    pub folder_id: FolderId,
    pub title: String,
    pub emoticon: Option<String>,
    pub checked: bool,
}

/// Build the "Add to folder" submenu entries for a chat row.
pub fn folder_menu_items(
    dialog: Option<&Dialog>,
    peer: Option<&Peer>,
    folders: &[Folder],
) -> Vec<FolderMenuItem> {
    folders
        .iter()
        .filter(|folder| !is_archive_folder(folder.id))
        .map(|folder| FolderMenuItem {
            folder_id: folder.id,
            title: folder.title.clone(),
            emoticon: folder.emoticon.clone(),
            checked: dialog.is_some_and(|dialog| dialog_matches_folder(dialog, peer, folder)),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatContextAction {
    Pin,
    Mute,
    MarkRead,
    MarkUnread,
    Archive,
    LeaveChat,
}

impl ChatContextAction {
    pub const ALL: &'static [ChatContextAction] = &[
        Self::Pin,
        Self::Mute,
        Self::MarkRead,
        Self::MarkUnread,
        Self::Archive,
        Self::LeaveChat,
    ];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Pin => MessageKey::MainActionPin,
            Self::Mute => MessageKey::MainActionMute,
            Self::MarkRead => MessageKey::MainActionMarkRead,
            Self::MarkUnread => MessageKey::MainActionMarkUnread,
            Self::Archive => MessageKey::MainActionArchive,
            Self::LeaveChat => MessageKey::MainActionLeaveGroup,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextActionOutcome {
    Command(Command),
    Deferred {
        action: ChatContextAction,
        message: MessageKey,
    },
    Error {
        message: MessageKey,
    },
}

pub fn context_action_outcome(
    peer_id: PeerId,
    action: ChatContextAction,
    dialog: Option<&Dialog>,
) -> ContextActionOutcome {
    let Some(dialog) = dialog else {
        return ContextActionOutcome::Error {
            message: MessageKey::MainChatNotFound,
        };
    };
    match action {
        ChatContextAction::MarkRead => ContextActionOutcome::Command(Command::MarkRead {
            peer_id,
            up_to_message_id: dialog.last_message_id.unwrap_or(MessageId(0)),
        }),
        ChatContextAction::LeaveChat => {
            ContextActionOutcome::Command(Command::LeaveChat { peer_id })
        }
        ChatContextAction::Pin
        | ChatContextAction::Mute
        | ChatContextAction::MarkUnread
        | ChatContextAction::Archive => ContextActionOutcome::Deferred {
            action,
            message: MessageKey::MainActionUnavailable,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_unread_count_caps_at_99999_plus() {
        assert_eq!(format_unread_count(0), "0");
        assert_eq!(format_unread_count(999), "999");
        assert_eq!(format_unread_count(99_999), "99999");
        assert_eq!(format_unread_count(100_000), "99999+");
        assert_eq!(format_unread_count(u32::MAX), "99999+");
    }

    #[test]
    fn dialog_is_muted_handles_forever_and_expired_deadlines() {
        let mut dialog = Dialog {
            peer_id: PeerId(10),
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: None,
            last_message_date: None,
            mute_until: None,
            sort_key: 1,
        };
        assert!(!dialog_is_muted(&dialog, 100));
        dialog.mute_until = Some(i64::MAX);
        assert!(dialog_is_muted(&dialog, 100));
        dialog.mute_until = Some(200);
        assert!(dialog_is_muted(&dialog, 100));
        assert!(!dialog_is_muted(&dialog, 200));
    }
}
