//! Sync actions for reactions, contacts, invite links, group creation, chat
//! administration, and statistics (TD-404, TD-416, TD-417).

use tgx_core::api::Command;
use tgx_core::model::{ChatAdminRights, PeerId, PeerKind, ReactionKind};

use tgx_desktop::community::toggle_reaction_command;

use super::{Desktop, InfoTab, Message};

pub(super) fn is_community_sync_message(message: &Message) -> bool {
    matches!(
        message,
        Message::OpenReactionPicker(_)
            | Message::CloseReactionPicker
            | Message::PickReaction(_, _)
            | Message::SendReaction(_, _)
            | Message::ContactsRefresh
            | Message::ContactsQuery(_)
            | Message::ContactsSearchSubmit
            | Message::ContactsSearchClear
            | Message::ContactsAddUsername(_)
            | Message::ContactsAddPhone(_)
            | Message::ContactsAddFirstName(_)
            | Message::ContactsAddLastName(_)
            | Message::ContactsAddSubmit
            | Message::ContactDelete(_)
            | Message::ContactAdd(_)
            | Message::ContactBlock(_)
            | Message::ContactUnblock(_)
            | Message::BlockedRefresh
            | Message::GroupTitleInput(_)
            | Message::GroupToggleMember(_)
            | Message::GroupCreate
            | Message::InviteLinkInput(_)
            | Message::InviteLinkCheck
            | Message::InviteLinkJoin
            | Message::AdminTitleInput(_)
            | Message::AdminSaveTitle
            | Message::AdminPromote(_)
            | Message::AdminDemote(_)
            | Message::AdminBan(_)
            | Message::AdminUnban(_)
            | Message::AdminInvite(_)
            | Message::AdminLeave
            | Message::AdminRetry
            | Message::AdminExportInvite
            | Message::JoinChannel(_, _)
            | Message::StatsRetry
    )
}

fn reaction_command_for(
    app: &tgx_desktop::App,
    message_id: tgx_core::model::MessageId,
    reaction: &ReactionKind,
) -> Option<Command> {
    let peer_id = app.main.chat_pane.peer_id?;
    let message = app.main.chat_pane.message(message_id)?;
    Some(toggle_reaction_command(peer_id, message, reaction))
}

/// Build the load command for the info panel tab currently visible for `peer_id`.
pub(super) fn load_info_tab_command(
    app: &mut tgx_desktop::App,
    peer_id: PeerId,
    tab: InfoTab,
) -> Option<Command> {
    let kind = app.main.chat_list.peer(peer_id)?.kind;
    match tab {
        InfoTab::Overview
            if matches!(
                kind,
                PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
            ) =>
        {
            let already_loaded = app
                .main
                .community
                .admin
                .as_ref()
                .is_some_and(|info| info.peer_id == peer_id);
            if already_loaded || app.main.community.admin_loading || app.main.community.admin_error
            {
                None
            } else {
                Some(app.main.community.load_chat_admin_command(peer_id))
            }
        }
        InfoTab::Members
            if matches!(
                kind,
                PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
            ) =>
        {
            Some(app.main.community.load_chat_admin_command(peer_id))
        }
        InfoTab::Stats if matches!(kind, PeerKind::Supergroup | PeerKind::Channel) => {
            Some(app.main.community.load_chat_stats_command(peer_id))
        }
        InfoTab::Media | InfoTab::Videos | InfoTab::Files | InfoTab::Links => {
            let filter = super::shared_media_actions::filter_for_info_tab(tab)?;
            app.main.shared_media.pages.select_tab(peer_id, filter)
        }
        _ => None,
    }
}

