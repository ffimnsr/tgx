//! Fake backend implementations for reactions, contacts, invite links, group
//! creation, chat administration, and statistics (TD-404, TD-416, TD-417).

use crate::backend::GlobalSearchBackend;
use tgx_core::api::{GlobalPeerKind, GlobalSearchFilter, PostsSearchFlood, SearchPage};

use super::*;

impl GlobalSearchBackend for FakeBackend {
    fn search_global_media(
        &self,
        query: String,
        _filter: GlobalSearchFilter,
    ) -> BoxFuture<Result<SearchPage, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchGlobal {
                query: query.clone(),
            });
            let messages = if guard.global_search_results.is_empty() {
                Vec::new()
            } else {
                pop(&mut guard.global_search_results, "SearchGlobal")?
            };
            let total = messages.len() as u32;
            Ok(SearchPage {
                messages,
                peers: Vec::new(),
                total,
            })
        })
    }

    fn search_global_peers(
        &self,
        query: String,
        kind: GlobalPeerKind,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchContacts {
                query: query.clone(),
            });
            let peers = if guard.contacts_results.is_empty() {
                Vec::new()
            } else {
                pop(&mut guard.contacts_results, "SearchContacts")?
            };
            Ok(peers
                .into_iter()
                .filter(|peer| kind.matches(peer))
                .collect())
        })
    }

    fn check_global_posts_search(
        &self,
        query: String,
    ) -> BoxFuture<Result<PostsSearchFlood, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CheckGlobalPostsSearch { query });
            Ok(PostsSearchFlood {
                query_is_free: false,
                total_daily: 10,
                remains: 10,
                wait_till: None,
                stars_amount: 0,
            })
        })
    }
}

fn empty_chat_info(peer_id: PeerId) -> ChatFullInfo {
    ChatFullInfo {
        peer_id,
        title: String::new(),
        about: None,
        member_count: Some(0),
        members: Vec::new(),
        can_view_stats: true,
        invite_link: None,
    }
}

fn pop_chat_admin(guard: &mut FakeState, peer_id: PeerId) -> Result<ChatFullInfo, ApiError> {
    if guard.chat_admin_results.is_empty() {
        Ok(empty_chat_info(peer_id))
    } else {
        pop(&mut guard.chat_admin_results, "ChatAdmin")
    }
}

