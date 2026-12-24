use serde::{Deserialize, Serialize};

use super::community::MessageReaction;
use super::ids::{LocalMessageId, MessageId, PeerId};
use super::media::Media;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageEntity {
    pub kind: String,
    pub offset: u32,
    pub length: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Custom emoji document id for `custom_emoji` entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    Pending,
    #[default]
    Sent,
    Failed,
}

/// Channel post comment-thread metadata exposed by Telegram's `messageReplies`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageComments {
    pub count: u32,
}

/// Protocol-independent message model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub peer_id: PeerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<PeerId>,
    pub date: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_date: Option<i64>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub entities: Vec<MessageEntity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Media>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grouped_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward_from: Option<String>,
    #[serde(default)]
    pub outbound: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(default)]
    pub reactions: Vec<MessageReaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<MessageComments>,
    #[serde(default)]
    pub send_state: SendState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_id: Option<LocalMessageId>,
}
