//! Global search scopes shared by commands, events, and backends.

use serde::{Deserialize, Serialize};

use crate::model::{Message, Peer, PeerKind};

/// Media/post filter for `messages.searchGlobal`-style global search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalSearchFilter {
    #[default]
    All,
    /// Broadcast channel posts via `messages.searchGlobal` broadcasts-only.
    BroadcastsOnly,
    /// Public posts via `channels.searchPosts` global search.
    Posts,
    Photos,
    Videos,
    Links,
    Files,
    Music,
    Voice,
}

/// Peer search family for `contacts.search`-style global peer lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalPeerKind {
    #[default]
    All,
    Channels,
    Bots,
}

impl GlobalPeerKind {
    pub fn matches(self, peer: &Peer) -> bool {
        match self {
            Self::All => true,
            Self::Channels => peer.kind == PeerKind::Channel,
            Self::Bots => peer.kind == PeerKind::Bot,
        }
    }
}

/// Rate-limit state returned by `channels.checkSearchPostsFlood` for the
/// Telegram Desktop-style Global Search intro in the Posts tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PostsSearchFlood {
    pub query_is_free: bool,
    pub total_daily: u32,
    pub remains: u32,
    pub wait_till: Option<i64>,
    pub stars_amount: u64,
}

/// Global search result page including peer metadata needed to render hits
/// from chats that are not present in the local dialog list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchPage {
    pub messages: Vec<Message>,
    pub peers: Vec<Peer>,
    pub total: u32,
}
