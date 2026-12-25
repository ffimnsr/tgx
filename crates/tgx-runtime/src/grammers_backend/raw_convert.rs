//! Shared conversion from raw TL message payloads (feed, global search) into
//! normalized `tgx-core` models.

use std::collections::HashMap;

use grammers_client::media::Media as GrammersMedia;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::{PeerId as SessionPeerId, PeerRef};

use tgx_core::model::{Message, MessageId, Peer, PeerId, SendState};

use crate::convert::{convert_entity, convert_media, convert_peer};

pub(super) fn convert_peers(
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

pub(super) fn raw_peer_refs(
    chats: &[tl::enums::Chat],
    users: &[tl::enums::User],
) -> Vec<(PeerId, PeerRef)> {
    let mut refs = Vec::with_capacity(chats.len() + users.len());
    for chat in chats {
        let peer_ref = PeerRef::from(chat);
        if let Some(bare) = peer_ref.id.bare_id() {
            refs.push((PeerId(bare), peer_ref));
        }
    }
    for user in users {
        let peer_ref = PeerRef::from(user);
        if let Some(bare) = peer_ref.id.bare_id() {
            refs.push((PeerId(bare), peer_ref));
        }
    }
    refs
}

pub(super) fn convert_raw_message(message: &tl::types::Message) -> Option<Message> {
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
