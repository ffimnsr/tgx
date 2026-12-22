//! Telegram News feed raw TL adapter.
//!
//! The pinned grammers schema predates the `feed.*` API, so the small set of
//! request/response constructors used by News is defined here and parsed into
//! the protocol-independent `tgx_core` model.

use std::cmp::Ordering;

use grammers_client::media::Media as GrammersMedia;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::tl::{self, deserialize::Cursor, Deserializable, RemoteCall, Serializable};
use grammers_session::types::PeerId as SessionPeerId;

use tgx_core::api::ApiError;
use tgx_core::model::{
    Message, MessageId, NewsFeedPage, NewsFeedType, NewsPosition, NewsPost, Peer, PeerId, SendState,
};

use super::*;
use crate::convert::{convert_entity, convert_media, convert_peer};

const FEED_POSITION_ID: u32 = 0x5059_dc73;
const FEED_SETTINGS_ID: u32 = 0x7212_51fe;
const FEED_MESSAGES_ID: u32 = 0xb570_4d14;
const FEED_MESSAGES_NOT_MODIFIED_ID: u32 = 0xc7a1_96e2;
const FOR_YOU_FEED_ID: u32 = 0xbea1_6ebd;
const FEED_ITEM_MESSAGE_ID: u32 = 0x7e73_b3a5;
const FEED_ITEM_MESSAGE_GROUP_ID: u32 = 0x652f_4c71;
const FEED_ITEM_INTEREST_CATEGORIES_ID: u32 = 0x6be7_187b;
const GET_FEED_ID: u32 = 0x9be2_8f71;
const GET_FOR_YOU_ID: u32 = 0x33b8_e5eb;
const READ_FEED_ID: u32 = 0xb436_c1ff;

const NEWS_PAGE_LIMIT_MAX: u32 = 200;

struct GetFeedRequest {
    offset: Option<NewsPosition>,
    limit: u32,
}

impl Serializable for GetFeedRequest {
    fn serialize(&self, buf: &mut impl Extend<u8>) {
        let flags = if self.offset.is_some() { 1u32 } else { 0 };
        GET_FEED_ID.serialize(buf);
        flags.serialize(buf);
        0i32.serialize(buf);
        if let Some(position) = &self.offset {
            serialize_news_position(position, buf);
        }
        0i32.serialize(buf);
        (self.limit.min(NEWS_PAGE_LIMIT_MAX) as i32).serialize(buf);
        0i64.serialize(buf);
    }
}

impl RemoteCall for GetFeedRequest {
    type Return = RawFeedMessages;
}

struct GetForYouRequest {
    query: Option<String>,
    refresh: bool,
    limit: u32,
}

impl Serializable for GetForYouRequest {
    fn serialize(&self, buf: &mut impl Extend<u8>) {
        let flags =
            (if self.query.is_some() { 1u32 } else { 0 }) | (if self.refresh { 2u32 } else { 0 });
        GET_FOR_YOU_ID.serialize(buf);
        flags.serialize(buf);
        if let Some(query) = &self.query {
            query.serialize(buf);
        }
        (self.limit.min(NEWS_PAGE_LIMIT_MAX) as i32).serialize(buf);
    }
}

impl RemoteCall for GetForYouRequest {
    type Return = RawForYouFeed;
}

struct ReadFeedRequest {
    position: NewsPosition,
}

impl Serializable for ReadFeedRequest {
    fn serialize(&self, buf: &mut impl Extend<u8>) {
        READ_FEED_ID.serialize(buf);
        0i32.serialize(buf);
        serialize_news_position(&self.position, buf);
    }
}

struct IgnoredResponse;

impl Deserializable for IgnoredResponse {
    fn deserialize(_buf: &mut Cursor<'_>) -> tl::deserialize::Result<Self> {
        Ok(Self)
    }
}

impl RemoteCall for ReadFeedRequest {
    type Return = IgnoredResponse;
}

