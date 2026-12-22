//! Chat list row view models and folder tabs.

use tgx_core::api::Command;
use tgx_core::model::{Dialog, Folder, FolderId, MessageId, Peer, PeerId};
use tgx_core::session::unix_timestamp;

use crate::i18n::MessageKey;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTab {
    pub folder_id: Option<FolderId>,
    pub title: String,
    pub chat_count: usize,
    pub unread_count: u32,
    pub active: bool,
}

impl FolderTab {
    pub fn title_key(&self) -> Option<MessageKey> {
        self.folder_id
            .is_none()
            .then_some(MessageKey::MainFoldersAll)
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
    let muted = dialog
        .mute_until
        .is_some_and(|until| until > now || until == i64::MAX);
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
    }
}

pub fn dialog_matches_folder(dialog: &Dialog, folder: &Folder) -> bool {
    let peer = dialog.peer_id.0.to_string();
    let mut has_peer_include = false;
    let mut included = false;
    let mut excluded = false;
    for rule in &folder.rules {
        if rule.kind != "peer" {
            continue;
        }
        if rule.include {
            has_peer_include = true;
            if rule.value == peer {
                included = true;
            }
        } else if rule.value == peer {
            excluded = true;
        }
    }
    if excluded {
        return false;
    }
    if has_peer_include {
        included
    } else {
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatContextAction {
    Pin,
    Mute,
    MarkRead,
    Archive,
}

impl ChatContextAction {
    pub const ALL: &'static [ChatContextAction] =
        &[Self::Pin, Self::Mute, Self::MarkRead, Self::Archive];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Pin => MessageKey::MainActionPin,
            Self::Mute => MessageKey::MainActionMute,
            Self::MarkRead => MessageKey::MainActionMarkRead,
            Self::Archive => MessageKey::MainActionArchive,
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
        ChatContextAction::Pin | ChatContextAction::Mute | ChatContextAction::Archive => {
            ContextActionOutcome::Deferred {
                action,
                message: MessageKey::MainActionUnavailable,
            }
        }
    }
}
