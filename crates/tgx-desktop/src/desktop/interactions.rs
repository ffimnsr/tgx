//! Desktop click handlers for message entities, external-link confirmation,
//! and reply jump navigation.

use std::time::Instant;

use iced::Task;

use tgx_core::api::Command;
use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::main_state::ChatOpenMode;
use tgx_desktop::message_links::LinkOpenOutcome;
use tgx_desktop::message_list::{LinkTarget, MessageListItem};
use tgx_desktop::platform;

use super::{Desktop, Message};

impl Desktop {
    pub(crate) fn open_link_target(&mut self, target: LinkTarget) -> Task<Message> {
        let now = Instant::now();
        let outcome = match self.app.as_mut() {
            Some(app) => app.activate_link_target(&target, now),
            None => return Task::none(),
        };
        match outcome {
            LinkOpenOutcome::Handled => Task::none(),
            LinkOpenOutcome::ExternalConfirmation => {
                if let Some(app) = self.app.as_mut() {
                    if let Some(url) = app.confirm_external_link() {
                        if platform::open_external_url(&url).is_err() {
                            app.push_toast(MessageKey::SettingsDeepLinkUnsupported, None, now);
                        }
                    }
                }
                Task::none()
            }
            LinkOpenOutcome::Unsupported(key) => {
                if let Some(app) = self.app.as_mut() {
                    app.push_toast(key, None, now);
                }
                Task::none()
            }
            LinkOpenOutcome::OpenChat {
                peer_id,
                message_id,
            } => self.open_chat_at(peer_id, message_id),
            LinkOpenOutcome::ResolveUsername { username } => {
                self.dispatch_command(Command::ResolveUsername { username })
            }
        }
    }

    pub(crate) fn open_url_link(&mut self, url: String) -> Task<Message> {
        self.open_link_target(LinkTarget::Url(url))
    }

    fn open_chat_at(&mut self, peer_id: PeerId, message_id: Option<MessageId>) -> Task<Message> {
        if let Some(app) = self.app.as_ref() {
            if app.main.chat_pane.peer_id == Some(peer_id) {
                return match message_id {
                    Some(message_id) => self.jump_to_message(message_id),
                    None => Task::none(),
                };
            }
        }
        self.open_chat_non_blocking_with_mode(peer_id, message_id, ChatOpenMode::Forward)
    }

    pub(crate) fn chat_back_non_blocking(&mut self) -> Task<Message> {
        let Some(target) = self
            .app
            .as_ref()
            .and_then(|app| app.main.chat_back_target())
        else {
            return Task::none();
        };
        self.open_chat_non_blocking_with_mode(target, None, ChatOpenMode::Back)
    }

    pub(crate) fn jump_to_message(&mut self, message_id: MessageId) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let Some(peer_id) = app.main.chat_pane.peer_id else {
            return Task::none();
        };
        if app.main.request_jump_to_message(peer_id, message_id) {
            self.sync_message_scroll();
            return self.message_scroll_task();
        }
        self.dispatch_command(Command::LoadMessage {
            peer_id,
            message_id,
        })
    }

    /// Apply a pending message-list jump to the desktop's virtualized item
    /// geometry and clear it once the target row is available.
    pub(crate) fn apply_message_jump(&mut self) {
        let Some(target) = self
            .app
            .as_ref()
            .and_then(|app| app.main.chat_pane.jump_target)
        else {
            return;
        };
        let Some(index) = self
            .message_items
            .iter()
            .position(|item| item_contains_message(item, target))
        else {
            return;
        };
        self.message_scroll.scroll_to_index(index);
        let at_bottom = self.message_scroll.is_at_bottom();
        if let Some(app) = self.app.as_mut() {
            app.main.chat_pane.at_bottom = at_bottom;
        }
    }

    pub(crate) fn confirm_external_link(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let Some(url) = app.confirm_external_link() else {
            return Task::none();
        };
        if platform::open_external_url(&url).is_err() {
            app.push_toast(
                MessageKey::SettingsDeepLinkUnsupported,
                None,
                Instant::now(),
            );
        }
        Task::none()
    }

    pub(crate) fn cancel_external_link(&mut self) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            app.cancel_external_link();
        }
        Task::none()
    }
}

fn item_contains_message(item: &MessageListItem, message_id: MessageId) -> bool {
    match item {
        MessageListItem::DateSeparator { .. } => false,
        MessageListItem::Service { message_id: id, .. } => *id == message_id,
        MessageListItem::Message(bubble) => bubble.message_id == message_id,
        MessageListItem::Album { bubbles, .. } => {
            bubbles.iter().any(|bubble| bubble.message_id == message_id)
        }
    }
}
