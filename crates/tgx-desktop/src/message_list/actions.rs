//! Message selection mode, context menu items, and copy helpers.

use std::collections::HashSet;

use tgx_core::model::{MediaKind, Message, MessageId};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageContextAction {
    Copy,
    Reply,
    Edit,
    Forward,
    Delete,
    Download,
    Select,
}

impl MessageContextAction {
    pub const ALL: &'static [MessageContextAction] = &[
        Self::Copy,
        Self::Reply,
        Self::Edit,
        Self::Forward,
        Self::Delete,
        Self::Download,
        Self::Select,
    ];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Copy => MessageKey::MainActionCopy,
            Self::Reply => MessageKey::MainActionReply,
            Self::Edit => MessageKey::MainActionEdit,
            Self::Forward => MessageKey::MainActionForward,
            Self::Delete => MessageKey::MainActionDelete,
            Self::Download => MessageKey::MainActionDownload,
            Self::Select => MessageKey::MainActionSelect,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMenuItem {
    pub action: MessageContextAction,
    pub enabled: bool,
    pub label_key: MessageKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageContextMenu {
    pub message_id: MessageId,
    pub items: Vec<ContextMenuItem>,
    pub anchor: Option<(i32, i32)>,
}

impl MessageContextMenu {
    pub fn enabled_actions(&self) -> Vec<MessageContextAction> {
        self.items
            .iter()
            .filter(|item| item.enabled)
            .map(|item| item.action)
            .collect()
    }
}

/// Build the in-scope message context menu. Unsupported actions are omitted;
/// actions that are not valid for this message are present but disabled.
pub fn context_menu(message: &Message) -> MessageContextMenu {
    let service = message.service.is_some();
    let has_id = message.id.0 > 0;
    let has_text = !message.text.trim().is_empty();
    let can_edit = message.outbound && has_id && !service && has_text;
    let can_download = message
        .media
        .as_ref()
        .is_some_and(|media| media.downloadable && media.kind != MediaKind::Link);
    let items = vec![
        menu_item(MessageContextAction::Copy, has_text),
        menu_item(MessageContextAction::Reply, has_id && !service),
        menu_item(MessageContextAction::Edit, can_edit),
        menu_item(MessageContextAction::Forward, has_id && !service),
        menu_item(MessageContextAction::Delete, has_id),
        menu_item(MessageContextAction::Download, can_download),
        menu_item(MessageContextAction::Select, has_id),
    ];
    MessageContextMenu {
        message_id: message.id,
        items,
        anchor: None,
    }
}

fn menu_item(action: MessageContextAction, enabled: bool) -> ContextMenuItem {
    ContextMenuItem {
        action,
        enabled,
        label_key: action.label_key(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionState {
    pub active: bool,
    selected: HashSet<MessageId>,
    pub anchor: Option<MessageId>,
}

impl SelectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enter(&mut self, message_id: MessageId) {
        self.active = true;
        self.anchor = Some(message_id);
        self.selected.insert(message_id);
    }

    pub fn exit(&mut self) {
        self.active = false;
        self.selected.clear();
        self.anchor = None;
    }

    pub fn toggle(&mut self, message_id: MessageId) {
        if !self.selected.remove(&message_id) {
            self.selected.insert(message_id);
        }
        self.anchor = Some(message_id);
        self.active = !self.selected.is_empty();
    }

    pub fn select(&mut self, message_id: MessageId) {
        self.selected.insert(message_id);
        self.active = true;
    }

    pub fn toggle_if_selected(&mut self, message_id: MessageId) {
        if self.selected.remove(&message_id) {
            self.active = !self.selected.is_empty();
            if !self.active {
                self.anchor = None;
            }
        }
    }

    pub fn is_selected(&self, message_id: MessageId) -> bool {
        self.selected.contains(&message_id)
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_ids(&self) -> Vec<MessageId> {
        let mut ids: Vec<MessageId> = self.selected.iter().copied().collect();
        ids.sort();
        ids
    }

    pub fn copy_selected_text(&self, messages: &[Message]) -> String {
        copy_messages(
            messages
                .iter()
                .filter(|message| self.selected.contains(&message.id)),
        )
    }

    pub fn selected_messages(&self, messages: &[Message]) -> Vec<Message> {
        messages
            .iter()
            .filter(|message| self.selected.contains(&message.id))
            .cloned()
            .collect()
    }
}

pub fn copy_text(message: &Message) -> String {
    message.text.clone()
}

pub fn copy_messages<'a>(messages: impl Iterator<Item = &'a Message>) -> String {
    let mut parts = Vec::new();
    for message in messages {
        if !message.text.is_empty() {
            parts.push(message.text.as_str());
        }
    }
    parts.join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDelete {
    pub peer_id: tgx_core::model::PeerId,
    pub message_ids: Vec<MessageId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{PeerId, SendState};

    fn message(id: i32, text: &str, outbound: bool) -> Message {
        Message {
            id: MessageId(id),
            peer_id: PeerId(10),
            sender_id: None,
            date: i64::from(id),
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn context_menu_enables_in_scope_actions_and_disables_invalid_ones() {
        let outbound = message(5, "hello", true);
        let menu = context_menu(&outbound);
        assert_eq!(
            menu.enabled_actions(),
            vec![
                MessageContextAction::Copy,
                MessageContextAction::Reply,
                MessageContextAction::Edit,
                MessageContextAction::Forward,
                MessageContextAction::Delete,
                MessageContextAction::Select,
            ]
        );
        let inbound = message(6, "hi", false);
        let menu = context_menu(&inbound);
        assert!(!menu.enabled_actions().contains(&MessageContextAction::Edit));
        assert!(!menu
            .enabled_actions()
            .contains(&MessageContextAction::Download));

        let mut service = message(7, "", false);
        service.service = Some("joined".into());
        let menu = context_menu(&service);
        assert!(!menu
            .enabled_actions()
            .contains(&MessageContextAction::Reply));
        assert!(!menu.enabled_actions().contains(&MessageContextAction::Copy));
    }

    #[test]
    fn selection_copy_joins_text_in_message_order() {
        let messages = vec![
            message(1, "one", false),
            message(2, "two", false),
            message(3, "three", false),
        ];
        let mut selection = SelectionState::new();
        selection.enter(MessageId(3));
        selection.toggle(MessageId(1));
        assert!(selection.active);
        assert_eq!(selection.selected_count(), 2);
        assert_eq!(selection.copy_selected_text(&messages), "one\nthree");
        assert_eq!(selection.selected_ids(), vec![MessageId(1), MessageId(3)]);
        selection.toggle(MessageId(1));
        selection.toggle(MessageId(3));
        assert!(!selection.active);
        selection.exit();
        assert_eq!(selection.selected_count(), 0);
        assert_eq!(copy_text(&messages[0]), "one");
    }
}
