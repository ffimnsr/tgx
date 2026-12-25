//! Inline selectable message-text state: persistent per-message
//! `text_editor::Content` values and read-only action routing.

use std::collections::HashMap;

use iced::widget::text_editor;
use tgx_core::model::{MediaKind, MessageId, PeerId};
use tgx_desktop::message_list::{MessageBubble, MessageListItem};

use super::Desktop;

impl Desktop {
    pub(crate) fn selectable_text_content(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Option<&text_editor::Content> {
        self.selectable_text.get(&(peer_id, message_id))
    }

    pub(crate) fn perform_selectable_text_action(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        action: text_editor::Action,
    ) {
        if action.is_edit() {
            return;
        }
        if let Some(content) = self.selectable_text.get_mut(&(peer_id, message_id)) {
            content.perform(action);
        }
    }

    pub(super) fn sync_selectable_text(&mut self) {
        let mut wanted: HashMap<(PeerId, MessageId), String> = HashMap::new();
        collect_bubbles(&self.message_items, &mut wanted);
        collect_bubbles(&self.comment_items, &mut wanted);

        self.selectable_text
            .retain(|key, _| wanted.contains_key(key));

        for (key, text) in wanted {
            let stale = self
                .selectable_text
                .get(&key)
                .is_none_or(|content| content.text() != text);
            if stale {
                self.selectable_text
                    .insert(key, text_editor::Content::with_text(&text));
            }
        }
    }
}

fn collect_bubbles(items: &[MessageListItem], out: &mut HashMap<(PeerId, MessageId), String>) {
    for item in items {
        match item {
            MessageListItem::Message(bubble) => {
                if let Some(text) = selectable_bubble_text(bubble) {
                    out.insert((bubble.peer_id, bubble.message_id), text);
                }
            }
            MessageListItem::Album { bubbles, .. } => {
                for bubble in bubbles {
                    if let Some(text) = selectable_bubble_text(bubble) {
                        out.insert((bubble.peer_id, bubble.message_id), text);
                    }
                }
            }
            MessageListItem::DateSeparator { .. } | MessageListItem::Service { .. } => {}
        }
    }
}

fn selectable_bubble_text(bubble: &MessageBubble) -> Option<String> {
    if bubble
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Sticker)
    {
        return None;
    }
    if bubble.rich_text.is_empty() {
        return None;
    }
    let text = match bubble.rich_text.single_plain_text() {
        Some(text) if !text.is_empty() => text.to_string(),
        Some(_) => return None,
        None => bubble.rich_text.plain_text(),
    };
    (!text.trim().is_empty()).then_some(text)
}
