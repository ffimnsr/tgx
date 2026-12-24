//! Protocol-independent models for reactions, contacts, invite links, chat
//! administration, and statistics (TD-404, TD-416, TD-417).

use serde::{Deserialize, Serialize};

use super::ids::PeerId;
use super::peer::Peer;

/// One reaction identity: a standard emoji or a custom emoji document.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReactionKind {
    Emoji { emoticon: String },
    CustomEmoji { document_id: i64 },
}

impl ReactionKind {
    pub fn label(&self) -> String {
        match self {
            Self::Emoji { emoticon } => emoticon.clone(),
            Self::CustomEmoji { .. } => "✦".to_string(),
        }
    }
}

/// Aggregated reactions for one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageReaction {
    pub reaction: ReactionKind,
    pub count: u32,
    #[serde(default)]
    pub chosen: bool,
}

/// Emoji offered by Telegram's available reactions list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableReaction {
    pub emoji: String,
    pub title: String,
    #[serde(default)]
    pub premium: bool,
    #[serde(default)]
    pub inactive: bool,
}

/// Exported invite link for a chat or channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InviteLink {
    pub link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub request_needed: bool,
    #[serde(default)]
    pub permanent: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_date: Option<i64>,
}

/// Preview returned when checking an invite link before joining.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InviteInfo {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_count: Option<u32>,
    #[serde(default)]
    pub request_needed: bool,
    #[serde(default)]
    pub already_member: bool,
    #[serde(default)]
    pub public: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_id: Option<PeerId>,
}

/// Administrator rights used when promoting/demoting members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChatAdminRights {
    #[serde(default)]
    pub change_info: bool,
    #[serde(default)]
    pub post_messages: bool,
    #[serde(default)]
    pub edit_messages: bool,
    #[serde(default)]
    pub delete_messages: bool,
    #[serde(default)]
    pub ban_users: bool,
    #[serde(default)]
    pub invite_users: bool,
    #[serde(default)]
    pub pin_messages: bool,
    #[serde(default)]
    pub add_admins: bool,
    #[serde(default)]
    pub anonymous: bool,
    #[serde(default)]
    pub manage_call: bool,
    #[serde(default)]
    pub other: bool,
    #[serde(default)]
    pub manage_topics: bool,
}

impl ChatAdminRights {
    /// Typical moderator rights used by the promote action.
    pub fn moderator() -> Self {
        Self {
            change_info: true,
            delete_messages: true,
            ban_users: true,
            invite_users: true,
            pin_messages: true,
            manage_call: true,
            other: true,
            ..Self::default()
        }
    }

