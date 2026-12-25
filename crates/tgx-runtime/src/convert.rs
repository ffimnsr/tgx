//! Conversions from `grammers-client` types to protocol-independent `tgx-core` models.

use grammers_client::media::Media as GrammersMedia;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::update::Update as GrammersUpdate;
use grammers_session::types::PeerId as SessionPeerId;

use tgx_core::model::{
    AccountId, Dialog, FolderId, Media, MediaId, MediaKind, Message, MessageComments,
    MessageEntity, MessageId, Peer, PeerId, PeerKind,
};

use crate::backend::BackendUpdate;

pub(crate) fn session_peer_bare(id: SessionPeerId) -> i64 {
    id.bare_id().unwrap_or_default()
}

pub(crate) fn convert_user(user: &GrammersUser) -> Peer {
    let id = user.id();
    let mut display_name = user.first_name().unwrap_or_default().to_string();
    if let Some(last) = user.last_name() {
        if !display_name.is_empty() {
            display_name.push(' ');
        }
        display_name.push_str(last);
    }
    Peer {
        id: PeerId(session_peer_bare(id)),
        kind: PeerKind::User,
        username: user.username().map(str::to_string),
        display_name,
        phone: user.phone().map(str::to_string),
        avatar_ref: None,
        send_permissions: None,
    }
}

pub(crate) fn account_id_from_user(user: &GrammersUser) -> AccountId {
    AccountId(session_peer_bare(user.id()).to_string())
}

pub(crate) fn convert_peer(peer: &GrammersPeer) -> Peer {
    let id = peer.id();
    let kind = match peer {
        GrammersPeer::User(user) => {
            if user.is_bot() {
                PeerKind::Bot
            } else {
                PeerKind::User
            }
        }
        GrammersPeer::Group(group) => {
            if group.is_megagroup() {
                PeerKind::Supergroup
            } else {
                PeerKind::Group
            }
        }
        GrammersPeer::Channel(_) => PeerKind::Channel,
        _ => PeerKind::Unknown,
    };
    let phone = match peer {
        GrammersPeer::User(user) => user.phone().map(str::to_string),
        _ => None,
    };
    let send_permissions = match peer {
        GrammersPeer::Channel(channel) if !channel.raw.min => Some(
            tgx_core::api::raw_tl_permissions::channel_send_permissions(&channel.raw),
        ),
        GrammersPeer::Group(group) => match &group.raw {
            grammers_client::tl::enums::Chat::Channel(channel) if channel.min => None,
            _ => Some(tgx_core::api::raw_tl_permissions::chat_send_permissions(
                &group.raw,
            )),
        },
        _ => None,
    };
    Peer {
        id: PeerId(session_peer_bare(id)),
        kind,
        username: peer.username().map(str::to_string),
        display_name: peer.name().unwrap_or_default().to_string(),
        phone,
        avatar_ref: None,
        send_permissions,
    }
}

pub(crate) fn convert_dialog(dialog: &grammers_client::peer::Dialog) -> Dialog {
    let peer = convert_peer(dialog.peer());
    let last_message = dialog.last_message.as_ref().map(convert_message);
    let (folder_id, pinned, unread_count, read_inbox_max_id, read_outbox_max_id, mute_until) =
        match &dialog.raw {
            grammers_client::tl::enums::Dialog::Dialog(raw) => {
                let mute_until = match &raw.notify_settings {
                    grammers_client::tl::enums::PeerNotifySettings::Settings(settings) => {
                        settings.mute_until.map(i64::from)
                    }
                };
                (
                    raw.folder_id.map(FolderId),
                    raw.pinned,
                    raw.unread_count.max(0) as u32,
                    raw.read_inbox_max_id,
                    raw.read_outbox_max_id,
                    mute_until,
                )
            }
            grammers_client::tl::enums::Dialog::Folder(raw) => (
                None,
                raw.pinned,
                (raw.unread_muted_messages_count + raw.unread_unmuted_messages_count).max(0) as u32,
                raw.top_message,
                raw.top_message,
                None,
            ),
            grammers_client::tl::enums::Dialog::Community(raw) => (None, raw.pinned, 0, 0, 0, None),
        };
    let last_message_id = last_message.as_ref().map(|message| message.id);
    let last_message_date = last_message.as_ref().map(|message| message.date);
    Dialog {
        peer_id: peer.id,
        folder_id,
        pinned,
        unread_count,
        read_inbox_max_id,
        read_outbox_max_id,
        last_message_id,
        last_message_date,
        mute_until,
        sort_key: last_message_date.unwrap_or_default(),
    }
}

