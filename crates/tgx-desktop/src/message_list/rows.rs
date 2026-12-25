//! Message bubble view models, date separators, service messages, and album
//! grouping.

use std::collections::HashMap;

use tgx_core::model::{LocalMessageId, MediaKind, Message, MessageId, PeerId, SendState};

use crate::chat_list::{avatar_color, avatar_initials, format_time, ChatListState};
use crate::message_list::media::MediaTracker;
use crate::message_list::media::MediaViewState;
use crate::message_list::rich_text::{self, RichText};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyHeader {
    pub message_id: MessageId,
    pub sender_name: Option<String>,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardHeader {
    pub from: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHeader {
    pub sender_id: PeerId,
    pub sender_name: String,
    pub avatar_initials: String,
    pub avatar_color: u32,
    pub avatar_path: Option<String>,
    pub time: String,
    pub edited: bool,
    pub outbound: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageBubble {
    pub message_id: MessageId,
    pub local_id: Option<LocalMessageId>,
    pub peer_id: PeerId,
    pub date: i64,
    pub header: MessageHeader,
    pub rich_text: RichText,
    pub media: Option<MediaViewState>,
    pub reply: Option<ReplyHeader>,
    pub forward: Option<ForwardHeader>,
    pub send_state: SendState,
    pub send_error: Option<String>,
    pub reactions: Vec<tgx_core::model::MessageReaction>,
    pub comment_count: Option<u32>,
    pub album_id: Option<i64>,
    pub album_index: usize,
    pub album_len: usize,
}

impl MessageBubble {
    pub fn is_pending(&self) -> bool {
        self.send_state == SendState::Pending
    }

    pub fn is_failed(&self) -> bool {
        self.send_state == SendState::Failed
    }

    pub fn has_media(&self) -> bool {
        self.media.is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MessageListItem {
    DateSeparator {
        date: i64,
        label: String,
    },
    Service {
        message_id: MessageId,
        text: String,
        date: i64,
    },
    Message(Box<MessageBubble>),
    Album {
        group_id: i64,
        bubbles: Vec<MessageBubble>,
    },
}

impl MessageListItem {
    pub fn message_ids(&self) -> Vec<MessageId> {
        match self {
            Self::DateSeparator { .. } => Vec::new(),
            Self::Service { message_id, .. } => vec![*message_id],
            Self::Message(bubble) => vec![bubble.message_id],
            Self::Album { bubbles, .. } => bubbles.iter().map(|bubble| bubble.message_id).collect(),
        }
    }
}

/// Build deterministic layout items from messages. Messages are sorted by
/// `(date, message_id)` before grouping so out-of-order updates cannot split
/// albums or misplace separators.
pub fn build_items(
    messages: &[Message],
    peers: &ChatListState,
    self_peer_id: Option<PeerId>,
    media: &MediaTracker,
    send_errors: &HashMap<LocalMessageId, String>,
) -> Vec<MessageListItem> {
    let mut ordered: Vec<&Message> = messages.iter().collect();
    if !messages
        .windows(2)
        .all(|pair| (pair[0].date, pair[0].id) <= (pair[1].date, pair[1].id))
    {
        ordered.sort_by_key(|message| (message.date, message.id));
    }
    let by_id: HashMap<MessageId, &Message> = if ordered
        .iter()
        .any(|message| message.reply_to_message_id.is_some())
    {
        ordered
            .iter()
            .filter(|message| message.id.0 > 0)
            .map(|message| (message.id, *message))
            .collect()
    } else {
        HashMap::new()
    };

    let mut items = Vec::new();
    let mut current_day: Option<i64> = None;
    let mut index = 0;
    while index < ordered.len() {
        let message = ordered[index];
        let day = message.date.div_euclid(86_400);
        if current_day != Some(day) {
            items.push(MessageListItem::DateSeparator {
                date: day * 86_400,
                label: format_date(message.date),
            });
            current_day = Some(day);
        }
        if let Some(service) = &message.service {
            let text = if message.text.trim().is_empty() {
                service.clone()
            } else {
                message.text.clone()
            };
            items.push(MessageListItem::Service {
                message_id: message.id,
                text,
                date: message.date,
            });
            index += 1;
            continue;
        }
        if let Some(group_id) = message.grouped_id {
            let mut end = index + 1;
            while end < ordered.len()
                && ordered[end].grouped_id == Some(group_id)
                && ordered[end].service.is_none()
            {
                end += 1;
            }
            let len = end - index;
            if len > 1 {
                let context = BubbleContext {
                    peers,
                    self_peer_id,
                    by_id: &by_id,
                    media,
                    send_errors,
                };
                let bubbles = (index..end)
                    .map(|offset| {
                        let current = ordered[offset];
                        build_bubble(current, &context, offset - index, len)
                    })
                    .collect();
                items.push(MessageListItem::Album { group_id, bubbles });
                index = end;
                continue;
            }
        }
        let context = BubbleContext {
            peers,
            self_peer_id,
            by_id: &by_id,
            media,
            send_errors,
        };
        items.push(MessageListItem::Message(Box::new(build_bubble(
            message, &context, 0, 1,
        ))));
        index += 1;
    }
    items
}

/// Estimate rendered height for a virtualized message item. The estimate is
/// used for scroll geometry before iced lays out the visible rows.
pub fn estimated_item_height(item: &MessageListItem, show_sender: bool) -> f32 {
    match item {
        MessageListItem::DateSeparator { .. } => 40.0,
        MessageListItem::Service { .. } => 34.0,
        MessageListItem::Message(bubble) => estimated_bubble_height(bubble, show_sender),
        MessageListItem::Album { bubbles, .. } => {
            let extra_rows = bubbles.len().saturating_sub(1).div_ceil(2) as f32;
            let caption_lines = bubbles
                .iter()
                .find(|bubble| !bubble.rich_text.is_empty() && bubble.rich_text.char_count() > 0)
                .map(|bubble| bubble.rich_text.estimated_lines(44))
                .unwrap_or(0);
            // Match HERO_MEDIA_HEIGHT (240px) + extra GRID_MEDIA_HEIGHT (120px) rows + chrome.
            let mut height = 46.0 + 240.0 + extra_rows * 124.0;
            if show_sender
                && bubbles
                    .first()
                    .is_some_and(|bubble| !bubble.header.outbound)
            {
                height += 21.0;
            }
            if caption_lines > 0 {
                height += 8.0 + caption_lines as f32 * 20.0;
            }
            height
        }
    }
}

fn estimated_bubble_height(bubble: &MessageBubble, show_sender: bool) -> f32 {
    let compact = bubble.rich_text.is_plain()
        && bubble.media.is_none()
        && bubble.reply.is_none()
        && bubble.forward.is_none()
        && bubble.send_error.is_none()
        && bubble.rich_text.char_count() <= 40
        && !bubble.rich_text.has_newline();
    let sender_extra = if show_sender && !bubble.header.outbound {
        21.0
    } else {
        0.0
    };
    if compact {
        return 38.0 + sender_extra;
    }
    let lines = bubble.rich_text.estimated_lines(48).min(80);
    let mut height = 36.0 + lines as f32 * 20.0 + sender_extra;
    if bubble.reply.is_some() {
        height += 44.0;
    }
    if bubble.forward.is_some() {
        height += 18.0;
    }
    if let Some(media) = &bubble.media {
        height += match media.kind {
            MediaKind::Audio | MediaKind::Voice => 62.0,
            MediaKind::Sticker => 196.0,
            // Match HERO_MEDIA_HEIGHT (240px) + spacing + controls row (~56px).
            _ => 296.0,
        };
    }
    if bubble.send_error.is_some() {
        height += 18.0;
    }
    if bubble.message_id.0 > 0 {
        height += 26.0;
    }
    height.max(52.0)
}

/// Append newly arrived tail messages to an existing item list in O(delta),
/// preserving date separators and album grouping. Returns false when the
/// fallback full rebuild is required (for example an unusual cross-boundary
/// album layout).
pub fn append_items(
    items: &mut Vec<MessageListItem>,
    state: &super::MessageListState,
    peers: &ChatListState,
    start: usize,
) -> bool {
    let messages = &state.messages;
    if start >= messages.len() {
        return true;
    }
    if items.is_empty() && start != 0 {
        return false;
    }
    let mut by_id: HashMap<MessageId, &Message> = HashMap::new();
    if messages[start..]
        .iter()
        .any(|message| message.reply_to_message_id.is_some())
    {
        for message in messages.iter().filter(|message| message.id.0 > 0) {
            by_id.insert(message.id, message);
        }
    }
    let context = BubbleContext {
        peers,
        self_peer_id: state.self_peer_id,
        by_id: &by_id,
        media: &state.media,
        send_errors: &state.send_errors,
    };
    let mut current_day = if start > 0 {
        Some(messages[start - 1].date.div_euclid(86_400))
    } else {
        None
    };
    for index in start..messages.len() {
        let message = &messages[index];
        if let Some(group_id) = message.grouped_id {
            let continues = index > 0
                && messages[index - 1].grouped_id == Some(group_id)
                && messages[index - 1].service.is_none();
            if continues {
                if let Some(MessageListItem::Album {
                    group_id: existing,
                    bubbles,
                }) = items.last_mut()
                {
                    if *existing != group_id {
                        return false;
                    }
                    let len = bubbles.len() + 1;
                    for bubble in bubbles.iter_mut() {
                        bubble.album_len = len;
                    }
                    let offset = bubbles.len();
                    bubbles.push(build_bubble(message, &context, offset, len));
                    continue;
                }
                if matches!(
                    items.last(),
                    Some(MessageListItem::Message(bubble)) if bubble.album_id == Some(group_id)
                ) {
                    if let Some(MessageListItem::Message(existing)) = items.pop() {
                        let mut first = *existing;
                        first.album_index = 0;
                        first.album_len = 2;
                        let second = build_bubble(message, &context, 1, 2);
                        items.push(MessageListItem::Album {
                            group_id,
                            bubbles: vec![first, second],
                        });
                        continue;
                    }
                }
                return false;
            }
        }
        let day = message.date.div_euclid(86_400);
        if current_day != Some(day) {
            items.push(MessageListItem::DateSeparator {
                date: day * 86_400,
                label: format_date(message.date),
            });
            current_day = Some(day);
        }
        if let Some(service) = &message.service {
            let text = if message.text.trim().is_empty() {
                service.clone()
            } else {
                message.text.clone()
            };
            items.push(MessageListItem::Service {
                message_id: message.id,
                text,
                date: message.date,
            });
            continue;
        }
        items.push(MessageListItem::Message(Box::new(build_bubble(
            message, &context, 0, 1,
        ))));
    }
    true
}

struct BubbleContext<'a> {
    peers: &'a ChatListState,
    self_peer_id: Option<PeerId>,
    by_id: &'a HashMap<MessageId, &'a Message>,
    media: &'a MediaTracker,
    send_errors: &'a HashMap<LocalMessageId, String>,
}

fn build_bubble(
    message: &Message,
    context: &BubbleContext<'_>,
    album_index: usize,
    album_len: usize,
) -> MessageBubble {
    let sender_id = message.sender_id.unwrap_or(message.peer_id);
    let outbound = message.outbound
        || (context.self_peer_id.is_some() && message.sender_id == context.self_peer_id);
    let sender_peer = if outbound {
        context.self_peer_id.and_then(|id| context.peers.peer(id))
    } else {
        context.peers.peer(sender_id)
    };
    let sender_name = sender_peer
        .map(|peer| peer.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            if outbound {
                "You".to_string()
            } else {
                "Unknown".to_string()
            }
        });
    let header = MessageHeader {
        sender_id: if outbound {
            context.self_peer_id.unwrap_or(sender_id)
        } else {
            sender_id
        },
        sender_name: sender_name.clone(),
        avatar_initials: avatar_initials(&sender_name),
        avatar_color: avatar_color(sender_id),
        avatar_path: sender_peer.and_then(|peer| peer.avatar_ref.clone()),
        time: format_time(message.date),
        edited: message.edit_date.is_some(),
        outbound,
    };
    let reply = message
        .reply_to_message_id
        .and_then(|reply_id| build_reply(reply_id, context.by_id, context.peers));
    let forward = message
        .forward_from
        .as_ref()
        .filter(|from| !from.trim().is_empty())
        .map(|from| ForwardHeader { from: from.clone() });
    let rich_text = rich_text::render(&message.text, &message.entities);
    let media_state = context.media.state_for(message);
    let send_error = message
        .local_id
        .as_ref()
        .and_then(|local_id| context.send_errors.get(local_id))
        .cloned();
    MessageBubble {
        message_id: message.id,
        local_id: message.local_id.clone(),
        peer_id: message.peer_id,
        date: message.date,
        header,
        rich_text,
        media: media_state,
        reply,
        forward,
        send_state: message.send_state,
        send_error,
        reactions: message.reactions.clone(),
        comment_count: message.comments.as_ref().map(|comments| comments.count),
        album_id: message.grouped_id,
        album_index,
        album_len,
    }
}

fn build_reply(
    reply_id: MessageId,
    by_id: &HashMap<MessageId, &Message>,
    peers: &ChatListState,
) -> Option<ReplyHeader> {
    let original = by_id.get(&reply_id)?;
    let sender_id = original.sender_id.unwrap_or(original.peer_id);
    let sender_name: Option<String> = peers
        .peer(sender_id)
        .map(|peer| peer.display_name.clone())
        .or_else(|| original.outbound.then(|| "You".to_string()));
    let preview_source = if original.text.trim().is_empty() {
        original
            .service
            .clone()
            .or_else(|| {
                original
                    .media
                    .as_ref()
                    .map(|media| format!("{:?}", media.kind))
            })
            .unwrap_or_default()
    } else {
        original.text.clone()
    };
    Some(ReplyHeader {
        message_id: reply_id,
        sender_name,
        preview: truncate_chars(&preview_source, 80),
    })
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut result = String::new();
    for ch in text.chars().take(max) {
        result.push(ch);
    }
    result
}

pub fn format_date(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::MessageEntity;
    use tgx_core::model::{Dialog, Media, MediaId, MediaKind, Peer, PeerKind, SendState};

    fn peer(id: i64, name: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::User,
            username: None,
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn media() -> Media {
        Media {
            id: MediaId("m1".into()),
            kind: MediaKind::Photo,
            mime_type: Some("image/jpeg".into()),
            size: Some(100),
            file_name: Some("photo.jpg".into()),
            width: Some(64),
            height: Some(64),
            duration: None,
            downloadable: true,
            waveform: None,
        }
    }

    fn peer_list() -> ChatListState {
        let mut list = ChatListState::new();
        list.apply_dialogs(
            vec![Dialog {
                peer_id: PeerId(10),
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 0,
            }],
            vec![peer(10, "Ada Lovelace"), peer(20, "Grace Hopper")],
        );
        list
    }

    fn message(id: i32, date: i64, text: &str) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(10),
            sender_id: Some(PeerId(20)),
            date,
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn header_footer_variants_cover_sender_avatar_time_edited_reply_forward_outbound() {
        let peers = peer_list();
        let original = message(1, 86_400, "original");
        let mut reply = message(2, 86_400 + 60, "reply");
        reply.reply_to_message_id = Some(MessageId(1));
        reply.edit_date = Some(86_400 + 120);
        reply.forward_from = Some("News Channel".into());
        reply.entities = vec![MessageEntity {
            kind: "bold".into(),
            offset: 0,
            length: 5,
            url: None,
            document_id: None,
        }];
        let mut outbound = message(3, 86_400 + 120, "mine");
        outbound.outbound = true;
        outbound.send_state = SendState::Pending;
        outbound.local_id = Some(LocalMessageId("local-1".into()));
        let media_tracker = MediaTracker::new();
        let errors = HashMap::new();
        let items = build_items(
            &[outbound.clone(), reply.clone(), original],
            &peers,
            Some(PeerId(10)),
            &media_tracker,
            &errors,
        );
        assert!(matches!(items[0], MessageListItem::DateSeparator { .. }));
        let MessageListItem::Message(first) = &items[1] else {
            panic!("expected first message bubble");
        };
        assert_eq!(first.header.sender_name, "Grace Hopper");
        assert_eq!(first.header.avatar_initials, "GH");
        assert_eq!(first.header.avatar_color, avatar_color(PeerId(20)));
        assert_eq!(first.header.time, "00:00");
        assert!(!first.header.edited);
        assert!(!first.header.outbound);

        let MessageListItem::Message(second) = &items[2] else {
            panic!("expected reply bubble");
        };
        assert!(second.header.edited);
        let reply_header = second.reply.as_ref().unwrap();
        assert_eq!(reply_header.message_id, MessageId(1));
        assert_eq!(reply_header.preview, "original");
        assert_eq!(reply_header.sender_name.as_deref(), Some("Grace Hopper"));
        assert_eq!(second.forward.as_ref().unwrap().from, "News Channel");
        assert!(second.rich_text.spans.iter().any(|span| span.style.bold));

        let MessageListItem::Message(third) = &items[3] else {
            panic!("expected outbound bubble");
        };
        assert!(third.header.outbound);
        assert_eq!(third.header.sender_name, "Ada Lovelace");
        assert!(third.is_pending());
    }

    #[test]
    fn date_separators_service_messages_and_albums_group_even_out_of_order() {
        let peers = peer_list();
        let media = media();
        let mut album_a = message(1, 86_400, "");
        album_a.grouped_id = Some(77);
        album_a.media = Some(media.clone());
        let mut album_b = message(2, 86_400 + 1, "");
        album_b.grouped_id = Some(77);
        album_b.media = Some(media);
        let mut service = message(3, 86_400 + 2, "");
        service.service = Some("joined".into());
        let next_day = message(4, 2 * 86_400, "next day");

        let tracker = MediaTracker::new();
        let errors = HashMap::new();
        let items = build_items(
            &[next_day, album_b, service, album_a],
            &peers,
            None,
            &tracker,
            &errors,
        );
        let separators: Vec<&str> = items
            .iter()
            .filter_map(|item| match item {
                MessageListItem::DateSeparator { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(separators, vec!["1970-01-02", "1970-01-03"]);
        assert!(items
            .iter()
            .any(|item| matches!(item, MessageListItem::Service { text, .. } if text == "joined")));
        let album = items
            .iter()
            .find_map(|item| match item {
                MessageListItem::Album { group_id, bubbles } => Some((*group_id, bubbles)),
                _ => None,
            })
            .expect("album group");
        assert_eq!(album.0, 77);
        assert_eq!(album.1.len(), 2);
        assert_eq!(album.1[0].album_index, 0);
        assert_eq!(album.1[0].album_len, 2);
        assert_eq!(album.1[1].album_index, 1);
        assert!(album.1.iter().all(|bubble| bubble.has_media()));
    }

    #[test]
    fn estimated_heights_track_long_text_and_sender_rows() {
        let peers = peer_list();
        let tracker = MediaTracker::new();
        let errors = HashMap::new();
        let short = build_items(&[message(1, 100, "short")], &peers, None, &tracker, &errors);
        let long_text = "long message body ".repeat(80);
        let long = build_items(
            &[message(2, 100, &long_text)],
            &peers,
            None,
            &tracker,
            &errors,
        );
        let short_bubble = short
            .iter()
            .find_map(|item| match item {
                MessageListItem::Message(bubble) => Some(bubble.as_ref()),
                _ => None,
            })
            .unwrap();
        let long_bubble = long
            .iter()
            .find_map(|item| match item {
                MessageListItem::Message(bubble) => Some(bubble.as_ref()),
                _ => None,
            })
            .unwrap();
        assert!(
            estimated_bubble_height(long_bubble, false)
                > estimated_bubble_height(short_bubble, false) * 3.0
        );
        assert!(
            estimated_bubble_height(short_bubble, true)
                > estimated_bubble_height(short_bubble, false)
        );
    }

    #[test]
    fn media_placeholder_and_failed_send_error_render() {
        let peers = peer_list();
        let mut msg = message(1, 100, "photo");
        msg.media = Some(media());
        msg.outbound = true;
        msg.send_state = SendState::Failed;
        msg.local_id = Some(LocalMessageId("local-9".into()));
        let mut tracker = MediaTracker::new();
        tracker.seed(std::slice::from_ref(&msg));
        let mut errors = HashMap::new();
        errors.insert(LocalMessageId("local-9".into()), "offline".into());
        let items = build_items(&[msg], &peers, None, &tracker, &errors);
        let bubble = items
            .iter()
            .find_map(|item| match item {
                MessageListItem::Message(bubble) => Some(bubble),
                _ => None,
            })
            .unwrap();
        assert!(bubble.has_media());
        assert_eq!(
            bubble.media.as_ref().unwrap().status_key(),
            crate::i18n::MessageKey::MainMediaPlaceholder
        );
        assert!(bubble.is_failed());
        assert_eq!(bubble.send_error.as_deref(), Some("offline"));
    }
}
