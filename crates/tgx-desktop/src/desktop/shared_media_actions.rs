//! Chat-info shared media count loading, grid thumbnail scheduling, and
//! clipboard helpers.

use iced::Task;

use tgx_desktop::main_state::InfoPanel;

use super::{Desktop, Message};

impl Desktop {
    /// Load chat-info shared media totals and schedule visible grid thumbnails
    /// while the panel is showing one peer.
    pub(super) fn ensure_shared_media_counts(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.main.info_panel != Some(InfoPanel::ChatInfo) {
                return Task::none();
            }
            let Some(peer_id) = app.main.chat_pane.peer_id else {
                return Task::none();
            };
            app.main.shared_media.load_command(peer_id)
        };
        let mut tasks = Vec::new();
        if let Some(command) = command {
            tasks.push(self.dispatch_command(command));
        }
        tasks.push(self.media_thumbnail_task());
        Task::batch(tasks)
    }

    /// Copy user-supplied text to both the platform adapter and clipboard.
    pub(super) fn copy_text_task(&mut self, text: String) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        if text.is_empty() {
            return Task::none();
        }
        app.copy_text(text.clone());
        iced::clipboard::write(text)
    }
}