pub(crate) fn dialog_preview(dialog: &grammers_client::peer::Dialog) -> Option<String> {
    let message = dialog.last_message.as_ref()?;
    convert_message(message).preview_line()
}

pub(crate) fn convert_message(message: &grammers_client::message::Message) -> Message {
    let peer_id = PeerId(session_peer_bare(message.peer_id()));
    let sender_id = message.sender_id().map(|id| PeerId(session_peer_bare(id)));
    let media = message.media().as_ref().and_then(convert_media);
    let entities = message
        .fmt_entities()
        .map(|entities| {
            entities
                .iter()
                .filter_map(convert_entity)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let (reactions, comments) = match &message.raw {
        grammers_client::tl::enums::Message::Message(raw) => (
            raw.reactions
                .as_ref()
                .map(tgx_core::api::raw_tl_reactions::convert_message_reactions)
                .unwrap_or_default(),
            raw.replies.as_ref().and_then(convert_message_replies),
        ),
        _ => (Vec::new(), None),
    };
    Message {
        id: MessageId(message.id()),
        peer_id,
        sender_id,
        date: message.date().as_second(),
        edit_date: message.edit_date().map(|date| date.as_second()),
        text: message.text().to_string(),
        entities,
        media,
        reply_to_message_id: message.reply_to_message_id().map(MessageId),
        grouped_id: message.grouped_id(),
        forward_from: None,
        outbound: message.outgoing(),
        service: message
            .action()
            .map(|action| crate::service_text::render_service_action(message, action)),
        reactions,
        comments,
        send_state: tgx_core::model::SendState::Sent,
        local_id: None,
    }
}

fn convert_message_replies(
    replies: &grammers_client::tl::enums::MessageReplies,
) -> Option<MessageComments> {
    let grammers_client::tl::enums::MessageReplies::Replies(replies) = replies;
    if !replies.comments && replies.replies <= 0 {
        return None;
    }
    Some(MessageComments {
        count: replies.replies.max(0) as u32,
    })
}

pub(crate) fn convert_entity(
    entity: &grammers_client::tl::enums::MessageEntity,
) -> Option<MessageEntity> {
    use grammers_client::tl::enums::MessageEntity as Entity;
    let (kind, offset, length, url, document_id) = match entity {
        Entity::Bold(value) => ("bold", value.offset, value.length, None, None),
        Entity::Italic(value) => ("italic", value.offset, value.length, None, None),
        Entity::Underline(value) => ("underline", value.offset, value.length, None, None),
        Entity::Strike(value) => ("strike", value.offset, value.length, None, None),
        Entity::Code(value) => ("code", value.offset, value.length, None, None),
        Entity::Pre(value) => ("pre", value.offset, value.length, None, None),
        Entity::TextUrl(value) => (
            "text_url",
            value.offset,
            value.length,
            Some(value.url.clone()),
            None,
        ),
        Entity::Url(value) => ("url", value.offset, value.length, None, None),
        Entity::Mention(value) => ("mention", value.offset, value.length, None, None),
        Entity::Hashtag(value) => ("hashtag", value.offset, value.length, None, None),
        Entity::BotCommand(value) => ("bot_command", value.offset, value.length, None, None),
        Entity::Spoiler(value) => ("spoiler", value.offset, value.length, None, None),
        Entity::Blockquote(value) => ("blockquote", value.offset, value.length, None, None),
        Entity::CustomEmoji(value) => (
            "custom_emoji",
            value.offset,
            value.length,
            None,
            Some(value.document_id),
        ),
        _ => return None,
    };
    Some(MessageEntity {
        kind: kind.to_string(),
        offset: offset.max(0) as u32,
        length: length.max(0) as u32,
        url,
        document_id,
    })
}

pub(crate) fn convert_media(media: &GrammersMedia) -> Option<Media> {
    match media {
        GrammersMedia::Photo(photo) => Some(Media {
            id: MediaId(format!("photo:{}", photo.id())),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".to_string()),
            size: photo.size().map(|s| s as u64),
            file_name: None,
            width: None,
            height: None,
            duration: None,
            downloadable: true,
            waveform: None,
        }),
        GrammersMedia::Document(doc) => {
            let mime = doc.mime_type().map(str::to_string);
            let mime_lower = mime.as_deref().unwrap_or("").to_ascii_lowercase();
            let mut is_voice = false;
            let mut is_round_video = false;
            let mut waveform = None;
            if let Some(grammers_client::tl::enums::Document::Document(raw_doc)) = &doc.raw.document
            {
                for attr in &raw_doc.attributes {
                    match attr {
                        grammers_client::tl::enums::DocumentAttribute::Audio(a) => {
                            if a.voice {
                                is_voice = true;
                            }
                            if let Some(raw) = &a.waveform {
                                waveform =
                                    Some(tgx_core::model::VoiceWaveform::from_telegram_bytes(raw));
                            }
                        }
                        grammers_client::tl::enums::DocumentAttribute::Video(v)
                            if v.round_message =>
                        {
                            is_round_video = true;
                        }
                        _ => {}
                    }
                }
            }
            let kind = if is_voice {
                MediaKind::Voice
            } else if is_round_video {
                MediaKind::VideoNote
            } else if doc.is_animated() {
                MediaKind::Animation
            } else if mime_lower.starts_with("video/") {
                MediaKind::Video
            } else if mime_lower.starts_with("audio/") {
                MediaKind::Audio
            } else {
                MediaKind::Document
            };
            let (width, height) = doc
                .resolution()
                .map(|(w, h)| (Some(w.max(0) as u32), Some(h.max(0) as u32)))
                .unwrap_or((None, None));
            let file_name = doc
                .name()
                .map(str::to_string)
                .or_else(|| doc.audio_title().map(str::to_string));
            Some(Media {
                id: MediaId(format!("doc:{}", doc.id())),
                kind,
                mime_type: mime,
                size: doc.size().map(|s| s as u64),
                file_name,
                width,
                height,
                duration: doc.duration().map(|d| d.max(0.0).round() as u32),
                downloadable: true,
                waveform,
            })
        }
        GrammersMedia::Sticker(sticker) => Some(Media {
            id: MediaId(format!("sticker:{}", sticker.document.id())),
            kind: MediaKind::Sticker,
            mime_type: sticker.document.mime_type().map(str::to_string),
            size: sticker.document.size().map(|s| s as u64),
            file_name: sticker.document.name().map(str::to_string),
            width: None,
            height: None,
            duration: None,
            downloadable: true,
            waveform: None,
        }),
        GrammersMedia::Contact(_)
        | GrammersMedia::Poll(_)
        | GrammersMedia::Geo(_)
        | GrammersMedia::Dice(_)
        | GrammersMedia::Venue(_)
        | GrammersMedia::GeoLive(_) => {
            let kind = match media {
                GrammersMedia::Contact(_) => MediaKind::Contact,
                GrammersMedia::Poll(_) => MediaKind::Poll,
                GrammersMedia::Geo(_) | GrammersMedia::GeoLive(_) => MediaKind::Location,
                GrammersMedia::Dice(_) => MediaKind::Dice,
                GrammersMedia::Venue(_) => MediaKind::Venue,
                _ => MediaKind::Unknown,
            };
            Some(Media {
                id: MediaId("grammers".to_string()),
                kind,
                mime_type: None,
                size: None,
                file_name: None,
                width: None,
                height: None,
                duration: None,
                downloadable: true,
                waveform: None,
            })
        }
        // Web page previews are server-side link metadata, not attachments.
        // Link-only messages stay plain text without a preview media card.
        GrammersMedia::WebPage(_) => None,
        _ => Some(Media {
            id: MediaId("grammers".to_string()),
            kind: MediaKind::Unknown,
            mime_type: None,
            size: None,
            file_name: None,
            width: None,
            height: None,
            duration: None,
            downloadable: false,
            waveform: None,
        }),
    }
}

pub(crate) fn message_peers(message: &grammers_client::message::Message) -> Vec<Peer> {
    let mut peers = Vec::new();
    if let Some(peer) = message.peer() {
        let peer = convert_peer(peer);
        peers.push(peer);
    }
    if let Some(sender) = message.sender() {
        let sender = convert_peer(sender);
        if !peers.iter().any(|peer| peer.id == sender.id) {
            peers.push(sender);
        }
    }
    peers
}

pub(crate) fn convert_update(update: GrammersUpdate) -> Vec<BackendUpdate> {
    match update {
        GrammersUpdate::NewMessage(message) => {
            let mut updates = Vec::new();
            for peer in message_peers(&message) {
                updates.push(BackendUpdate::PeerUpdated(peer));
            }
            updates.push(BackendUpdate::MessageUpsert(convert_message(&message)));
            updates
        }
        GrammersUpdate::MessageEdited(message) => {
            let mut updates = Vec::new();
            for peer in message_peers(&message) {
                updates.push(BackendUpdate::PeerUpdated(peer));
            }
            updates.push(BackendUpdate::MessageEdited(convert_message(&message)));
            updates
        }
        GrammersUpdate::MessageDeleted(deletion) => {
            let peer_id = deletion.channel_id().map(PeerId).unwrap_or(PeerId(0));
            deletion
                .messages()
                .iter()
                .map(|message_id| BackendUpdate::MessageDeleted {
                    peer_id,
                    message_id: MessageId(*message_id),
                })
                .collect()
        }
        GrammersUpdate::Raw(raw) => match raw.raw {
            grammers_client::tl::enums::Update::ReadHistoryInbox(update) => {
                vec![BackendUpdate::ReadInbox {
                    peer_id: PeerId(session_peer_bare(SessionPeerId::from(update.peer))),
                    max_message_id: MessageId(update.max_id),
                    unread_count: Some(update.still_unread_count.max(0) as u32),
                }]
            }
            grammers_client::tl::enums::Update::ReadChannelInbox(update) => {
                vec![BackendUpdate::ReadInbox {
                    peer_id: PeerId(update.channel_id),
                    max_message_id: MessageId(update.max_id),
                    unread_count: Some(update.still_unread_count.max(0) as u32),
                }]
            }
            grammers_client::tl::enums::Update::UserTyping(update) => {
                vec![typing_update(PeerId(update.user_id), update.action)]
            }
            grammers_client::tl::enums::Update::ChatUserTyping(update) => {
                vec![typing_update(PeerId(update.chat_id), update.action)]
            }
            grammers_client::tl::enums::Update::ChannelUserTyping(update) => {
                vec![typing_update(PeerId(update.channel_id), update.action)]
            }
            grammers_client::tl::enums::Update::MessageReactions(update) => {
                vec![BackendUpdate::MessageReactions {
                    peer_id: PeerId(session_peer_bare(SessionPeerId::from(update.peer))),
                    message_id: MessageId(update.msg_id),
                    reactions: tgx_core::api::raw_tl_reactions::convert_message_reactions(
                        &update.reactions,
                    ),
                }]
            }
            grammers_client::tl::enums::Update::PhoneCallSignalingData(update) => {
                vec![BackendUpdate::CallSignalingData {
                    call_id: tgx_core::model::CallId(update.phone_call_id),
                    data: update.data,
                }]
            }
            grammers_client::tl::enums::Update::GroupCall(update) => {
                let peer_id = update
                    .peer
                    .clone()
                    .and_then(tgx_core::api::raw_tl_calls::peer_enum_id);
                tgx_core::api::raw_tl_calls::convert_update_group_call(update)
                    .map(|call| {
                        BackendUpdate::GroupCallUpdate(crate::backend::GroupCallUpdate::Call {
                            peer_id,
                            call,
                        })
                    })
                    .into_iter()
                    .collect()
            }
            grammers_client::tl::enums::Update::GroupCallParticipants(update) => {
                let (call, participants, version) =
                    tgx_core::api::raw_tl_calls::convert_group_call_participants(update);
                vec![BackendUpdate::GroupCallUpdate(
                    crate::backend::GroupCallUpdate::Participants {
                        call_id: call.id,
                        participants,
                        version,
                    },
                )]
            }
            grammers_client::tl::enums::Update::GroupCallConnection(update) => {
                let grammers_client::tl::enums::DataJson::Json(data) = update.params;
                vec![BackendUpdate::GroupCallUpdate(
                    crate::backend::GroupCallUpdate::Connection {
                        presentation: update.presentation,
                        params: data.data,
                    },
                )]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn typing_update(
    peer_id: PeerId,
    action: grammers_client::tl::enums::SendMessageAction,
) -> BackendUpdate {
    let typing = !matches!(
        action,
        grammers_client::tl::enums::SendMessageAction::SendMessageCancelAction
    );
    BackendUpdate::Typing { peer_id, typing }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl;
    use grammers_client::update::{MessageDeletion, Raw};
    use grammers_session::updates::State;

    fn raw(update: tl::enums::Update) -> GrammersUpdate {
        GrammersUpdate::Raw(Raw {
            raw: update,
            state: State {
                date: 0,
                seq: 0,
                message_box: None,
            },
        })
    }

    #[test]
    fn read_channel_inbox_preserves_still_unread_count() {
        let updates = convert_update(raw(tl::enums::Update::ReadChannelInbox(
            tl::types::UpdateReadChannelInbox {
                folder_id: None,
                channel_id: 42,
                max_id: 100,
                still_unread_count: 3,
                pts: 7,
            },
        )));
        assert_eq!(
            updates,
            vec![BackendUpdate::ReadInbox {
                peer_id: PeerId(42),
                max_message_id: MessageId(100),
                unread_count: Some(3),
            }]
        );
    }

    #[test]
    fn chat_and_channel_typing_map_peer_ids_and_cancel() {
        let from = tl::enums::Peer::User(tl::types::PeerUser { user_id: 9 });
        let chat = convert_update(raw(tl::enums::Update::ChatUserTyping(
            tl::types::UpdateChatUserTyping {
                chat_id: 55,
                from_id: from.clone(),
                action: tl::enums::SendMessageAction::SendMessageTypingAction,
            },
        )));
        assert_eq!(
            chat,
            vec![BackendUpdate::Typing {
                peer_id: PeerId(55),
                typing: true,
            }]
        );
        let channel = convert_update(raw(tl::enums::Update::ChannelUserTyping(
            tl::types::UpdateChannelUserTyping {
                channel_id: 77,
                top_msg_id: None,
                from_id: from,
                action: tl::enums::SendMessageAction::SendMessageCancelAction,
            },
        )));
        assert_eq!(
            channel,
            vec![BackendUpdate::Typing {
                peer_id: PeerId(77),
                typing: false,
            }]
        );
    }

    #[test]
    fn custom_emoji_entity_preserves_document_id() {
        let entity = tl::enums::MessageEntity::CustomEmoji(tl::types::MessageEntityCustomEmoji {
            offset: 2,
            length: 2,
            document_id: 12345,
        });
        let converted = convert_entity(&entity).expect("custom emoji entity");
        assert_eq!(converted.kind, "custom_emoji");
        assert_eq!(converted.offset, 2);
        assert_eq!(converted.length, 2);
        assert_eq!(converted.document_id, Some(12345));
        assert_eq!(converted.url, None);
    }

    #[test]
    fn message_reactions_update_converts_results() {
        let update = convert_update(raw(tl::enums::Update::MessageReactions(
            tl::types::UpdateMessageReactions {
                peer: tl::enums::Peer::User(tl::types::PeerUser { user_id: 42 }),
                msg_id: 7,
                top_msg_id: None,
                saved_peer_id: None,
                reactions: tl::enums::MessageReactions::Reactions(tl::types::MessageReactions {
                    min: false,
                    can_see_list: false,
                    reactions_as_tags: false,
                    results: vec![tl::enums::ReactionCount::Count(tl::types::ReactionCount {
                        chosen_order: Some(1),
                        reaction: tl::enums::Reaction::Emoji(tl::types::ReactionEmoji {
                            emoticon: "👍".into(),
                        }),
                        count: 2,
                    })],
                    recent_reactions: None,
                    top_reactors: None,
                }),
            },
        )));
        assert_eq!(
            update,
            vec![BackendUpdate::MessageReactions {
                peer_id: PeerId(42),
                message_id: MessageId(7),
                reactions: vec![tgx_core::model::MessageReaction {
                    reaction: tgx_core::model::ReactionKind::Emoji {
                        emoticon: "👍".into(),
                    },
                    count: 2,
                    chosen: true,
                }],
            }]
        );
    }

    #[test]
    fn web_page_link_preview_media_is_not_an_attachment() {
        let webpage = GrammersMedia::WebPage(grammers_client::media::WebPage::from_raw_media(
            tl::types::MessageMediaWebPage {
                force_large_media: false,
                force_small_media: false,
                manual: false,
                safe: false,
                webpage: tl::enums::WebPage::Empty(tl::types::WebPageEmpty {
                    id: 1,
                    url: Some("https://t.me/avzzbv/143221".to_string()),
                }),
            },
        ));
        assert_eq!(convert_media(&webpage), None);
    }

    #[test]
    fn channel_delete_emits_every_message_id() {
        let update = GrammersUpdate::MessageDeleted(MessageDeletion {
            raw: tl::enums::Update::DeleteChannelMessages(tl::types::UpdateDeleteChannelMessages {
                channel_id: 42,
                messages: vec![3, 5, 8],
                pts: 9,
                pts_count: 3,
            }),
            state: State {
                date: 0,
                seq: 0,
                message_box: None,
            },
        });
        assert_eq!(
            convert_update(update),
            vec![
                BackendUpdate::MessageDeleted {
                    peer_id: PeerId(42),
                    message_id: MessageId(3),
                },
                BackendUpdate::MessageDeleted {
                    peer_id: PeerId(42),
                    message_id: MessageId(5),
                },
                BackendUpdate::MessageDeleted {
                    peer_id: PeerId(42),
                    message_id: MessageId(8),
                },
            ]
        );
    }
}
