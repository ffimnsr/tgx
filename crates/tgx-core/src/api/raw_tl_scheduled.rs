//! Raw TL adapters for scheduled messages and rich formatting entities (TD-411).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::PeerRef;

use crate::model::{Message, MessageEntity, MessageId, PeerId, SendState};
use crate::timeout::run_request;

/// Convert protocol-independent [`MessageEntity`] values into Telegram TL entities.
pub fn to_tl_entities(entities: &[MessageEntity]) -> Vec<tl::enums::MessageEntity> {
    entities.iter().filter_map(to_tl_entity).collect()
}

fn to_tl_entity(entity: &MessageEntity) -> Option<tl::enums::MessageEntity> {
    let offset = i32::try_from(entity.offset).ok()?;
    let length = i32::try_from(entity.length).ok()?;
    if length <= 0 {
        return None;
    }
    match entity.kind.as_str() {
        "bold" => Some(tl::enums::MessageEntity::Bold(
            tl::types::MessageEntityBold { offset, length },
        )),
        "italic" => Some(tl::enums::MessageEntity::Italic(
            tl::types::MessageEntityItalic { offset, length },
        )),
        "underline" => Some(tl::enums::MessageEntity::Underline(
            tl::types::MessageEntityUnderline { offset, length },
        )),
        "strike" | "strikethrough" => Some(tl::enums::MessageEntity::Strike(
            tl::types::MessageEntityStrike { offset, length },
        )),
        "code" => Some(tl::enums::MessageEntity::Code(
            tl::types::MessageEntityCode { offset, length },
        )),
        "pre" => Some(tl::enums::MessageEntity::Pre(tl::types::MessageEntityPre {
            offset,
            length,
            language: entity.url.clone().unwrap_or_default(),
        })),
        "text_url" => Some(tl::enums::MessageEntity::TextUrl(
            tl::types::MessageEntityTextUrl {
                offset,
                length,
                url: entity.url.clone()?,
            },
        )),
        "spoiler" => Some(tl::enums::MessageEntity::Spoiler(
            tl::types::MessageEntitySpoiler { offset, length },
        )),
        "blockquote" => Some(tl::enums::MessageEntity::Blockquote(
            tl::types::MessageEntityBlockquote {
                collapsed: false,
                offset,
                length,
            },
        )),
        _ => None,
    }
}

/// Convert Telegram TL entities into protocol-independent [`MessageEntity`] values.
pub fn from_tl_entities(entities: &[tl::enums::MessageEntity]) -> Vec<MessageEntity> {
    entities.iter().filter_map(from_tl_entity).collect()
}

fn from_tl_entity(entity: &tl::enums::MessageEntity) -> Option<MessageEntity> {
    use tl::enums::MessageEntity as Entity;
    let (kind, offset, length, url) = match entity {
        Entity::Bold(v) => ("bold", v.offset, v.length, None),
        Entity::Italic(v) => ("italic", v.offset, v.length, None),
        Entity::Underline(v) => ("underline", v.offset, v.length, None),
        Entity::Strike(v) => ("strike", v.offset, v.length, None),
        Entity::Code(v) => ("code", v.offset, v.length, None),
        Entity::Pre(v) => (
            "pre",
            v.offset,
            v.length,
            (!v.language.is_empty()).then(|| v.language.clone()),
        ),
        Entity::TextUrl(v) => ("text_url", v.offset, v.length, Some(v.url.clone())),
        Entity::Url(v) => ("url", v.offset, v.length, None),
        Entity::Mention(v) => ("mention", v.offset, v.length, None),
        Entity::Hashtag(v) => ("hashtag", v.offset, v.length, None),
        Entity::BotCommand(v) => ("bot_command", v.offset, v.length, None),
        Entity::Spoiler(v) => ("spoiler", v.offset, v.length, None),
        Entity::Blockquote(v) => ("blockquote", v.offset, v.length, None),
        _ => return None,
    };
    Some(MessageEntity {
        kind: kind.to_string(),
        offset: offset.max(0) as u32,
        length: length.max(0) as u32,
        url,
        document_id: None,
    })
}

/// Convert a Unix timestamp (seconds) into a [`SystemTime`] suitable for
/// `InputMessage::schedule_date`.
pub fn schedule_system_time(unix_secs: i64) -> Option<SystemTime> {
    let secs = u64::try_from(unix_secs).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(secs))
}

