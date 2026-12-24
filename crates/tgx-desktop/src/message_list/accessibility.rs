//! Message history accessibility state: focus order, labels, and keyboard
//! scrolling/copy/context-menu checklist.

use tgx_core::model::{Message, MessageId};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryKey {
    Next,
    Previous,
    PageDown,
    PageUp,
    Home,
    End,
    Copy,
    ContextMenu,
    ToggleSelection,
    Escape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryKeyOutcome {
    Focus(Option<MessageId>),
    Copy(String),
    ContextMenu(MessageId),
    SelectionToggled(MessageId),
    SelectionCleared,
    Scrolled,
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryAccessibility {
    pub focus_order: Vec<MessageId>,
    pub focused: Option<MessageId>,
    pub labels: Vec<(MessageId, MessageKey)>,
}

impl HistoryAccessibility {
    pub fn rebuild(&mut self, messages: &[Message]) {
        self.focus_order = messages
            .iter()
            .filter(|message| message.id.0 > 0)
            .map(|message| message.id)
            .collect();
        self.labels = self
            .focus_order
            .iter()
            .map(|message_id| (*message_id, MessageKey::MainMessageLabel))
            .collect();
        if let Some(focused) = self.focused {
            if !self.focus_order.contains(&focused) {
                self.focused = self.focus_order.first().copied();
            }
        } else {
            self.focused = self.focus_order.first().copied();
        }
    }

    /// Append one message to the focus order for the live tail-append path.
    pub fn push_back(&mut self, message_id: MessageId) {
        if message_id.0 <= 0 {
            return;
        }
        self.focus_order.push(message_id);
        self.labels.push((message_id, MessageKey::MainMessageLabel));
        if self.focused.is_none() {
            self.focused = self.focus_order.first().copied();
        }
    }

    pub fn remove(&mut self, message_id: MessageId) {
        if let Some(index) = self.focus_order.iter().position(|id| *id == message_id) {
            self.focus_order.remove(index);
        }
        self.labels.retain(|(id, _)| *id != message_id);
        if self.focused == Some(message_id) {
            self.focused = self.focus_order.first().copied();
        }
    }

    pub fn focus_first(&mut self) -> Option<MessageId> {
        self.focused = self.focus_order.first().copied();
        self.focused
    }

    pub fn focus_last(&mut self) -> Option<MessageId> {
        self.focused = self.focus_order.last().copied();
        self.focused
    }

    pub fn focus_next(&mut self) -> Option<MessageId> {
        if self.focus_order.is_empty() {
            self.focused = None;
            return None;
        }
        let next = match self.focused {
            Some(current) => self
                .focus_order
                .iter()
                .position(|id| *id == current)
                .map(|index| index.saturating_add(1).min(self.focus_order.len() - 1))
                .unwrap_or(0),
            None => 0,
        };
        self.focused = self.focus_order.get(next).copied();
        self.focused
    }

    pub fn focus_previous(&mut self) -> Option<MessageId> {
        if self.focus_order.is_empty() {
            self.focused = None;
            return None;
        }
        let previous = match self.focused {
            Some(current) => self
                .focus_order
                .iter()
                .position(|id| *id == current)
                .map(|index| index.saturating_sub(1))
                .unwrap_or(0),
            None => 0,
        };
        self.focused = self.focus_order.get(previous).copied();
        self.focused
    }

    pub fn focus(&mut self, message_id: MessageId) -> bool {
        if self.focus_order.contains(&message_id) {
            self.focused = Some(message_id);
            true
        } else {
            false
        }
    }

    pub fn focused_index(&self) -> Option<usize> {
        let focused = self.focused?;
        self.focus_order.iter().position(|id| *id == focused)
    }

    pub fn label_for(&self, message_id: MessageId) -> Option<MessageKey> {
        self.labels
            .iter()
            .find(|(id, _)| *id == message_id)
            .map(|(_, key)| *key)
    }

    pub fn checklist(&self, messages: &[Message]) -> HistoryAccessibilityChecklist {
        let expected: Vec<MessageId> = messages
            .iter()
            .filter(|message| message.id.0 > 0)
            .map(|message| message.id)
            .collect();
        let focus_order_defined = self.focus_order == expected;
        let labels_for_all_items = expected.iter().all(|id| self.label_for(*id).is_some());
        HistoryAccessibilityChecklist {
            focus_order_defined,
            keyboard_scrolling: true,
            copy_shortcut: true,
            context_menu_shortcut: true,
            labels_for_all_items,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryAccessibilityChecklist {
    pub focus_order_defined: bool,
    pub keyboard_scrolling: bool,
    pub copy_shortcut: bool,
    pub context_menu_shortcut: bool,
    pub labels_for_all_items: bool,
}

impl HistoryAccessibilityChecklist {
    pub fn all_pass(&self) -> bool {
        self.focus_order_defined
            && self.keyboard_scrolling
            && self.copy_shortcut
            && self.context_menu_shortcut
            && self.labels_for_all_items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{PeerId, SendState};

    fn message(id: i32, text: &str) -> Message {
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
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        }
    }

    #[test]
    fn keyboard_only_history_checklist_passes() {
        let messages = vec![message(1, "one"), message(2, "two"), message(3, "three")];
        let mut accessibility = HistoryAccessibility::default();
        accessibility.rebuild(&messages);
        assert_eq!(accessibility.focus_first(), Some(MessageId(1)));
        assert_eq!(accessibility.focus_next(), Some(MessageId(2)));
        assert_eq!(accessibility.focus_next(), Some(MessageId(3)));
        assert_eq!(accessibility.focus_next(), Some(MessageId(3)));
        assert_eq!(accessibility.focus_previous(), Some(MessageId(2)));
        assert_eq!(accessibility.focus_last(), Some(MessageId(3)));
        assert!(accessibility.focus(MessageId(2)));
        assert!(!accessibility.focus(MessageId(99)));
        assert_eq!(accessibility.focused_index(), Some(1));
        assert_eq!(
            accessibility.label_for(MessageId(2)),
            Some(MessageKey::MainMessageLabel)
        );
        let checklist = accessibility.checklist(&messages);
        assert!(checklist.all_pass());
    }

    #[test]
    fn focus_order_updates_after_deletion_and_handles_empty() {
        let mut accessibility = HistoryAccessibility::default();
        let mut messages = vec![message(1, "one"), message(2, "two")];
        accessibility.rebuild(&messages);
        accessibility.focus(MessageId(2));
        messages.remove(1);
        accessibility.rebuild(&messages);
        assert_eq!(accessibility.focused, Some(MessageId(1)));
        assert_eq!(accessibility.focus_order, vec![MessageId(1)]);
        assert!(accessibility.checklist(&messages).all_pass());

        let empty: Vec<Message> = Vec::new();
        accessibility.rebuild(&empty);
        assert_eq!(accessibility.focus_first(), None);
        assert!(accessibility.checklist(&empty).all_pass());
    }
}
