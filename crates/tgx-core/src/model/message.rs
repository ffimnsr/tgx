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

impl Message {
    /// One-line chat-list preview: message text, media label, or service text.
    pub fn preview_line(&self) -> Option<String> {
        let text = self.text.trim();
        if !text.is_empty() {
            return Some(first_line(text));
        }
        if let Some(media) = &self.media {
            return Some(media.kind.label().to_string());
        }
        let service = self.service.as_deref()?.trim();
        if service.is_empty() {
            return None;
        }
        Some(first_line(service))
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or(text).to_string()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MediaId, MediaKind};

    fn message(text: &str) -> Message {
        Message {
            id: MessageId(1),
            peer_id: PeerId(1),
            sender_id: None,
            date: 0,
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

    fn media(kind: MediaKind) -> Media {
        Media {
            id: MediaId("m-1".to_string()),
            kind,
            mime_type: None,
            size: None,
            file_name: None,
            width: None,
            height: None,
            duration: None,
            downloadable: true,
            waveform: None,
        }
    }

    #[test]
    fn preview_line_prefers_first_text_line() {
        assert_eq!(
            message("  hello\nsecond line").preview_line().as_deref(),
            Some("hello")
        );
    }

    #[test]
    fn preview_line_falls_back_to_media_then_service() {
        let mut photo = message("  \n");
        photo.media = Some(media(MediaKind::Photo));
        assert_eq!(photo.preview_line().as_deref(), Some("Photo"));

        let mut service = message("");
        service.service = Some("Ada pinned a message\nextra".to_string());
        assert_eq!(
            service.preview_line().as_deref(),
            Some("Ada pinned a message")
        );

        assert_eq!(message("  ").preview_line(), None);
    }
}
