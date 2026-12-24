//! Desktop state for reactions, contacts, invite links, group creation, chat
//! administration, and statistics (TD-404, TD-416, TD-417).

use tgx_core::api::{Command, Event};
use tgx_core::model::{
    AvailableReaction, ChatAdminRights, ChatFullInfo, ChatStatistics, InviteInfo, InviteLink,
    Message, MessageId, Peer, PeerId, ReactionKind,
};

use crate::i18n::MessageKey;

pub const FALLBACK_REACTIONS: [&str; 7] = ["👍", "❤️", "🔥", "😂", "😮", "😢", "🎉"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommunityState {
    pub contacts: Vec<Peer>,
    pub contacts_loading: bool,
    pub contacts_error: bool,
    pub contacts_query: String,
    pub contacts_search_pending: bool,
    pub contacts_search_loading: bool,
    pub contacts_search_results: Option<Vec<Peer>>,
    pub add_username: String,
    pub add_phone: String,
    pub add_first_name: String,
    pub add_last_name: String,
    pub blocked: Vec<Peer>,
    pub blocked_loading: bool,
    pub blocked_error: bool,
    pub group_title: String,
    pub group_member_ids: Vec<PeerId>,
    pub group_creating: bool,
    pub group_error: bool,
    pub created_group: Option<Peer>,
    pub invite_input: String,
    pub invite_checking: bool,
    pub invite_joining: bool,
    pub invite_error: bool,
    pub invite_result: Option<InviteInfo>,
    pub exported_invite: Option<(PeerId, InviteLink)>,
    pub exported_loading: bool,
    pub available_reactions: Vec<AvailableReaction>,
    pub reactions_loading: bool,
    pub reactions_error: bool,
    pub reaction_picker: Option<(PeerId, MessageId)>,
    pub admin: Option<ChatFullInfo>,
    pub admin_peer: Option<PeerId>,
    pub admin_loading: bool,
    pub admin_error: bool,
    pub admin_title: String,
    pub stats: Option<ChatStatistics>,
    pub stats_peer: Option<PeerId>,
    pub stats_loading: bool,
    pub stats_error: bool,
    pub join_loading: Option<(PeerId, bool)>,
    pub join_error: Option<PeerId>,
    pub last_error: Option<MessageKey>,
}

impl CommunityState {
    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::AvailableReactionsLoaded { reactions, .. } => {
                self.available_reactions = reactions.clone();
                self.reactions_loading = false;
                self.reactions_error = false;
            }
            Event::AvailableReactionsFailed { .. } => {
                self.reactions_loading = false;
                self.reactions_error = true;
            }
            Event::ContactsLoaded { contacts, .. } => {
                if self.contacts_search_pending {
                    self.contacts_search_pending = false;
                    self.contacts_search_loading = false;
                    self.contacts_search_results = Some(contacts.clone());
                } else {
                    self.contacts = contacts.clone();
                    self.contacts_loading = false;
                    self.contacts_error = false;
                }
            }
            Event::ContactsFailed { .. } => {
                self.contacts_loading = false;
                self.contacts_search_pending = false;
                self.contacts_search_loading = false;
                self.contacts_error = true;
                self.group_creating = false;
                self.group_error = true;
            }
            Event::BlockedPeersLoaded { peers, .. } => {
                self.blocked = peers.clone();
                self.blocked_loading = false;
                self.blocked_error = false;
            }
            Event::ChatCreated { peer, .. } => {
                self.created_group = Some(peer.clone());
                self.group_creating = false;
                self.group_error = false;
                self.group_title.clear();
                self.group_member_ids.clear();
            }
            Event::InviteLinkExported { peer_id, link, .. } => {
                self.exported_invite = Some((*peer_id, link.clone()));
                self.exported_loading = false;
            }
            Event::InviteLinkChecked { info, .. } => {
                self.invite_result = Some(info.clone());
                self.invite_checking = false;
                self.invite_error = false;
            }
            Event::InviteLinkJoined { info, .. } => {
                self.invite_result = Some(info.clone());
                self.invite_joining = false;
                self.invite_error = false;
            }
            Event::InviteLinkFailed { .. } => {
                self.invite_checking = false;
                self.invite_joining = false;
                self.invite_error = true;
                self.exported_loading = false;
            }
            Event::ChatAdminLoaded { info, .. } | Event::ChatAdminUpdated { info, .. } => {
                self.admin_peer = Some(info.peer_id);
                self.admin_title = info.title.clone();
                self.admin = Some(info.clone());
                self.admin_loading = false;
                self.admin_error = false;
            }
            Event::ChatAdminFailed { .. } => {
                self.admin_loading = false;
                self.admin_error = true;
            }
            Event::ChatStatisticsLoaded { statistics, .. } => {
                self.stats_peer = Some(statistics.peer_id);
                self.stats = Some(statistics.clone());
                self.stats_loading = false;
                self.stats_error = false;
            }
            Event::ChatStatisticsFailed { .. } => {
                self.stats_loading = false;
                self.stats_error = true;
            }
            Event::ChatJoined { .. } => {
                self.join_loading = None;
                self.join_error = None;
            }
            Event::ChatJoinFailed { .. } => {
                if let Some((peer_id, _)) = self.join_loading.take() {
                    self.join_error = Some(peer_id);
                }
            }
            Event::ChatLeft { peer_id, .. } => {
                if self.join_loading.is_some_and(|(id, _)| id == *peer_id) {
                    self.join_loading = None;
                }
                if self.join_error == Some(*peer_id) {
                    self.join_error = None;
                }
                if self.admin_peer == Some(*peer_id) {
                    self.admin = None;
                    self.admin_peer = None;
                    self.admin_loading = false;
                }
                if self.stats_peer == Some(*peer_id) {
                    self.stats = None;
                    self.stats_peer = None;
                }
                if self
                    .exported_invite
                    .as_ref()
                    .is_some_and(|(id, _)| id == peer_id)
                {
                    self.exported_invite = None;
                }
                self.reaction_picker = None;
            }
            _ => {}
        }
    }

    pub fn load_contacts_commands(&mut self) -> Vec<Command> {
        self.contacts_loading = true;
        self.contacts_error = false;
        self.blocked_loading = true;
        self.blocked_error = false;
        vec![Command::LoadContacts, Command::LoadBlockedPeers]
    }

    pub fn refresh_contacts_commands(&mut self) -> Vec<Command> {
        self.contacts_search_results = None;
        self.contacts_search_loading = false;
        self.contacts_search_pending = false;
        self.load_contacts_commands()
    }

    pub fn search_contacts_command(&mut self) -> Option<Command> {
        let query = self.contacts_query.trim().to_string();
        if query.is_empty() {
            self.contacts_search_results = None;
            self.contacts_search_loading = false;
            self.contacts_search_pending = false;
            return None;
        }
        self.contacts_search_loading = true;
        self.contacts_search_pending = true;
        Some(Command::SearchContacts { query })
    }

    pub fn add_contact_command(&mut self) -> Option<Command> {
        let username = self.add_username.trim().trim_start_matches('@').to_string();
        let phone = self.add_phone.trim().to_string();
        if username.is_empty() && phone.is_empty() {
            return None;
        }
        let first_name = self.add_first_name.trim().to_string();
        let last_name = self.add_last_name.trim().to_string();
        self.contacts_loading = true;
        self.contacts_error = false;
        Some(Command::AddContact {
            peer_id: None,
            username: (!username.is_empty()).then_some(username),
            phone: (!phone.is_empty()).then_some(phone),
            first_name,
            last_name,
        })
    }

    pub fn delete_contact_command(&mut self, peer_id: PeerId) -> Command {
        self.contacts_loading = true;
        self.contacts_error = false;
        Command::DeleteContact { peer_id }
    }

    pub fn add_found_contact_command(&mut self, peer: &Peer) -> Command {
        self.contacts_loading = true;
        self.contacts_error = false;
        Command::AddContact {
            peer_id: Some(peer.id),
            username: peer.username.clone(),
            phone: peer.phone.clone(),
            first_name: peer.display_name.clone(),
            last_name: String::new(),
        }
    }

    pub fn block_peer_command(&mut self, peer_id: PeerId) -> Command {
        self.blocked_loading = true;
        self.blocked_error = false;
        Command::BlockPeer { peer_id }
    }

    pub fn unblock_peer_command(&mut self, peer_id: PeerId) -> Command {
        self.blocked_loading = true;
        self.blocked_error = false;
        Command::UnblockPeer { peer_id }
    }

    pub fn toggle_group_member(&mut self, peer_id: PeerId) {
        if let Some(index) = self.group_member_ids.iter().position(|id| *id == peer_id) {
            self.group_member_ids.remove(index);
        } else {
            self.group_member_ids.push(peer_id);
        }
    }

    pub fn is_group_member(&self, peer_id: PeerId) -> bool {
        self.group_member_ids.contains(&peer_id)
    }

    pub fn create_group_command(&mut self) -> Option<Command> {
        let title = self.group_title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        self.group_creating = true;
        self.group_error = false;
        Some(Command::CreateGroup {
            title,
            member_ids: self.group_member_ids.clone(),
        })
    }

    pub fn check_invite_command(&mut self) -> Option<Command> {
        let link = self.invite_input.trim().to_string();
        if link.is_empty() {
            return None;
        }
        self.invite_checking = true;
        self.invite_error = false;
        Some(Command::CheckInviteLink { link })
    }

    pub fn join_invite_command(&mut self) -> Option<Command> {
        let link = self.invite_input.trim().to_string();
        if link.is_empty() {
            return None;
        }
        self.invite_joining = true;
        self.invite_error = false;
        Some(Command::ImportInviteLink { link })
    }

    pub fn export_invite_command(&mut self, peer_id: PeerId, request_needed: bool) -> Command {
        self.exported_loading = true;
        Command::ExportInviteLink {
            peer_id,
            request_needed,
        }
    }

    pub fn open_reaction_picker(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Option<Command> {
        self.reaction_picker = Some((peer_id, message_id));
        if self.available_reactions.is_empty() && !self.reactions_loading {
            self.reactions_loading = true;
            self.reactions_error = false;
            return Some(Command::LoadAvailableReactions);
        }
        None
    }

    pub fn close_reaction_picker(&mut self) {
        self.reaction_picker = None;
    }

    pub fn reaction_choices(&self) -> Vec<ReactionKind> {
        if !self.available_reactions.is_empty() {
            return self
                .available_reactions
                .iter()
                .filter(|reaction| !reaction.inactive)
                .map(|reaction| ReactionKind::Emoji {
                    emoticon: reaction.emoji.clone(),
                })
                .collect();
        }
        FALLBACK_REACTIONS
            .iter()
            .map(|emoticon| ReactionKind::Emoji {
                emoticon: (*emoticon).to_string(),
            })
            .collect()
    }

    pub fn load_chat_admin_command(&mut self, peer_id: PeerId) -> Command {
        if self.admin_peer != Some(peer_id) {
            self.admin = None;
            self.admin_title.clear();
        }
        self.admin_peer = Some(peer_id);
        self.admin_loading = true;
        self.admin_error = false;
        Command::LoadChatAdmin { peer_id }
    }

    pub fn load_chat_stats_command(&mut self, peer_id: PeerId) -> Command {
        if self.stats_peer != Some(peer_id) {
            self.stats = None;
        }
        self.stats_peer = Some(peer_id);
        self.stats_loading = true;
        self.stats_error = false;
        Command::LoadChatStatistics { peer_id }
    }

    pub fn edit_admin_command(
        &mut self,
        peer_id: PeerId,
        member_id: PeerId,
        rights: ChatAdminRights,
    ) -> Command {
        self.admin_error = false;
        Command::EditAdmin {
            peer_id,
            member_id,
            rights,
        }
    }

    pub fn ban_member_command(&mut self, peer_id: PeerId, member_id: PeerId) -> Command {
        self.admin_error = false;
        Command::BanMember { peer_id, member_id }
    }

    pub fn unban_member_command(&mut self, peer_id: PeerId, member_id: PeerId) -> Command {
        self.admin_error = false;
        Command::UnbanMember { peer_id, member_id }
    }

    pub fn invite_member_command(&mut self, peer_id: PeerId, member_id: PeerId) -> Command {
        self.admin_error = false;
        Command::InviteMembers {
            peer_id,
            member_ids: vec![member_id],
        }
    }

    pub fn join_channel_command(&mut self, peer_id: PeerId, as_news: bool) -> Command {
        self.join_loading = Some((peer_id, as_news));
        self.join_error = None;
        Command::JoinChannel { peer_id, as_news }
    }

    pub fn leave_chat_command(&mut self, peer_id: PeerId) -> Command {
        Command::LeaveChat { peer_id }
    }

    pub fn edit_title_command(&mut self, peer_id: PeerId) -> Option<Command> {
        let title = self.admin_title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        self.admin_error = false;
        Some(Command::EditChatTitle { peer_id, title })
    }

    pub fn is_reaction_picker_open(&self, message_id: MessageId) -> bool {
        self.reaction_picker
            .is_some_and(|(_, open_id)| open_id == message_id)
    }
}

