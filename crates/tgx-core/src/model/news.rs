use serde::{Deserialize, Serialize};

use super::{Message, MessageId, Peer, PeerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewsFeedType {
    ForYou,
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsPosition {
    pub date: i64,
    pub peer_id: PeerId,
    pub message_id: MessageId,
}

impl NewsPosition {
    /// Returns true when `self` is newer than `other` in Telegram feed order.
    pub fn is_newer_than(&self, other: &Self) -> bool {
        if self.date != other.date {
            return self.date > other.date;
        }
        if self.peer_id != other.peer_id {
            return self.peer_id.0 < other.peer_id.0;
        }
        self.message_id.0 > other.message_id.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsPost {
    pub peer: Peer,
    pub message: Message,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsFeedPage {
    pub feed_type: NewsFeedType,
    #[serde(default)]
    pub posts: Vec<NewsPost>,
    #[serde(default)]
    pub next_position: Option<NewsPosition>,
    #[serde(default)]
    pub read_max_position: Option<NewsPosition>,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub replace: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation_id: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_positions_follow_feed_order() {
        let older = NewsPosition {
            date: 100,
            peer_id: PeerId(20),
            message_id: MessageId(5),
        };
        let same_second_smaller_peer = NewsPosition {
            date: 100,
            peer_id: PeerId(10),
            message_id: MessageId(1),
        };
        let newer = NewsPosition {
            date: 101,
            peer_id: PeerId(99),
            message_id: MessageId(1),
        };
        assert!(same_second_smaller_peer.is_newer_than(&older));
        assert!(newer.is_newer_than(&same_second_smaller_peer));
        assert!(!older.is_newer_than(&newer));
    }
}
