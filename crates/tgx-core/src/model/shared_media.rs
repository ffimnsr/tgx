//! Shared media totals and paged chat-scoped search results.

use serde::{Deserialize, Serialize};

use super::{Message, MessageId, PeerId};

/// Chat-scoped shared media filter matching Telegram's `MessagesFilter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedMediaFilter {
    Photos,
    Videos,
    Files,
    Links,
}

/// One server page of shared media messages ordered newest first.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SharedMediaPage {
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub next_offset_id: Option<MessageId>,
}

/// Server-reported totals for a peer's shared media categories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedMediaCounts {
    pub peer_id: PeerId,
    #[serde(default)]
    pub photos: u32,
    #[serde(default)]
    pub videos: u32,
    #[serde(default)]
    pub files: u32,
    #[serde(default)]
    pub links: u32,
}

impl SharedMediaCounts {
    pub fn new(peer_id: PeerId, photos: u32, videos: u32, files: u32, links: u32) -> Self {
        Self {
            peer_id,
            photos,
            videos,
            files,
            links,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_media_counts_roundtrip() {
        let counts = SharedMediaCounts::new(PeerId(10), 12, 4, 3, 8);
        let json = serde_json::to_string(&counts).unwrap();
        assert_eq!(
            serde_json::from_str::<SharedMediaCounts>(&json).unwrap(),
            counts
        );
    }

    #[test]
    fn shared_media_page_roundtrip() {
        let page = SharedMediaPage {
            messages: Vec::new(),
            total: 42_000,
            next_offset_id: Some(MessageId(99)),
        };
        let json = serde_json::to_string(&page).unwrap();
        assert_eq!(
            serde_json::from_str::<SharedMediaPage>(&json).unwrap(),
            page
        );
    }
}