/// Toggle `reaction` on `message`, returning the command that sets or clears it.
pub fn toggle_reaction_command(
    peer_id: PeerId,
    message: &Message,
    reaction: &ReactionKind,
) -> Command {
    let chosen = message
        .reactions
        .iter()
        .any(|entry| entry.chosen && &entry.reaction == reaction);
    Command::SendReaction {
        peer_id,
        message_id: message.id,
        reaction: if chosen { None } else { Some(reaction.clone()) },
        big: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MessageReaction, PeerKind, SendState};

    fn peer(id: i64) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::User,
            username: Some("alice".into()),
            display_name: "Alice".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn message(id: i32) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(10),
            sender_id: Some(PeerId(20)),
            date: 1,
            edit_date: None,
            text: "hello".into(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: vec![MessageReaction {
                reaction: ReactionKind::Emoji {
                    emoticon: "👍".into(),
                },
                count: 1,
                chosen: true,
            }],
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn contacts_events_update_list_search_and_blocked() {
        let mut state = CommunityState::default();
        let commands = state.load_contacts_commands();
        assert_eq!(
            commands,
            vec![Command::LoadContacts, Command::LoadBlockedPeers]
        );
        assert!(state.contacts_loading);
        state.apply_event(&Event::ContactsLoaded {
            request_id: tgx_core::model::RequestId(1),
            contacts: vec![peer(20)],
        });
        assert_eq!(state.contacts, vec![peer(20)]);
        assert!(!state.contacts_loading);

        state.contacts_query = "alice".into();
        assert_eq!(
            state.search_contacts_command(),
            Some(Command::SearchContacts {
                query: "alice".into()
            })
        );
        state.apply_event(&Event::ContactsLoaded {
            request_id: tgx_core::model::RequestId(2),
            contacts: vec![peer(21)],
        });
        assert_eq!(state.contacts_search_results, Some(vec![peer(21)]));

        state.apply_event(&Event::BlockedPeersLoaded {
            request_id: tgx_core::model::RequestId(3),
            peers: vec![peer(30)],
        });
        assert_eq!(state.blocked, vec![peer(30)]);
    }

    #[test]
    fn group_invite_and_admin_commands_are_built() {
        let mut state = CommunityState {
            group_title: "Team".into(),
            ..CommunityState::default()
        };
        state.toggle_group_member(PeerId(20));
        assert_eq!(
            state.create_group_command(),
            Some(Command::CreateGroup {
                title: "Team".into(),
                member_ids: vec![PeerId(20)],
            })
        );
        state.invite_input = "https://t.me/+abc".into();
        assert_eq!(
            state.check_invite_command(),
            Some(Command::CheckInviteLink {
                link: "https://t.me/+abc".into()
            })
        );
        state.apply_event(&Event::InviteLinkChecked {
            request_id: tgx_core::model::RequestId(4),
            info: InviteInfo {
                title: "Team".into(),
                ..InviteInfo::default()
            },
        });
        assert_eq!(state.invite_result.as_ref().unwrap().title, "Team");

        assert_eq!(
            state.load_chat_admin_command(PeerId(10)),
            Command::LoadChatAdmin {
                peer_id: PeerId(10)
            }
        );
        assert!(state.admin_loading);
        state.apply_event(&Event::ChatAdminLoaded {
            request_id: tgx_core::model::RequestId(5),
            info: ChatFullInfo {
                peer_id: PeerId(10),
                title: "Team".into(),
                about: None,
                member_count: Some(2),
                members: Vec::new(),
                can_view_stats: true,
                invite_link: None,
            },
        });
        assert_eq!(state.admin_title, "Team");
        assert_eq!(
            state.edit_title_command(PeerId(10)),
            Some(Command::EditChatTitle {
                peer_id: PeerId(10),
                title: "Team".into()
            })
        );
    }

    #[test]
    fn join_channel_command_tracks_loading_and_events() {
        let mut state = CommunityState::default();
        assert_eq!(
            state.join_channel_command(PeerId(10), true),
            Command::JoinChannel {
                peer_id: PeerId(10),
                as_news: true,
            }
        );
        assert_eq!(state.join_loading, Some((PeerId(10), true)));
        state.apply_event(&Event::ChatJoined {
            request_id: tgx_core::model::RequestId(9),
            peer_id: PeerId(10),
            as_news: true,
        });
        assert_eq!(state.join_loading, None);
        assert_eq!(state.join_error, None);

        state.join_channel_command(PeerId(10), false);
        state.apply_event(&Event::ChatJoinFailed {
            request_id: tgx_core::model::RequestId(10),
            error: tgx_core::api::ApiError::Permission("private".into()),
        });
        assert_eq!(state.join_loading, None);
        assert_eq!(state.join_error, Some(PeerId(10)));
    }

    #[test]
    fn stats_command_tracks_loading_loaded_and_failed() {
        let mut state = CommunityState::default();
        assert_eq!(
            state.load_chat_stats_command(PeerId(10)),
            Command::LoadChatStatistics {
                peer_id: PeerId(10)
            }
        );
        assert!(state.stats_loading);
        assert_eq!(state.stats_peer, Some(PeerId(10)));

        let statistics = ChatStatistics {
            peer_id: PeerId(10),
            is_channel: false,
            period: Some("7 days".into()),
            metrics: Vec::new(),
            top_entries: Vec::new(),
        };
        state.apply_event(&Event::ChatStatisticsLoaded {
            request_id: tgx_core::model::RequestId(7),
            statistics: statistics.clone(),
        });
        assert!(!state.stats_loading);
        assert!(!state.stats_error);
        assert_eq!(state.stats, Some(statistics));

        state.load_chat_stats_command(PeerId(20));
        assert!(state.stats.is_none());
        state.apply_event(&Event::ChatStatisticsFailed {
            request_id: tgx_core::model::RequestId(8),
            error: tgx_core::api::ApiError::Network("offline".into()),
        });
        assert!(!state.stats_loading);
        assert!(state.stats_error);
    }

    #[test]
    fn reaction_picker_loads_catalog_and_toggles() {
        let mut state = CommunityState::default();
        assert_eq!(
            state.open_reaction_picker(PeerId(10), MessageId(1)),
            Some(Command::LoadAvailableReactions)
        );
        assert!(state.reactions_loading);
        assert!(state.is_reaction_picker_open(MessageId(1)));
        state.apply_event(&Event::AvailableReactionsLoaded {
            request_id: tgx_core::model::RequestId(6),
            reactions: vec![AvailableReaction {
                emoji: "👍".into(),
                title: "Like".into(),
                premium: false,
                inactive: false,
            }],
        });
        assert_eq!(state.reaction_choices().len(), 1);
        let msg = message(1);
        let like = ReactionKind::Emoji {
            emoticon: "👍".into(),
        };
        assert_eq!(
            toggle_reaction_command(PeerId(10), &msg, &like),
            Command::SendReaction {
                peer_id: PeerId(10),
                message_id: MessageId(1),
                reaction: None,
                big: false,
            }
        );
        let fire = ReactionKind::Emoji {
            emoticon: "🔥".into(),
        };
        assert_eq!(
            toggle_reaction_command(PeerId(10), &msg, &fire),
            Command::SendReaction {
                peer_id: PeerId(10),
                message_id: MessageId(1),
                reaction: Some(fire),
                big: false,
            }
        );
    }
}
