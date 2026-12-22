use serde::{Deserialize, Serialize};

use super::ids::{FolderId, MessageId, PeerId};

/// Protocol-independent dialog/chat-list entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dialog {
    pub peer_id: PeerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<FolderId>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub unread_count: u32,
    #[serde(default)]
    pub read_inbox_max_id: i32,
    #[serde(default)]
    pub read_outbox_max_id: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message_date: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_until: Option<i64>,
    #[serde(default)]
    pub sort_key: i64,
}
