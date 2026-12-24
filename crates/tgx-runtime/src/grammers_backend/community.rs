//! Grammers implementations for reactions, contacts, invite links, group
//! creation, chat administration, and statistics (TD-404, TD-416, TD-417).

use grammers_session::types::PeerRef;

use tgx_core::api::raw_tl_contacts::PeerContact;
use tgx_core::api::{raw_tl_admin, raw_tl_contacts, raw_tl_reactions, ApiError};
use tgx_core::model::{
    AvailableReaction, ChatAdminRights, ChatFullInfo, ChatStatistics, InviteInfo, InviteLink,
    MessageId, Peer, PeerId, ReactionKind,
};

use super::*;

impl GrammersBackend {
    fn cache_contacts(&self, contacts: &[PeerContact]) {
        for contact in contacts {
            self.cache_peer_ref(contact.peer.id, contact.peer_ref);
        }
    }

    fn cache_peer_refs(&self, refs: &[PeerRef]) {
        for peer_ref in refs {
            if let Some(bare) = peer_ref.id.bare_id() {
                self.cache_peer_ref(PeerId(bare), *peer_ref);
            }
        }
    }

    async fn fetch_contacts(&self, client: &Client) -> Result<Vec<Peer>, ApiError> {
        let contacts = raw_tl_contacts::get_contacts(client, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        self.cache_contacts(&contacts);
        Ok(contacts.into_iter().map(|contact| contact.peer).collect())
    }

    async fn fetch_blocked(&self, client: &Client) -> Result<Vec<Peer>, ApiError> {
        let blocked = raw_tl_contacts::get_blocked(client, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        self.cache_contacts(&blocked);
        Ok(blocked.into_iter().map(|contact| contact.peer).collect())
    }

    async fn refresh_admin(
        &self,
        client: &Client,
        peer_id: PeerId,
        peer_ref: PeerRef,
    ) -> Result<ChatFullInfo, ApiError> {
        let snapshot = raw_tl_admin::load_chat_admin(client, peer_ref, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        self.cache_peer_ref(peer_id, peer_ref);
        self.cache_peer_refs(&snapshot.refs);
        Ok(snapshot.info)
    }

    async fn resolve_member_refs(&self, member_ids: Vec<PeerId>) -> Result<Vec<PeerRef>, ApiError> {
        let mut refs = Vec::with_capacity(member_ids.len());
        for member_id in member_ids {
            refs.push(self.resolve_peer_ref(member_id).await?);
        }
        Ok(refs)
    }
}

impl GrammersBackend {
    pub(super) fn send_reaction_impl(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
        reaction: Option<ReactionKind>,
        big: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_reactions::send_reaction(
                &client,
                peer_ref,
                message_id.0,
                reaction.as_ref(),
                big,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)
        })
    }

    pub(super) fn load_available_reactions_impl(
        &self,
    ) -> BoxFuture<Result<Vec<AvailableReaction>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            raw_tl_reactions::get_available_reactions(&client, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn load_contacts_impl(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            backend.fetch_contacts(&client).await
        })
    }

