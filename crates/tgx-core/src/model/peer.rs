use serde::{Deserialize, Serialize};

use super::ids::PeerId;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerKind {
    User,
    Bot,
    Group,
    Supergroup,
    Channel,
    #[default]
    Unknown,
}

/// Channel/group membership state reported by Telegram peer metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerMembership {
    #[serde(default = "default_true")]
    pub joined: bool,
    #[serde(default)]
    pub in_news: bool,
    #[serde(default)]
    pub join_request: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PeerMembership {
    fn default() -> Self {
        Self {
            joined: true,
            in_news: false,
            join_request: false,
        }
    }
}

/// Effective sending rights for the logged-in account in a chat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSendPermissions {
    #[serde(default)]
    pub can_send_text: bool,
    #[serde(default)]
    pub can_send_media: bool,
    #[serde(default)]
    pub membership: PeerMembership,
}

impl ChatSendPermissions {
    pub const fn allow_all() -> Self {
        Self {
            can_send_text: true,
            can_send_media: true,
            membership: PeerMembership {
                joined: true,
                in_news: false,
                join_request: false,
            },
        }
    }

    pub const fn none() -> Self {
        Self {
            can_send_text: false,
            can_send_media: false,
            membership: PeerMembership {
                joined: true,
                in_news: false,
                join_request: false,
            },
        }
    }

    pub const fn can_send_anything(self) -> bool {
        self.can_send_text || self.can_send_media
    }
}

/// Protocol-independent peer summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: PeerId,
    #[serde(default)]
    pub kind: PeerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default)]
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_ref: Option<String>,
    /// Effective posting rights when known from dialog/channel metadata.
    /// Broadcast channels default to read-only until explicitly allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_permissions: Option<ChatSendPermissions>,
}

impl Peer {
    pub fn membership(&self) -> PeerMembership {
        self.send_permissions
            .map(|permissions| permissions.membership)
            .unwrap_or_default()
    }

    pub fn is_unjoined_channel(&self) -> bool {
        matches!(self.kind, PeerKind::Channel | PeerKind::Supergroup) && !self.membership().joined
    }

    /// Reflect a successful channel/group join or News subscription.
    pub fn apply_channel_join(&mut self, as_news: bool) {
        let mut membership = self.membership();
        if as_news {
            membership.in_news = true;
        } else {
            membership.joined = true;
        }
        let mut permissions = self.effective_send_permissions();
        permissions.membership = membership;
        self.send_permissions = Some(permissions);
    }

    /// Resolve effective posting rights with tdesktop-compatible defaults.
    pub fn effective_send_permissions(&self) -> ChatSendPermissions {
        match self.kind {
            PeerKind::User | PeerKind::Bot | PeerKind::Unknown => ChatSendPermissions::allow_all(),
            PeerKind::Channel => self
                .send_permissions
                .unwrap_or_else(ChatSendPermissions::none),
            PeerKind::Group | PeerKind::Supergroup => self
                .send_permissions
                .unwrap_or_else(ChatSendPermissions::allow_all),
        }
    }
}