    pub fn has_any(&self) -> bool {
        self.change_info
            || self.post_messages
            || self.edit_messages
            || self.delete_messages
            || self.ban_users
            || self.invite_users
            || self.pin_messages
            || self.add_admins
            || self.anonymous
            || self.manage_call
            || self.other
            || self.manage_topics
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMemberRole {
    #[default]
    Member,
    Administrator,
    Owner,
    Banned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMember {
    pub user: Peer,
    #[serde(default)]
    pub role: ChatMemberRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin_rights: Option<ChatAdminRights>,
}

/// Full chat/channel information plus a page of participants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFullInfo {
    pub peer_id: PeerId,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_count: Option<u32>,
    #[serde(default)]
    pub members: Vec<ChatMember>,
    #[serde(default)]
    pub can_view_stats: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_link: Option<InviteLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatMetric {
    pub label: String,
    pub current: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatEntry {
    pub title: String,
    pub detail: String,
}

/// Normalized channel or supergroup statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatStatistics {
    pub peer_id: PeerId,
    pub is_channel: bool,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub metrics: Vec<StatMetric>,
    #[serde(default)]
    pub top_entries: Vec<StatEntry>,
}

/// Apply a reaction selection to a message's reaction list deterministically.
///
/// `Some(reaction)` replaces the account's chosen reaction; `None` removes it.
pub fn apply_reaction_choice(
    reactions: &mut Vec<MessageReaction>,
    reaction: Option<&ReactionKind>,
) {
    for entry in reactions.iter_mut() {
        if entry.chosen {
            entry.chosen = false;
            entry.count = entry.count.saturating_sub(1);
        }
    }
    reactions.retain(|entry| entry.count > 0);
    let Some(reaction) = reaction else {
        return;
    };
    if let Some(entry) = reactions
        .iter_mut()
        .find(|entry| &entry.reaction == reaction)
    {
        entry.count = entry.count.saturating_add(1);
        entry.chosen = true;
    } else {
        reactions.push(MessageReaction {
            reaction: reaction.clone(),
            count: 1,
            chosen: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_models_roundtrip() {
        let reaction = MessageReaction {
            reaction: ReactionKind::Emoji {
                emoticon: "👍".into(),
            },
            count: 3,
            chosen: true,
        };
        let json = serde_json::to_string(&reaction).unwrap();
        assert_eq!(
            serde_json::from_str::<MessageReaction>(&json).unwrap(),
            reaction
        );
        let custom = ReactionKind::CustomEmoji { document_id: 42 };
        let json = serde_json::to_string(&custom).unwrap();
        assert_eq!(serde_json::from_str::<ReactionKind>(&json).unwrap(), custom);
    }

    #[test]
    fn applying_reaction_choice_toggles_and_replaces() {
        let like = ReactionKind::Emoji {
            emoticon: "👍".into(),
        };
        let fire = ReactionKind::Emoji {
            emoticon: "🔥".into(),
        };
        let mut reactions = vec![MessageReaction {
            reaction: like.clone(),
            count: 2,
            chosen: true,
        }];
        apply_reaction_choice(&mut reactions, Some(&fire));
        assert_eq!(reactions.len(), 2);
        assert!(!reactions[0].chosen);
        assert_eq!(reactions[0].count, 1);
        assert!(reactions[1].chosen);
        assert_eq!(reactions[1].count, 1);
        apply_reaction_choice(&mut reactions, None);
        assert_eq!(reactions.len(), 1);
        assert!(!reactions[0].chosen);
    }

    #[test]
    fn admin_and_invite_models_roundtrip() {
        let link = InviteLink {
            link: "https://t.me/+abc".into(),
            title: Some("Invite".into()),
            request_needed: true,
            permanent: true,
            revoked: false,
            usage: Some(1),
            usage_limit: Some(10),
            expire_date: None,
        };
        let json = serde_json::to_string(&link).unwrap();
        assert_eq!(serde_json::from_str::<InviteLink>(&json).unwrap(), link);

        let info = ChatFullInfo {
            peer_id: PeerId(10),
            title: "News".into(),
            about: Some("News".into()),
            member_count: Some(5),
            members: vec![ChatMember {
                user: Peer {
                    id: PeerId(20),
                    kind: super::super::PeerKind::User,
                    username: Some("alice".into()),
                    display_name: "Alice".into(),
                    phone: None,
                    avatar_ref: None,
                    send_permissions: None,
                },
                role: ChatMemberRole::Administrator,
                rank: Some("Mod".into()),
                admin_rights: Some(ChatAdminRights::moderator()),
            }],
            can_view_stats: true,
            invite_link: Some(link),
        };
        let json = serde_json::to_string(&info).unwrap();
        assert_eq!(serde_json::from_str::<ChatFullInfo>(&json).unwrap(), info);

        let stats = ChatStatistics {
            peer_id: PeerId(10),
            is_channel: true,
            period: Some("7 days".into()),
            metrics: vec![StatMetric {
                label: "Followers".into(),
                current: "120".into(),
                previous: Some("100".into()),
            }],
            top_entries: vec![StatEntry {
                title: "Post #1".into(),
                detail: "10 views".into(),
            }],
        };
        let json = serde_json::to_string(&stats).unwrap();
        assert_eq!(
            serde_json::from_str::<ChatStatistics>(&json).unwrap(),
            stats
        );
    }
}
