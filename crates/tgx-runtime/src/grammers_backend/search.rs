//! Grammers implementation of Telegram Desktop-style global search tabs.

use std::collections::HashSet;

use grammers_client::tl;

use tgx_core::api::{raw_tl_contacts, ApiError};
use tgx_core::api::{GlobalPeerKind, GlobalSearchFilter, PostsSearchFlood, SearchPage};
use tgx_core::model::Peer;

use crate::backend::{BoxFuture, GlobalSearchBackend};

use super::{anyhow_error, invocation_error, GrammersBackend, REQUEST_TIMEOUT};

const GLOBAL_SEARCH_LIMIT: usize = 50;

impl GlobalSearchBackend for GrammersBackend {
    fn search_global_media(
        &self,
        query: String,
        filter: GlobalSearchFilter,
    ) -> BoxFuture<Result<SearchPage, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.search_global_media_impl(query, filter).await })
    }

    fn search_global_peers(
        &self,
        query: String,
        kind: GlobalPeerKind,
    ) -> BoxFuture<Result<Vec<Peer>, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.search_global_peers_impl(query, kind).await })
    }

    fn check_global_posts_search(
        &self,
        query: String,
    ) -> BoxFuture<Result<PostsSearchFlood, ApiError>> {
        let backend = self.clone();
        Box::pin(async move { backend.check_global_posts_search_impl(query).await })
    }
}

impl GrammersBackend {
    async fn search_global_media_impl(
        &self,
        query: String,
        filter: GlobalSearchFilter,
    ) -> Result<SearchPage, ApiError> {
        let client = self.client().await?;
        match filter {
            GlobalSearchFilter::Posts => {
                return self.search_global_posts_raw_impl(query).await;
            }
            GlobalSearchFilter::BroadcastsOnly => {
                return self.search_global_broadcasts_raw_impl(query).await;
            }
            _ => {}
        }
        let tl_filter = match filter {
            GlobalSearchFilter::All => tl::enums::MessagesFilter::InputMessagesFilterEmpty,
            GlobalSearchFilter::Photos => tl::enums::MessagesFilter::InputMessagesFilterPhotos,
            GlobalSearchFilter::Videos => tl::enums::MessagesFilter::InputMessagesFilterVideo,
            GlobalSearchFilter::Links => tl::enums::MessagesFilter::InputMessagesFilterUrl,
            GlobalSearchFilter::Files => tl::enums::MessagesFilter::InputMessagesFilterDocument,
            GlobalSearchFilter::Music => tl::enums::MessagesFilter::InputMessagesFilterMusic,
            GlobalSearchFilter::Voice => tl::enums::MessagesFilter::InputMessagesFilterRoundVoice,
            GlobalSearchFilter::Posts | GlobalSearchFilter::BroadcastsOnly => unreachable!(),
        };
        let mut iter = client.search_all_messages().query(&query).filter(tl_filter);
        let mut messages = Vec::new();
        let mut peers = Vec::new();
        let mut seen_peers = HashSet::new();
        while let Some(message) = iter.next().await.map_err(invocation_error)? {
            for peer in [message.peer(), message.sender()].into_iter().flatten() {
                let converted = crate::convert::convert_peer(peer);
                if seen_peers.insert(converted.id) {
                    peers.push(converted);
                }
            }
            if let (Some(peer), Ok(Some(peer_ref))) = (message.peer(), message.peer_ref().await) {
                let peer_id = crate::convert::convert_peer(peer).id;
                self.cache_peer_ref(peer_id, peer_ref);
            }
            messages.push(crate::convert::convert_message(&message));
            if messages.len() >= GLOBAL_SEARCH_LIMIT {
                break;
            }
        }
        Ok(SearchPage {
            total: messages.len() as u32,
            messages,
            peers,
        })
    }

    async fn search_global_peers_impl(
        &self,
        query: String,
        kind: GlobalPeerKind,
    ) -> Result<Vec<Peer>, ApiError> {
        let client = self.client().await?;
        let contacts = raw_tl_contacts::search_peers_by_kind(&client, query, kind, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        for contact in &contacts {
            self.cache_peer_ref(contact.peer.id, contact.peer_ref);
        }
        Ok(contacts.into_iter().map(|contact| contact.peer).collect())
    }
}
