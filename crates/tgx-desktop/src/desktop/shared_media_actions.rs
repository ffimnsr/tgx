//! Chat-info shared media count/page loading, scroll pagination, grid
//! thumbnail scheduling, and clipboard helpers.

use iced::Task;

use tgx_core::model::SharedMediaFilter;
use tgx_desktop::main_state::InfoPanel;

use super::{Desktop, InfoTab, Message};

pub(super) fn filter_for_info_tab(tab: InfoTab) -> Option<SharedMediaFilter> {
    match tab {
        InfoTab::Media => Some(SharedMediaFilter::Photos),
        InfoTab::Videos => Some(SharedMediaFilter::Videos),
        InfoTab::Files => Some(SharedMediaFilter::Files),
        InfoTab::Links => Some(SharedMediaFilter::Links),
        InfoTab::Overview | InfoTab::Members | InfoTab::Stats => None,
    }
}

impl Desktop {
    /// Load chat-info shared media totals/pages and schedule visible grid
    /// thumbnails while the panel is showing one peer.
    pub(super) fn ensure_shared_media_counts(&mut self) -> Task<Message> {
        let info_tab = self.info_tab;
        let commands = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.main.info_panel != Some(InfoPanel::ChatInfo) {
                return Task::none();
            }
            let Some(peer_id) = app.main.chat_pane.peer_id else {
                return Task::none();
            };
            let mut commands = Vec::new();
            if let Some(command) = app.main.shared_media.load_command(peer_id) {
                commands.push(command);
            }
            if let Some(filter) = filter_for_info_tab(info_tab) {
                if let Some(command) = app.main.shared_media.pages.ensure_loaded(peer_id, filter) {
                    commands.push(command);
                }
            }
            commands
        };
        let mut tasks: Vec<Task<Message>> = commands
            .into_iter()
            .map(|command| self.dispatch_command(command))
            .collect();
        tasks.push(self.media_thumbnail_task());
        Task::batch(tasks)
    }

    pub(super) fn handle_shared_media_ui_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SelectInfoTab(tab) => self.select_info_tab(tab),
            Message::InfoPanelScrolled {
                offset_y,
                viewport_height,
                content_height,
            } => self.handle_info_panel_scrolled(offset_y, viewport_height, content_height),
            _ => Task::none(),
        }
    }

    fn select_info_tab(&mut self, tab: InfoTab) -> Task<Message> {
        let previous_tab = self.info_tab;
        self.info_tab = tab;
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            let Some(peer_id) = app.main.chat_pane.peer_id else {
                return Task::none();
            };
            super::community_actions::load_info_tab_command(app, peer_id, tab)
        };
        let mut tasks = Vec::new();
        if let Some(command) = command {
            tasks.push(self.dispatch_command(command));
        }
        if filter_for_info_tab(tab).is_some() && previous_tab != tab {
            tasks.push(super::views_info::scroll_to_top());
        }
        tasks.push(self.media_thumbnail_task());
        Task::batch(tasks)
    }

    fn handle_info_panel_scrolled(
        &mut self,
        offset_y: f32,
        viewport_height: f32,
        content_height: f32,
    ) -> Task<Message> {
        let info_tab = self.info_tab;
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
            let Some(filter) = filter_for_info_tab(info_tab) else {
                return Task::none();
            };
            app.main.shared_media.pages.update_scroll(
                peer_id,
                filter,
                offset_y,
                viewport_height,
                content_height,
            )
        };
        let mut tasks = vec![self.media_thumbnail_task()];
        if let Some(command) = command {
            tasks.push(self.dispatch_command(command));
        }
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