impl Desktop {
    /// Mutate community-related UI state and return commands to dispatch.
    pub(super) fn prepare_community_message(&mut self, message: Message) -> Vec<Command> {
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        match message {
            Message::OpenReactionPicker(message_id) => {
                app.main.chat_pane.close_context_menu();
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    if let Some(command) =
                        app.main.community.open_reaction_picker(peer_id, message_id)
                    {
                        if app.runtime.is_some() {
                            commands.push(command);
                        } else {
                            app.main.community.reactions_loading = false;
                            app.main.community.reactions_error = true;
                        }
                    }
                }
            }
            Message::CloseReactionPicker => {
                app.main.community.close_reaction_picker();
            }
            Message::PickReaction(message_id, reaction) => {
                app.main.chat_pane.close_context_menu();
                app.main.community.close_reaction_picker();
                if let Some(command) = reaction_command_for(app, message_id, &reaction) {
                    commands.push(command);
                }
            }
            Message::SendReaction(message_id, reaction) => {
                if let Some(command) = reaction_command_for(app, message_id, &reaction) {
                    commands.push(command);
                }
            }
            Message::ContactsRefresh => {
                commands.extend(app.main.community.refresh_contacts_commands());
            }
            Message::ContactsQuery(value) => {
                app.main.community.contacts_query = value;
            }
            Message::ContactsSearchSubmit => {
                if let Some(command) = app.main.community.search_contacts_command() {
                    commands.push(command);
                }
            }
            Message::ContactsSearchClear => {
                app.main.community.contacts_query.clear();
                let _ = app.main.community.search_contacts_command();
            }
            Message::ContactsAddUsername(value) => {
                app.main.community.add_username = value;
            }
            Message::ContactsAddPhone(value) => {
                app.main.community.add_phone = value;
            }
            Message::ContactsAddFirstName(value) => {
                app.main.community.add_first_name = value;
            }
            Message::ContactsAddLastName(value) => {
                app.main.community.add_last_name = value;
            }
            Message::ContactsAddSubmit => {
                if let Some(command) = app.main.community.add_contact_command() {
                    commands.push(command);
                }
            }
            Message::ContactDelete(peer_id) => {
                commands.push(app.main.community.delete_contact_command(peer_id));
            }
            Message::ContactAdd(peer_id) => {
                let peer = app
                    .main
                    .community
                    .contacts_search_results
                    .as_ref()
                    .and_then(|peers| peers.iter().find(|peer| peer.id == peer_id))
                    .or_else(|| {
                        app.main
                            .community
                            .contacts
                            .iter()
                            .find(|peer| peer.id == peer_id)
                    })
                    .cloned();
                if let Some(peer) = peer {
                    commands.push(app.main.community.add_found_contact_command(&peer));
                }
            }
            Message::ContactBlock(peer_id) => {
                commands.push(app.main.community.block_peer_command(peer_id));
            }
            Message::ContactUnblock(peer_id) => {
                commands.push(app.main.community.unblock_peer_command(peer_id));
            }
            Message::BlockedRefresh => {
                app.main.community.blocked_loading = true;
                app.main.community.blocked_error = false;
                commands.push(Command::LoadBlockedPeers);
            }
            Message::GroupTitleInput(value) => {
                app.main.community.group_title = value;
            }
            Message::GroupToggleMember(peer_id) => {
                app.main.community.toggle_group_member(peer_id);
            }
            Message::GroupCreate => {
                if let Some(command) = app.main.community.create_group_command() {
                    commands.push(command);
                }
            }
            Message::InviteLinkInput(value) => {
                app.main.community.invite_input = value;
            }
            Message::InviteLinkCheck => {
                if let Some(command) = app.main.community.check_invite_command() {
                    commands.push(command);
                }
            }
            Message::InviteLinkJoin => {
                if let Some(command) = app.main.community.join_invite_command() {
                    commands.push(command);
                }
            }
            Message::AdminTitleInput(value) => {
                app.main.community.admin_title = value;
            }
            Message::AdminSaveTitle => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    if let Some(command) = app.main.community.edit_title_command(peer_id) {
                        commands.push(command);
                    }
                }
            }
            Message::AdminPromote(member_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.edit_admin_command(
                        peer_id,
                        member_id,
                        ChatAdminRights::moderator(),
                    ));
                }
            }
            Message::AdminDemote(member_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.edit_admin_command(
                        peer_id,
                        member_id,
                        ChatAdminRights::default(),
                    ));
                }
            }
            Message::AdminBan(member_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.ban_member_command(peer_id, member_id));
                }
            }
            Message::AdminUnban(member_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.unban_member_command(peer_id, member_id));
                }
            }
            Message::AdminInvite(member_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.invite_member_command(peer_id, member_id));
                }
            }
            Message::AdminLeave => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.leave_chat_command(peer_id));
                }
            }
            Message::AdminRetry => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.load_chat_admin_command(peer_id));
                }
            }
            Message::AdminExportInvite => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.export_invite_command(peer_id, false));
                }
            }
            Message::JoinChannel(peer_id, as_news) => {
                commands.push(app.main.community.join_channel_command(peer_id, as_news));
            }
            Message::StatsRetry => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    commands.push(app.main.community.load_chat_stats_command(peer_id));
                }
            }
            _ => {}
        }
        commands
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Dialog, Peer};

    #[test]
    fn overview_tab_loads_chat_admin_once_for_groups_and_channels() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = tgx_desktop::App::new_booting(dir.path().join("config.toml"));
        let channel = PeerId(100);
        let user = PeerId(200);
        app.main.chat_list.apply_dialogs(
            vec![
                Dialog {
                    peer_id: channel,
                    folder_id: None,
                    pinned: false,
                    unread_count: 0,
                    read_inbox_max_id: 0,
                    read_outbox_max_id: 0,
                    last_message_id: None,
                    last_message_date: None,
                    mute_until: None,
                    sort_key: 1,
                },
                Dialog {
                    peer_id: user,
                    folder_id: None,
                    pinned: false,
                    unread_count: 0,
                    read_inbox_max_id: 0,
                    read_outbox_max_id: 0,
                    last_message_id: None,
                    last_message_date: None,
                    mute_until: None,
                    sort_key: 0,
                },
            ],
            vec![
                Peer {
                    id: channel,
                    kind: PeerKind::Channel,
                    username: Some("news".into()),
                    display_name: "News".into(),
                    phone: None,
                    avatar_ref: None,
                    send_permissions: None,
                },
                Peer {
                    id: user,
                    kind: PeerKind::User,
                    username: None,
                    display_name: "Alice".into(),
                    phone: None,
                    avatar_ref: None,
                    send_permissions: None,
                },
            ],
        );

        assert_eq!(
            load_info_tab_command(&mut app, user, InfoTab::Overview),
            None
        );
        assert_eq!(
            load_info_tab_command(&mut app, channel, InfoTab::Overview),
            Some(Command::LoadChatAdmin { peer_id: channel })
        );
        // Second call while loading does not spam duplicate requests.
        assert_eq!(
            load_info_tab_command(&mut app, channel, InfoTab::Overview),
            None
        );
    }
}