    pub(super) fn search_contacts_impl(
        &self,
        query: String,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let contacts = raw_tl_contacts::search_contacts(&client, query, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.cache_contacts(&contacts);
            Ok(contacts.into_iter().map(|contact| contact.peer).collect())
        })
    }

    pub(super) fn resolve_username_impl(
        &self,
        username: String,
    ) -> BoxFuture<Result<Option<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let contact =
                raw_tl_contacts::resolve_username_contact(&client, &username, REQUEST_TIMEOUT)
                    .await
                    .map_err(anyhow_error)?;
            let Some(contact) = contact else {
                return Ok(None);
            };
            backend.cache_contacts(std::slice::from_ref(&contact));
            let mut peer = contact.peer;
            if peer.avatar_ref.is_none() {
                let cached = tgx_store::avatars::scan_cached_avatars_in_dir(&avatar_cache_dir());
                if let Some(path) = cached.get(&peer.id.0) {
                    peer.avatar_ref = Some(path.clone());
                }
            }
            Ok(Some(peer))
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
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let phone_value = phone.clone().unwrap_or_default();
            if let Some(peer_id) = peer_id {
                let peer_ref = backend.resolve_peer_ref(peer_id).await?;
                raw_tl_contacts::add_contact(
                    &client,
                    peer_ref,
                    first_name,
                    last_name,
                    phone_value,
                    REQUEST_TIMEOUT,
                )
                .await
                .map_err(anyhow_error)?;
            } else if let Some(username) = username.filter(|value| !value.trim().is_empty()) {
                let contact =
                    raw_tl_contacts::resolve_username_contact(&client, &username, REQUEST_TIMEOUT)
                        .await
                        .map_err(anyhow_error)?
                        .ok_or_else(|| {
                            ApiError::NotFound(format!(
                                "username @{} was not found",
                                username.trim()
                            ))
                        })?;
                backend.cache_contacts(std::slice::from_ref(&contact));
                raw_tl_contacts::add_contact(
                    &client,
                    contact.peer_ref,
                    first_name,
                    last_name,
                    phone_value,
                    REQUEST_TIMEOUT,
                )
                .await
                .map_err(anyhow_error)?;
            } else if let Some(phone) = phone.filter(|value| !value.trim().is_empty()) {
                raw_tl_contacts::import_contact(
                    &client,
                    phone,
                    first_name,
                    last_name,
                    REQUEST_TIMEOUT,
                )
                .await
                .map_err(anyhow_error)?;
            } else {
                return Err(ApiError::NotFound(
                    "provide a username or phone number to add a contact".to_string(),
                ));
            }
            backend.fetch_contacts(&client).await
        })
    }

    pub(super) fn delete_contact_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_contacts::delete_contacts(&client, vec![peer_ref], REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.fetch_contacts(&client).await
        })
    }

    pub(super) fn load_blocked_peers_impl(&self) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            backend.fetch_blocked(&client).await
        })
    }

    pub(super) fn block_peer_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_contacts::block_peer(&client, peer_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.fetch_blocked(&client).await
        })
    }

    pub(super) fn unblock_peer_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_contacts::unblock_peer(&client, peer_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.fetch_blocked(&client).await
        })
    }

    pub(super) fn create_group_impl(
        &self,
        title: String,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<Peer, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let refs = backend.resolve_member_refs(member_ids).await?;
            let created = raw_tl_contacts::create_group(&client, title, refs, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.cache_contacts(std::slice::from_ref(&created));
            Ok(created.peer)
        })
    }

    pub(super) fn export_invite_link_impl(
        &self,
        peer_id: PeerId,
        request_needed: bool,
    ) -> BoxFuture<Result<InviteLink, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_contacts::export_invite_link(&client, peer_ref, request_needed, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn check_invite_link_impl(
        &self,
        link: String,
    ) -> BoxFuture<Result<InviteInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            raw_tl_contacts::check_invite_link(&client, link, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn import_invite_link_impl(
        &self,
        link: String,
    ) -> BoxFuture<Result<InviteInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            raw_tl_contacts::import_invite_link(&client, link, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn join_channel_impl(
        &self,
        peer_id: PeerId,
        as_news: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_contacts::join_channel(&client, peer_ref, as_news, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn load_chat_admin_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn edit_admin_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        rights: ChatAdminRights,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let member_ref = backend.resolve_peer_ref(member_id).await?;
            raw_tl_admin::edit_admin(&client, peer_ref, member_ref, &rights, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn ban_member_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let member_ref = backend.resolve_peer_ref(member_id).await?;
            raw_tl_admin::set_banned(&client, peer_ref, member_ref, true, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn unban_member_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let member_ref = backend.resolve_peer_ref(member_id).await?;
            raw_tl_admin::set_banned(&client, peer_ref, member_ref, false, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn invite_members_impl(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            let member_refs = backend.resolve_member_refs(member_ids).await?;
            raw_tl_admin::invite_members(&client, peer_ref, member_refs, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn leave_chat_impl(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_admin::leave_chat(&client, peer_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }

    pub(super) fn edit_chat_title_impl(
        &self,
        peer_id: PeerId,
        title: String,
    ) -> BoxFuture<Result<ChatFullInfo, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_admin::edit_title(&client, peer_ref, title, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            backend.refresh_admin(&client, peer_id, peer_ref).await
        })
    }

    pub(super) fn load_chat_statistics_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<ChatStatistics, ApiError>> {
        let backend = self.clone();
        Box::pin(async move {
            let client = backend.client().await?;
            let peer_ref = backend.resolve_peer_ref(peer_id).await?;
            raw_tl_admin::load_chat_statistics(&client, peer_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)
        })
    }
}