impl FakeBackend {
    pub(super) fn send_reaction_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<ReactionKind>,
        big: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SendReaction {
                peer_id,
                message_id,
                reaction,
                big,
            });
            pop_or_ok(&mut guard.send_reaction_results)
        })
    }

    pub(super) fn load_available_reactions_impl(
        &self,
    ) -> BoxFuture<Result<Vec<AvailableReaction>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadAvailableReactions);
            if guard.available_reactions_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.available_reactions_results, "AvailableReactions")
            }
        })
    }

    pub(super) fn load_contacts_impl(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadContacts);
            if guard.contacts_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.contacts_results, "LoadContacts")
            }
        })
    }

    pub(super) fn search_contacts_impl(
        &self,
        query: String,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SearchContacts { query });
            if guard.contacts_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.contacts_results, "SearchContacts")
            }
        })
    }

    pub(super) fn resolve_username_impl(
        &self,
        username: String,
    ) -> BoxFuture<Result<Option<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ResolveUsername { username });
            if guard.resolved_username_results.is_empty() {
                return Ok(None);
            }
            pop(&mut guard.resolved_username_results, "ResolveUsername")
        })
    }

    pub(super) fn add_contact_impl(
        &self,
        peer_id: Option<PeerId>,
        username: Option<String>,
        phone: Option<String>,
        first_name: String,
        last_name: String,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::AddContact {
                peer_id,
                username,
                phone,
                first_name,
                last_name,
            });
            if guard.contacts_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.contacts_results, "AddContact")
            }
        })
    }

    pub(super) fn delete_contact_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DeleteContact { peer_id });
            if guard.contacts_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.contacts_results, "DeleteContact")
            }
        })
    }

    pub(super) fn load_blocked_peers_impl(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadBlockedPeers);
            if guard.blocked_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.blocked_results, "LoadBlockedPeers")
            }
        })
    }

    pub(super) fn block_peer_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::BlockPeer { peer_id });
            if guard.blocked_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.blocked_results, "BlockPeer")
            }
        })
    }

    pub(super) fn unblock_peer_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::UnblockPeer { peer_id });
            if guard.blocked_results.is_empty() {
                Ok(Vec::new())
            } else {
                pop(&mut guard.blocked_results, "UnblockPeer")
            }
        })
    }

    pub(super) fn create_group_impl(
        &self,
        title: String,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<Peer, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CreateGroup {
                title: title.clone(),
                member_ids,
            });
            if guard.create_group_results.is_empty() {
                Ok(Peer {
                    id: PeerId(9900),
                    kind: tgx_core::model::PeerKind::Group,
                    username: None,
                    display_name: title,
                    phone: None,
                    avatar_ref: None,
                    send_permissions: None,
                })
            } else {
                pop(&mut guard.create_group_results, "CreateGroup")
            }
        })
    }

    pub(super) fn export_invite_link_impl(
        &self,
        peer_id: PeerId,
        request_needed: bool,
    ) -> BoxFuture<Result<InviteLink, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ExportInviteLink {
                peer_id,
                request_needed,
            });
            if guard.invite_export_results.is_empty() {
                Ok(InviteLink {
                    link: "https://t.me/+fake-invite".to_string(),
                    request_needed,
                    permanent: true,
                    ..InviteLink::default()
                })
            } else {
                pop(&mut guard.invite_export_results, "ExportInviteLink")
            }
        })
    }

    pub(super) fn check_invite_link_impl(
        &self,
        link: String,
    ) -> BoxFuture<Result<InviteInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::CheckInviteLink { link });
            if guard.invite_check_results.is_empty() {
                Ok(InviteInfo {
                    title: "Fake Chat".to_string(),
                    ..InviteInfo::default()
                })
            } else {
                pop(&mut guard.invite_check_results, "CheckInviteLink")
            }
        })
    }

    pub(super) fn import_invite_link_impl(
        &self,
        link: String,
    ) -> BoxFuture<Result<InviteInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::ImportInviteLink { link });
            if guard.invite_join_results.is_empty() {
                Ok(InviteInfo {
                    title: "Fake Chat".to_string(),
                    already_member: true,
                    peer_id: Some(PeerId(9901)),
                    ..InviteInfo::default()
                })
            } else {
                pop(&mut guard.invite_join_results, "ImportInviteLink")
            }
        })
    }

    pub(super) fn join_channel_impl(
        &self,
        peer_id: PeerId,
        as_news: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::JoinChannel { peer_id, as_news });
            pop_or_ok(&mut guard.join_channel_results)
        })
    }

    pub(super) fn load_chat_admin_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadChatAdmin { peer_id });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub(super) fn edit_admin_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        rights: ChatAdminRights,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EditAdmin {
                peer_id,
                member_id,
                rights,
            });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub(super) fn ban_member_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::BanMember { peer_id, member_id });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub(super) fn unban_member_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard
                .calls
                .push(FakeCall::UnbanMember { peer_id, member_id });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub(super) fn invite_members_impl(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::InviteMembers {
                peer_id,
                member_ids,
            });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub(super) fn leave_chat_impl(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LeaveChat { peer_id });
            pop_or_ok(&mut guard.leave_chat_results)
        })
    }

    pub(super) fn edit_chat_title_impl(
        &self,
        peer_id: PeerId,
        title: String,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EditChatTitle { peer_id, title });
            pop_chat_admin(&mut guard, peer_id)
        })
    }

    pub fn push_chat_admin(&self, result: Result<ChatFullInfo, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_admin_results.push_back(result)
        });
    }

    pub fn push_chat_stats(&self, result: Result<ChatStatistics, ApiError>) {
        lock_push(&self.state, |state| {
            state.chat_stats_results.push_back(result)
        });
    }

    pub fn push_leave_chat(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.leave_chat_results.push_back(result)
        });
    }

    pub(super) fn load_chat_statistics_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<ChatStatistics, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadChatStatistics { peer_id });
            if guard.chat_stats_results.is_empty() {
                Ok(ChatStatistics {
                    peer_id,
                    is_channel: false,
                    period: Some("7 days".to_string()),
                    metrics: Vec::new(),
                    top_entries: Vec::new(),
                })
            } else {
                pop(&mut guard.chat_stats_results, "LoadChatStatistics")
            }
        })
    }
}