fn serialize_news_position(position: &NewsPosition, buf: &mut impl Extend<u8>) {
    FEED_POSITION_ID.serialize(buf);
    (position.date as i32).serialize(buf);
    tl::enums::Peer::Channel(tl::types::PeerChannel {
        channel_id: position.peer_id.0,
    })
    .serialize(buf);
    position.message_id.0.serialize(buf);
}

struct RawFeedMessages {
    messages: Vec<tl::enums::Message>,
    chats: Vec<tl::enums::Chat>,
    users: Vec<tl::enums::User>,
    min_position: Option<NewsPosition>,
    read_max_position: Option<NewsPosition>,
    not_modified: bool,
}

impl Deserializable for RawFeedMessages {
    fn deserialize(buf: &mut Cursor<'_>) -> tl::deserialize::Result<Self> {
        match read_u32(buf)? {
            FEED_MESSAGES_ID => {
                let flags = read_u32(buf)?;
                skip_feed_settings(buf)?;
                let _max_position = if flags & (1 << 0) != 0 {
                    Some(read_news_position(buf)?)
                } else {
                    None
                };
                let min_position = if flags & (1 << 1) != 0 {
                    Some(read_news_position(buf)?)
                } else {
                    None
                };
                let read_max_position = if flags & (1 << 2) != 0 {
                    Some(read_news_position(buf)?)
                } else {
                    None
                };
                let messages = tl::Deserializable::deserialize(buf)?;
                let chats = tl::Deserializable::deserialize(buf)?;
                let users = tl::Deserializable::deserialize(buf)?;
                Ok(Self {
                    messages,
                    chats,
                    users,
                    min_position,
                    read_max_position,
                    not_modified: false,
                })
            }
            FEED_MESSAGES_NOT_MODIFIED_ID => {
                skip_feed_settings(buf)?;
                Ok(Self {
                    messages: Vec::new(),
                    chats: Vec::new(),
                    users: Vec::new(),
                    min_position: None,
                    read_max_position: None,
                    not_modified: true,
                })
            }
            id => Err(tl::deserialize::Error::UnexpectedConstructor { id }),
        }
    }
}

struct RawForYouFeed {
    messages: Vec<tl::enums::Message>,
    chats: Vec<tl::enums::Chat>,
    users: Vec<tl::enums::User>,
    recommendation_id: Option<i64>,
}

impl Deserializable for RawForYouFeed {
    fn deserialize(buf: &mut Cursor<'_>) -> tl::deserialize::Result<Self> {
        let constructor = read_u32(buf)?;
        if constructor != FOR_YOU_FEED_ID {
            return Err(tl::deserialize::Error::UnexpectedConstructor { id: constructor });
        }
        let flags = read_u32(buf)?;
        let items: Vec<RawFeedItem> = tl::Deserializable::deserialize(buf)?;
        let chats = tl::Deserializable::deserialize(buf)?;
        let users = tl::Deserializable::deserialize(buf)?;
        let recommendation_id = if flags & (1 << 0) != 0 {
            Some(read_i64(buf)?)
        } else {
            None
        };
        let mut messages = Vec::new();
        for item in items {
            match item {
                RawFeedItem::Message(message) => messages.push(*message),
                RawFeedItem::MessageGroup(group) => messages.extend(group),
                RawFeedItem::InterestCategories => {}
            }
        }
        Ok(Self {
            messages,
            chats,
            users,
            recommendation_id,
        })
    }
}

enum RawFeedItem {
    Message(Box<tl::enums::Message>),
    MessageGroup(Vec<tl::enums::Message>),
    InterestCategories,
}

