//! Chat-list row context menu actions and detached-window entry points
//! (TD-412).

use std::time::Instant;

use iced::Task;

use tgx_core::model::{FolderId, PeerId};
use tgx_desktop::chat_list::{ChatContextAction, ContextActionOutcome};

use super::{Desktop, Message};

impl Desktop {
    pub(crate) fn open_chat_list_menu(
        &mut self,
        peer_id: PeerId,
        anchor: Option<(i32, i32)>,
    ) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        app.main.header.close_menu();
        app.main.chat_pane.close_context_menu();
        app.main.open_chat_list_menu(peer_id, anchor);
        Task::none()
    }

    pub(crate) fn close_chat_list_menu(&mut self) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            app.main.close_chat_list_menu();
        }
        Task::none()
    }

    pub(crate) fn toggle_chat_list_folder_submenu(&mut self) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            app.main.toggle_chat_list_folder_submenu();
        }
        Task::none()
    }

    pub(crate) fn toggle_chat_list_folder(
        &mut self,
        peer_id: PeerId,
        folder_id: FolderId,
    ) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.main.close_chat_list_menu();
            app.main
                .chat_list
                .toggle_folder_peer_command(peer_id, folder_id)
        };
        match command {
            Some(command) => self.dispatch_command(command),
            None => Task::none(),
        }
    }

    pub(crate) fn run_chat_context_action(
        &mut self,
        peer_id: PeerId,
        action: ChatContextAction,
    ) -> Task<Message> {
        let outcome = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.main.close_chat_list_menu();
            app.main.context_action(peer_id, action)
        };
        match outcome {
            ContextActionOutcome::Command(command) => self.dispatch_command(command),
            ContextActionOutcome::Deferred { message, .. }
            | ContextActionOutcome::Error { message } => {
                if let Some(app) = self.app.as_mut() {
                    app.push_toast(message, None, Instant::now());
                }
                Task::none()
            }
        }
    }
}