/// Load scheduled messages queued for `peer_ref`.
pub async fn get_scheduled_history(
    client: &Client,
    peer_id: PeerId,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<Vec<Message>> {
    let response = run_request(
        timeout,
        "Scheduled messages request timed out",
        client.invoke(&tl::functions::messages::GetScheduledHistory {
            peer: peer_ref.into(),
            hash: 0,
        }),
    )
    .await
    .context("Failed to fetch scheduled messages")??;

    let raw_messages = match response {
        tl::enums::messages::Messages::Messages(m) => m.messages,
        tl::enums::messages::Messages::Slice(m) => m.messages,
        tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
        tl::enums::messages::Messages::NotModified(_) => Vec::new(),
    };

    let mut messages = Vec::new();
    for raw in raw_messages {
        if let tl::enums::Message::Message(msg) = raw {
            let entities = msg
                .entities
                .as_deref()
                .map(from_tl_entities)
                .unwrap_or_default();
            messages.push(Message {
                id: MessageId(msg.id),
                peer_id,
                sender_id: None,
                date: i64::from(msg.date),
                edit_date: msg.edit_date.map(i64::from),
                text: msg.message,
                entities,
                media: None,
                reply_to_message_id: None,
                grouped_id: msg.grouped_id,
                forward_from: None,
                outbound: true,
                service: None,
                reactions: Vec::new(),
                comments: None,
                send_state: SendState::Pending,
                local_id: None,
            });
        }
    }
    messages.sort_by_key(|m| m.date);
    Ok(messages)
}

/// Immediately deliver scheduled messages identified by `message_ids`.
pub async fn send_scheduled_messages(
    client: &Client,
    peer_ref: PeerRef,
    message_ids: &[MessageId],
    timeout: Option<Duration>,
) -> Result<()> {
    let ids: Vec<i32> = message_ids.iter().map(|id| id.0).collect();
    run_request(
        timeout,
        "Send scheduled messages timed out",
        client.invoke(&tl::functions::messages::SendScheduledMessages {
            peer: peer_ref.into(),
            id: ids,
        }),
    )
    .await
    .context("Failed to send scheduled messages")??;
    Ok(())
}

/// Delete scheduled messages identified by `message_ids`.
pub async fn delete_scheduled_messages(
    client: &Client,
    peer_ref: PeerRef,
    message_ids: &[MessageId],
    timeout: Option<Duration>,
) -> Result<()> {
    let ids: Vec<i32> = message_ids.iter().map(|id| id.0).collect();
    run_request(
        timeout,
        "Delete scheduled messages timed out",
        client.invoke(&tl::functions::messages::DeleteScheduledMessages {
            peer: peer_ref.into(),
            id: ids,
        }),
    )
    .await
    .context("Failed to delete scheduled messages")??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_rich_formatting_entities() {
        let input = vec![
            MessageEntity {
                kind: "bold".into(),
                offset: 0,
                length: 4,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "italic".into(),
                offset: 5,
                length: 6,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "underline".into(),
                offset: 12,
                length: 3,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "strike".into(),
                offset: 16,
                length: 4,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "code".into(),
                offset: 21,
                length: 4,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "pre".into(),
                offset: 26,
                length: 5,
                url: Some("rust".into()),
                document_id: None,
            },
            MessageEntity {
                kind: "text_url".into(),
                offset: 32,
                length: 4,
                url: Some("https://example.com".into()),
                document_id: None,
            },
            MessageEntity {
                kind: "spoiler".into(),
                offset: 37,
                length: 6,
                url: None,
                document_id: None,
            },
            MessageEntity {
                kind: "blockquote".into(),
                offset: 44,
                length: 8,
                url: None,
                document_id: None,
            },
        ];
        let tl_entities = to_tl_entities(&input);
        assert_eq!(tl_entities.len(), input.len());
        let decoded = from_tl_entities(&tl_entities);
        assert_eq!(decoded, input);
    }

    #[test]
    fn schedule_system_time_converts_positive_timestamps() {
        assert!(schedule_system_time(1_700_000_000).is_some());
        assert!(schedule_system_time(-10).is_none());
    }
}