impl Deserializable for RawFeedItem {
    fn deserialize(buf: &mut Cursor<'_>) -> tl::deserialize::Result<Self> {
        match read_u32(buf)? {
            FEED_ITEM_MESSAGE_ID => Ok(Self::Message(Box::new(tl::Deserializable::deserialize(
                buf,
            )?))),
            FEED_ITEM_MESSAGE_GROUP_ID => {
                Ok(Self::MessageGroup(tl::Deserializable::deserialize(buf)?))
            }
            FEED_ITEM_INTEREST_CATEGORIES_ID => Ok(Self::InterestCategories),
            id => Err(tl::deserialize::Error::UnexpectedConstructor { id }),
        }
    }
}

fn read_u32(buf: &mut Cursor<'_>) -> tl::deserialize::Result<u32> {
    let mut bytes = [0u8; 4];
    buf.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_i64(buf: &mut Cursor<'_>) -> tl::deserialize::Result<i64> {
    let mut bytes = [0u8; 8];
    buf.read_exact(&mut bytes)?;
    Ok(i64::from_le_bytes(bytes))
}

fn read_news_position(buf: &mut Cursor<'_>) -> tl::deserialize::Result<NewsPosition> {
    let constructor = read_u32(buf)?;
    if constructor != FEED_POSITION_ID {
        return Err(tl::deserialize::Error::UnexpectedConstructor { id: constructor });
    }
    let date: i32 = tl::Deserializable::deserialize(buf)?;
    let peer: tl::enums::Peer = tl::Deserializable::deserialize(buf)?;
    let message_id: i32 = tl::Deserializable::deserialize(buf)?;
    Ok(NewsPosition {
        date: i64::from(date),
        peer_id: PeerId(SessionPeerId::from(peer).bare_id()),
        message_id: MessageId(message_id),
    })
}

fn skip_feed_settings(buf: &mut Cursor<'_>) -> tl::deserialize::Result<()> {
    let constructor = read_u32(buf)?;
    if constructor != FEED_SETTINGS_ID {
        return Err(tl::deserialize::Error::UnexpectedConstructor { id: constructor });
    }
    let flags = read_u32(buf)?;
    let _filter_ids: Vec<i32> = tl::Deserializable::deserialize(buf)?;
    if flags & (1 << 2) != 0 {
        let _translate_to: String = tl::Deserializable::deserialize(buf)?;
    }
    if flags & (1 << 3) != 0 {
        let _do_not_translate: Vec<String> = tl::Deserializable::deserialize(buf)?;
    }
    Ok(())
}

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
        let limit = limit.clamp(1, NEWS_PAGE_LIMIT_MAX);
        match feed_type {
            NewsFeedType::Added => {
                let request = GetFeedRequest { offset, limit };
                let response = tgx_core::timeout::run_request(
                    REQUEST_TIMEOUT,
                    "News feed request timed out",
                    client.invoke(&request),
                )
                .await
                .map_err(anyhow_error)?
                .map_err(invocation_error)?;
                let replace = request.offset.is_none();
                convert_feed_messages(&client, response, replace)
            }
            NewsFeedType::ForYou => {
                let query = query
                    .map(|query| query.trim().to_string())
                    .filter(|query| !query.is_empty());
                let request = GetForYouRequest {
                    query,
                    refresh,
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
        let request = ReadFeedRequest { position };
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

fn convert_feed_messages(
    client: &Client,
    response: RawFeedMessages,
    replace: bool,
) -> Result<NewsFeedPage, ApiError> {
    let peers = convert_peers(client, &response.chats, &response.users);
    let posts: Vec<NewsPost> = response
        .messages
        .iter()
        .filter_map(|raw| convert_post(raw, &peers))
        .collect();
    let has_more = !response.not_modified && !posts.is_empty();
    let next_position = if has_more {
        response.min_position.or_else(|| oldest_position(&posts))
    } else {
        None
    };
    Ok(NewsFeedPage {
        feed_type: NewsFeedType::Added,
        posts,
        next_position,
        read_max_position: response.read_max_position,
        has_more,
        replace,
        recommendation_id: None,
    })
}

fn convert_for_you(client: &Client, response: RawForYouFeed) -> Result<NewsFeedPage, ApiError> {
    let peers = convert_peers(client, &response.chats, &response.users);
    let posts: Vec<NewsPost> = response
        .messages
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
    let peer_id = PeerId(SessionPeerId::from(&raw_message.peer_id).bare_id());
    let message = convert_raw_message(raw_message)?;
    let peer = peers.get(&peer_id).cloned().unwrap_or_else(|| Peer {
        id: peer_id,
        kind: tgx_core::model::PeerKind::Channel,
        username: None,
        display_name: format!("Channel {}", peer_id.0),
        phone: None,
        avatar_ref: None,
    });
    Some(NewsPost { peer, message })
}

fn convert_raw_message(message: &tl::types::Message) -> Option<Message> {
    let peer_id = PeerId(SessionPeerId::from(&message.peer_id).bare_id());
    let sender_id = message
        .from_id
        .as_ref()
        .map(|peer| PeerId(SessionPeerId::from(peer).bare_id()));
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
    fn get_feed_request_serializes_constructor_and_offset() {
        let position = NewsPosition {
            date: 123,
            peer_id: PeerId(456),
            message_id: MessageId(7),
        };
        let bytes = GetFeedRequest {
            offset: Some(position),
            limit: 30,
        }
        .to_bytes();
        assert_eq!(&bytes[0..4], &GET_FEED_ID.to_le_bytes());
        assert_eq!(&bytes[4..8], &1u32.to_le_bytes());
        assert_eq!(&bytes[8..12], &0i32.to_le_bytes());
        assert_eq!(&bytes[12..16], &FEED_POSITION_ID.to_le_bytes());
    }

    #[test]
    fn for_you_request_encodes_query_and_refresh_flags() {
        let bytes = GetForYouRequest {
            query: Some("rust".into()),
            refresh: true,
            limit: 30,
        }
        .to_bytes();
        assert_eq!(&bytes[0..4], &GET_FOR_YOU_ID.to_le_bytes());
        assert_eq!(&bytes[4..8], &3u32.to_le_bytes());
        assert_eq!(bytes[8], 4);
        assert_eq!(&bytes[9..13], b"rust");
        assert_eq!(&bytes[16..20], &30i32.to_le_bytes());
    }

    #[test]
    fn parses_feed_messages_response_and_read_position() {
        let mut bytes = Vec::new();
        FEED_MESSAGES_ID.serialize(&mut bytes);
        (1u32 << 2).serialize(&mut bytes);
        FEED_SETTINGS_ID.serialize(&mut bytes);
        0u32.serialize(&mut bytes);
        Vec::<i32>::new().serialize(&mut bytes);
        FEED_POSITION_ID.serialize(&mut bytes);
        123i32.serialize(&mut bytes);
        tl::enums::Peer::Channel(tl::types::PeerChannel { channel_id: 456 }).serialize(&mut bytes);
        9i32.serialize(&mut bytes);
        for _ in 0..3 {
            0x1cb5_c415u32.serialize(&mut bytes);
            0u32.serialize(&mut bytes);
        }

        let parsed = RawFeedMessages::from_bytes(&bytes).unwrap();
        assert!(!parsed.not_modified);
        assert!(parsed.messages.is_empty());
        assert_eq!(
            parsed.read_max_position,
            Some(NewsPosition {
                date: 123,
                peer_id: PeerId(456),
                message_id: MessageId(9),
            })
        );
    }

    #[test]
    fn parses_not_modified_feed_response() {
        let mut bytes = Vec::new();
        FEED_MESSAGES_NOT_MODIFIED_ID.serialize(&mut bytes);
        FEED_SETTINGS_ID.serialize(&mut bytes);
        0u32.serialize(&mut bytes);
        Vec::<i32>::new().serialize(&mut bytes);
        let parsed = RawFeedMessages::from_bytes(&bytes).unwrap();
        assert!(parsed.not_modified);
        assert!(parsed.read_max_position.is_none());
    }
}
