//! Sync actions for the forward-target picker modal.

use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::Task;

use tgx_core::api::Command;
use tgx_core::model::MessageId;
use tgx_desktop::forward_picker::ForwardPickerState;

use super::{views_context_menu, Desktop, Message};

pub(super) fn is_forward_picker_message(message: &Message) -> bool {
    matches!(
        message,
        Message::ForwardSelectedMessages
            | Message::ConfirmForwardTo(_)
            | Message::CancelForwardPicker
            | Message::ForwardPickerQuery(_)
            | Message::ForwardPickerScrolled(_)
    )
}

impl Desktop {
    pub(super) fn open_forward_picker(&mut self, message_ids: Vec<MessageId>) {
        if !message_ids.is_empty() {
            self.forward_picker = Some(ForwardPickerState::new(message_ids));
        }
    }

    pub(super) fn handle_forward_picker_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ForwardSelectedMessages => {
                let Some(app) = self.app.as_ref() else {
                    return Task::none();
                };
                let ids = app.main.chat_pane.selection.selected_ids();
                self.open_forward_picker(ids);
                Task::none()
            }
            Message::ConfirmForwardTo(to_peer) => {
                let ids = self
                    .forward_picker
                    .take()
                    .map(ForwardPickerState::into_message_ids)
                    .unwrap_or_default();
                let Some(app) = self.app.as_mut() else {
                    return Task::none();
                };
                app.main.chat_pane.selection.exit();
                if ids.is_empty() {
                    return Task::none();
                }
                let Some(from_peer) = app.main.chat_pane.peer_id else {
                    return Task::none();
                };
                self.dispatch_command(Command::ForwardMessages {
                    from_peer,
                    to_peer,
                    message_ids: ids,
                })
            }
            Message::CancelForwardPicker => {
                self.forward_picker = None;
                Task::none()
            }
            Message::ForwardPickerQuery(query) => {
                let Some(picker) = self.forward_picker.as_mut() else {
                    return Task::none();
                };
                if !picker.set_query(query) {
                    return Task::none();
                }
                scroll_to::<Message>(
                    views_context_menu::forward_picker_scroll_id(),
                    AbsoluteOffset {
                        x: None,
                        y: Some(0.0),
                    },
                )
            }
            Message::ForwardPickerScrolled(offset) => {
                if let Some(picker) = self.forward_picker.as_mut() {
                    picker.set_scroll_offset(offset);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }
}
