//! Telegram News feed adapter built on the generated layer-237 `feed.*` TL types.

use std::cmp::Ordering;

use grammers_client::media::Media as GrammersMedia;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::tl;
use grammers_client::Client;

use tgx_core::api::ApiError;
use tgx_core::model::{
    Message, MessageId, NewsFeedPage, NewsFeedType, NewsPosition, NewsPost, Peer, PeerId, SendState,
};

use super::*;
use crate::convert::{convert_entity, convert_media, convert_peer};

const NEWS_PAGE_LIMIT_MAX: u32 = 200;

impl GrammersBackend {
    pub(super) async fn fetch_news_feed(
        &self,
        feed_type: NewsFeedType,
        offset: Option<NewsPosition>,
        query: Option<String>,
        refresh: bool,
        limit: u32,
    ) -> Result<NewsFeedPage, ApiError> {
        let client = self.client().await?;
        let limit = limit.clamp(1, NEWS_PAGE_LIMIT_MAX) as i32;
        match feed_type {
            NewsFeedType::Added => {
                let request = tl::functions::feed::GetFeed {
                    offset_to_max_read: false,
                    filter_id: 0,
                    settings: None,
                    offset_position: offset.clone().map(feed_position),
                    add_offset: 0,
                    limit,
                    max_position: None,
                    min_position: None,
                    hash: 0,
                };
                let response = tgx_core::timeout::run_request(
                    REQUEST_TIMEOUT,
                    "News feed request timed out",
                    client.invoke(&request),
                )
                .await
                .map_err(anyhow_error)?
                .map_err(invocation_error)?;
                let replace = offset.is_none();
                convert_feed_messages(&client, response, replace)
            }
            NewsFeedType::ForYou => {
                let query = query
                    .map(|query| query.trim().to_string())
                    .filter(|query| !query.is_empty());
                let request = tl::functions::feed::GetForYou {
                    refresh,
                    query,
                    limit,
                };
                let response = tgx_core::timeout::run_request(
                    REQUEST_TIMEOUT,
                    "News For You request timed out",
                    client.invoke(&request),
                )
                .await
                .map_err(anyhow_error)?
                .map_err(invocation_error)?;
                convert_for_you(&client, response)
            }
        }
    }

    pub(super) async fn mark_news_read(&self, position: NewsPosition) -> Result<(), ApiError> {
        let client = self.client().await?;
        let request = tl::functions::feed::ReadFeed {
            filter_id: 0,
            max_position: feed_position(position),
        };
        let _ = tgx_core::timeout::run_request(
            REQUEST_TIMEOUT,
            "News read request timed out",
            client.invoke(&request),
        )
        .await
        .map_err(anyhow_error)?
        .map_err(invocation_error)?;
        Ok(())
    }
}

fn feed_position(position: NewsPosition) -> tl::enums::FeedPosition {
    tl::enums::FeedPosition::Position(tl::types::FeedPosition {
        date: position.date as i32,
        peer: tl::enums::Peer::Channel(tl::types::PeerChannel {
            channel_id: position.peer_id.0,
        }),
        id: position.message_id.0,
    })
}

fn news_position(position: &tl::enums::FeedPosition) -> NewsPosition {
    let tl::enums::FeedPosition::Position(position) = position;
    NewsPosition {
        date: i64::from(position.date),
        peer_id: PeerId(
            SessionPeerId::from(&position.peer)
                .bare_id()
                .unwrap_or_default(),
        ),
        message_id: MessageId(position.id),
    }
}

fn convert_feed_messages(
    client: &Client,
    response: tl::enums::feed::FeedMessages,
    replace: bool,
) -> Result<NewsFeedPage, ApiError> {
    let tl::enums::feed::FeedMessages::Messages(response) = response else {
        return Ok(NewsFeedPage {
            feed_type: NewsFeedType::Added,
            posts: Vec::new(),
            next_position: None,
            read_max_position: None,
            has_more: false,
            replace,
            recommendation_id: None,
        });
    };
    let peers = convert_peers(client, &response.chats, &response.users);
    let posts: Vec<NewsPost> = response
        .messages
        .iter()
        .filter_map(|raw| convert_post(raw, &peers))
        .collect();
    let has_more = !posts.is_empty();
    let next_position = if has_more {
        response
            .min_position
            .as_ref()
            .map(news_position)
            .or_else(|| oldest_position(&posts))
    } else {
        None
    };
    Ok(NewsFeedPage {
        feed_type: NewsFeedType::Added,
        posts,
        next_position,
        read_max_position: response.read_max_position.as_ref().map(news_position),
        has_more,
        replace,
        recommendation_id: None,
    })
}

