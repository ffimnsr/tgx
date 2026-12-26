use super::*;

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) fn handle_community_command(&mut self, request_id: RequestId, command: Command) {
        match command {
            Command::SendReaction {
                peer_id,
                message_id,
                reaction,
                big,
            } => {
                let backend = self.backend.clone();
                let selected = reaction.clone();
                self.spawn_request(request_id, RequestKind::SendReaction, async move {
                    backend
                        .send_reaction(peer_id, message_id, reaction, big)
                        .await?;
                    Ok(ActorReply::ReactionSent {
                        peer_id,
                        message_id,
                        reaction: selected,
                    })
                });
            }
            Command::LoadAvailableReactions => {
                let backend = self.backend.clone();
                self.spawn_request(
                    request_id,
                    RequestKind::LoadAvailableReactions,
                    async move {
                        let reactions = backend.load_available_reactions().await?;
                        Ok(ActorReply::AvailableReactions(reactions))
                    },
                );
            }
            Command::LoadContacts => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadContacts, async move {
                    let contacts = backend.load_contacts().await?;
                    Ok(ActorReply::Contacts(contacts))
                });
            }
            Command::SearchContacts { query } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SearchContacts, async move {
                    let contacts = backend.search_contacts(query).await?;
                    Ok(ActorReply::Contacts(contacts))
                });
            }
            Command::ResolveUsername { username } => {
                self.pending_usernames.insert(request_id, username.clone());
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::ResolveUsername, async move {
                    let peer = backend.resolve_username(username.clone()).await?;
                    Ok(ActorReply::ResolvedPeer { username, peer })
                });
            }
            Command::AddContact {
                peer_id,
                username,
                phone,
                first_name,
                last_name,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::AddContact, async move {
                    let contacts = backend
                        .add_contact(peer_id, username, phone, first_name, last_name)
                        .await?;
                    Ok(ActorReply::Contacts(contacts))
                });
            }
            Command::DeleteContact { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::DeleteContact, async move {
                    let contacts = backend.delete_contact(peer_id).await?;
                    Ok(ActorReply::Contacts(contacts))
                });
            }
            Command::LoadBlockedPeers => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadBlockedPeers, async move {
                    let peers = backend.load_blocked_peers().await?;
                    Ok(ActorReply::BlockedPeers(peers))
                });
            }
            Command::BlockPeer { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::BlockPeer, async move {
                    let peers = backend.block_peer(peer_id).await?;
                    Ok(ActorReply::BlockedPeers(peers))
                });
            }
            Command::UnblockPeer { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::UnblockPeer, async move {
                    let peers = backend.unblock_peer(peer_id).await?;
                    Ok(ActorReply::BlockedPeers(peers))
                });
            }
            Command::CreateGroup { title, member_ids } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::CreateGroup, async move {
                    let peer = backend.create_group(title, member_ids).await?;
                    Ok(ActorReply::GroupCreated(peer))
                });
            }
            Command::ExportInviteLink {
                peer_id,
                request_needed,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::ExportInviteLink, async move {
                    let link = backend.export_invite_link(peer_id, request_needed).await?;
                    Ok(ActorReply::InviteLinkExported { peer_id, link })
                });
            }
            Command::CheckInviteLink { link } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::CheckInviteLink, async move {
                    let info = backend.check_invite_link(link).await?;
                    Ok(ActorReply::InviteChecked(info))
                });
            }
            Command::ImportInviteLink { link } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::ImportInviteLink, async move {
                    let info = backend.import_invite_link(link).await?;
                    Ok(ActorReply::InviteJoined(info))
                });
            }
            Command::JoinChannel { peer_id, as_news } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::JoinChannel, async move {
                    backend.join_channel(peer_id, as_news).await?;
                    Ok(ActorReply::ChatJoined { peer_id, as_news })
                });
            }
            Command::LoadChatAdmin { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadChatAdmin, async move {
                    let info = backend.load_chat_admin(peer_id).await?;
                    Ok(ActorReply::ChatAdmin(info))
                });
            }
            Command::EditAdmin {
                peer_id,
                member_id,
                rights,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::EditAdmin, async move {
                    let info = backend.edit_admin(peer_id, member_id, rights).await?;
                    Ok(ActorReply::ChatAdminUpdated(info))
                });
            }
            Command::BanMember { peer_id, member_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::BanMember, async move {
                    let info = backend.ban_member(peer_id, member_id).await?;
                    Ok(ActorReply::ChatAdminUpdated(info))
                });
            }
            Command::UnbanMember { peer_id, member_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::UnbanMember, async move {
                    let info = backend.unban_member(peer_id, member_id).await?;
                    Ok(ActorReply::ChatAdminUpdated(info))
                });
            }
            Command::InviteMembers {
                peer_id,
                member_ids,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::InviteMembers, async move {
                    let info = backend.invite_members(peer_id, member_ids).await?;
                    Ok(ActorReply::ChatAdminUpdated(info))
                });
            }
            Command::LeaveChat { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LeaveChat, async move {
                    backend.leave_chat(peer_id).await?;
                    Ok(ActorReply::ChatLeft { peer_id })
                });
            }
            Command::EditChatTitle { peer_id, title } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::EditChatTitle, async move {
                    let info = backend.edit_chat_title(peer_id, title).await?;
                    Ok(ActorReply::ChatAdminUpdated(info))
                });
            }
            Command::LoadChatStatistics { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadChatStatistics, async move {
                    let statistics = backend.load_chat_statistics(peer_id).await?;
                    Ok(ActorReply::ChatStatistics(statistics))
                });
            }
            Command::LoadSharedMediaCounts { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadSharedMediaCounts, async move {
                    let counts = backend.load_shared_media_counts(peer_id).await?;
                    Ok(ActorReply::SharedMediaCounts(counts))
                });
            }
            Command::LoadSharedMedia {
                peer_id,
                filter,
                offset_id,
                limit,
            } => {
                self.pending_shared_media
                    .insert(request_id, (peer_id, filter));
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadSharedMedia, async move {
                    let page = backend
                        .load_shared_media(peer_id, filter, offset_id, limit)
                        .await?;
                    Ok(ActorReply::SharedMediaPage {
                        peer_id,
                        filter,
                        page,
                    })
                });
            }
            _ => {}
        }
    }
}
