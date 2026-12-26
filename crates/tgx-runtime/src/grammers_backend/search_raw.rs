//! Raw TL-backed global search paths used by Telegram Desktop parity tabs:
//! `messages.searchGlobal` broadcasts-only and `channels.searchPosts`.

use std::collections::HashSet;

use grammers_client::tl;
use grammers_client::Client;

use tgx_core::api::{raw_tl_search, ApiError, PostsSearchFlood, SearchPage};
use tgx_core::model::Message;

use super::raw_convert::{convert_peers, convert_raw_message, raw_peer_refs};
use super::{anyhow_error, invocation_error, GrammersBackend, REQUEST_TIMEOUT};

const RAW_SEARCH_LIMIT: i32 = 50;

impl GrammersBackend {
    pub(super) async fn search_global_posts_raw_impl(
        &self,
        query: String,
    ) -> Result<SearchPage, ApiError> {
        let client = self.client().await?;
        let query = query.trim().to_string();
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Posts search timed out",
            client.invoke(&tl::functions::channels::SearchPosts {
                hashtag: None,
                query: (!query.is_empty()).then_some(query),
                offset_rate: 0,
                offset_peer: tl::enums::InputPeer::Empty,
                offset_id: 0,
                limit: RAW_SEARCH_LIMIT,
                allow_paid_stars: None,
            }),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        Ok(self.convert_raw_search_page(&client, response))
    }

    pub(super) async fn search_global_broadcasts_raw_impl(
        &self,
        query: String,
    ) -> Result<SearchPage, ApiError> {
        let client = self.client().await?;
        let response = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "Channel post search timed out",
            client.invoke(&tl::functions::messages::SearchGlobal {
                broadcasts_only: true,
                groups_only: false,
                users_only: false,
                folder_id: None,
                community: None,
                q: query,
                filter: tl::enums::MessagesFilter::InputMessagesFilterEmpty,
                min_date: 0,
                max_date: 0,
                offset_rate: 0,
                offset_peer: tl::enums::InputPeer::Empty,
                offset_id: 0,
                limit: RAW_SEARCH_LIMIT,
            }),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        Ok(self.convert_raw_search_page(&client, response))
    }

    pub(super) async fn check_global_posts_search_impl(
        &self,
        query: String,
    ) -> Result<PostsSearchFlood, ApiError> {
        let client = self.client().await?;
        raw_tl_search::check_posts_search_flood(&client, query, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)
    }

    fn convert_raw_search_page(
        &self,
        client: &Client,
        response: tl::enums::messages::Messages,
    ) -> SearchPage {
        self.convert_raw_messages_page(client, response, RAW_SEARCH_LIMIT as usize)
    }

    pub(super) fn convert_raw_messages_page(
        &self,
        client: &Client,
        response: tl::enums::messages::Messages,
        limit: usize,
    ) -> SearchPage {
        let (raw_messages, chats, users, total) = match response {
            tl::enums::messages::Messages::Messages(data) => {
                let total = data.messages.len() as u32;
                (data.messages, data.chats, data.users, total)
            }
            tl::enums::messages::Messages::Slice(data) => (
                data.messages,
                data.chats,
                data.users,
                data.count.max(0) as u32,
            ),
            tl::enums::messages::Messages::ChannelMessages(data) => (
                data.messages,
                data.chats,
                data.users,
                data.count.max(0) as u32,
            ),
            tl::enums::messages::Messages::NotModified(_) => {
                return SearchPage::default();
            }
        };
        let peers_by_id = convert_peers(client, &chats, &users);
        for (peer_id, peer_ref) in raw_peer_refs(&chats, &users) {
            self.cache_peer_ref(peer_id, peer_ref);
        }
        let messages: Vec<Message> = raw_messages
            .iter()
            .filter_map(|raw| match raw {
                tl::enums::Message::Message(message) => convert_raw_message(message),
                _ => None,
            })
            .take(limit)
            .collect();
        let mut peers = Vec::new();
        let mut seen = HashSet::new();
        for message in &messages {
            for peer_id in [Some(message.peer_id), message.sender_id]
                .into_iter()
                .flatten()
            {
                if !seen.insert(peer_id) {
                    continue;
                }
                if let Some(peer) = peers_by_id.get(&peer_id) {
                    peers.push(peer.clone());
                }
            }
        }
        SearchPage {
            total: total.max(messages.len() as u32),
            messages,
            peers,
        }
    }
}