fn convert_for_you(
    client: &Client,
    response: tl::enums::feed::ForYouFeed,
) -> Result<NewsFeedPage, ApiError> {
    let tl::enums::feed::ForYouFeed::Feed(response) = response;
    let peers = convert_peers(client, &response.chats, &response.users);
    let mut messages = Vec::new();
    for item in response.items {
        match item {
            tl::enums::FeedItem::Message(item) => messages.push(item.message),
            tl::enums::FeedItem::MessageGroup(group) => messages.extend(group.messages),
            tl::enums::FeedItem::InterestCategories => {}
        }
    }
    let posts: Vec<NewsPost> = messages
        .iter()
        .filter_map(|raw| convert_post(raw, &peers))
        .collect();
    Ok(NewsFeedPage {
        feed_type: NewsFeedType::ForYou,
        has_more: false,
        replace: true,
        read_max_position: None,
        next_position: None,
        recommendation_id: response.recommendation_id,
        posts,
    })
}

fn convert_peers(
    client: &Client,
    chats: &[tl::enums::Chat],
    users: &[tl::enums::User],
) -> HashMap<PeerId, Peer> {
    let mut peers = HashMap::new();
    for chat in chats {
        let peer = convert_peer(&GrammersPeer::from_raw(client, chat.clone()));
        peers.insert(peer.id, peer);
    }
    for user in users {
        let peer = convert_peer(&GrammersPeer::User(GrammersUser::from_raw(
            client,
            user.clone(),
        )));
        peers.insert(peer.id, peer);
    }
    peers
}

fn convert_post(raw: &tl::enums::Message, peers: &HashMap<PeerId, Peer>) -> Option<NewsPost> {
    let tl::enums::Message::Message(raw_message) = raw else {
        return None;
    };
    let peer_id = PeerId(
        SessionPeerId::from(&raw_message.peer_id)
            .bare_id()
            .unwrap_or_default(),
    );
    let message = convert_raw_message(raw_message)?;
    let peer = peers.get(&peer_id).cloned().unwrap_or_else(|| Peer {
        id: peer_id,
        kind: tgx_core::model::PeerKind::Channel,
        username: None,
        display_name: format!("Channel {}", peer_id.0),
        phone: None,
        avatar_ref: None,
        send_permissions: None,
    });
    Some(NewsPost { peer, message })
}

fn convert_raw_message(message: &tl::types::Message) -> Option<Message> {
    let peer_id = PeerId(
        SessionPeerId::from(&message.peer_id)
            .bare_id()
            .unwrap_or_default(),
    );
    let sender_id = message
        .from_id
        .as_ref()
        .map(|peer| PeerId(SessionPeerId::from(peer).bare_id().unwrap_or_default()));
    let media = message
        .media
        .clone()
        .and_then(GrammersMedia::from_raw)
        .as_ref()
        .and_then(convert_media);
    let entities = message
        .entities
        .as_ref()
        .map(|entities| {
            entities
                .iter()
                .filter_map(convert_entity)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let reactions = message
        .reactions
        .as_ref()
        .map(tgx_core::api::raw_tl_reactions::convert_message_reactions)
        .unwrap_or_default();
    Some(Message {
        id: MessageId(message.id),
        peer_id,
        sender_id,
        date: i64::from(message.date),
        edit_date: message.edit_date.map(i64::from),
        text: message.message.clone(),
        entities,
        media,
        reply_to_message_id: None,
        grouped_id: message.grouped_id,
        forward_from: None,
        outbound: message.out,
        service: None,
        reactions,
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    })
}

fn oldest_position(posts: &[NewsPost]) -> Option<NewsPosition> {
    posts
        .iter()
        .map(|post| NewsPosition {
            date: post.message.date,
            peer_id: post.message.peer_id,
            message_id: post.message.id,
        })
        .min_by(|a, b| {
            if a == b {
                Ordering::Equal
            } else if a.is_newer_than(b) {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_position_roundtrips_news_position() {
        let position = NewsPosition {
            date: 123,
            peer_id: PeerId(456),
            message_id: MessageId(7),
        };
        let encoded = feed_position(position.clone());
        let tl::enums::FeedPosition::Position(raw) = &encoded;
        assert_eq!(raw.date, 123);
        assert_eq!(raw.id, 7);
        assert_eq!(news_position(&encoded), position);
    }

    #[test]
    fn news_positions_follow_feed_order() {
        let older = NewsPosition {
            date: 100,
            peer_id: PeerId(10),
            message_id: MessageId(5),
        };
        let newer = NewsPosition {
            date: 200,
            peer_id: PeerId(10),
            message_id: MessageId(1),
        };
        assert!(newer.is_newer_than(&older));
    }
}
