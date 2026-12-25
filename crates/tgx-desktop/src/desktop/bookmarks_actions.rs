//! Desktop bookmark actions: context-menu toggle, manager open/close,
//! jump-to-message, delete/clear, export, and toast feedback.

use std::path::Path;
use std::time::Instant;

use iced::Task;

use tgx_core::model::MessageId;
use tgx_core::session::unix_timestamp;
use tgx_desktop::bookmarks::BookmarkNotice;
use tgx_desktop::main_state::ChatOpenMode;
use tgx_desktop::platform;

use super::{Desktop, Message};

impl Desktop {
    pub(super) fn handle_bookmark_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleBookmark(message_id) => self.toggle_bookmark(message_id),
            Message::OpenBookmarks => {
                if let Some(app) = self.app.as_mut() {
                    app.main.close_menu();
                    app.main.chat_pane.close_context_menu();
                    app.main.header.close_menu();
                    app.main.downloads.open = false;
                    app.main.downloads.location_editor = None;
                    app.bookmarks.open = true;
                    app.bookmarks.notice = None;
                }
                Task::none()
            }
            Message::CloseBookmarks => {
                if let Some(app) = self.app.as_mut() {
                    app.bookmarks.open = false;
                    app.bookmarks.notice = None;
                }
                Task::none()
            }
            Message::OpenBookmark(peer_id, message_id) => {
                if let Some(app) = self.app.as_mut() {
                    app.bookmarks.open = false;
                    app.bookmarks.notice = None;
                    app.main.chat_pane.close_context_menu();
                }
                self.open_chat_non_blocking_with_mode(
                    peer_id,
                    Some(message_id),
                    ChatOpenMode::Forward,
                )
            }
            Message::RemoveBookmark(peer_id, message_id) => {
                if let Some(app) = self.app.as_mut() {
                    let account = app.bookmark_account_key();
                    match app.bookmarks.remove(&account, peer_id, message_id) {
                        Ok(true) => {
                            let _ = app.push_text_toast("Bookmark removed", None, Instant::now());
                        }
                        Ok(false) => {}
                        Err(error) => {
                            let _ = app.push_text_toast(
                                format!("Could not remove bookmark: {error}"),
                                None,
                                Instant::now(),
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::ClearBookmarks => {
                if let Some(app) = self.app.as_mut() {
                    let account = app.bookmark_account_key();
                    match app.bookmarks.clear_account(&account) {
                        Ok(0) => {}
                        Ok(_) => {
                            let _ = app.push_text_toast("Bookmarks cleared", None, Instant::now());
                        }
                        Err(error) => {
                            let _ = app.push_text_toast(
                                format!("Could not clear bookmarks: {error}"),
                                None,
                                Instant::now(),
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::ExportBookmarks(format) => self.export_bookmarks(format),
            Message::DismissBookmarkNotice => {
                if let Some(app) = self.app.as_mut() {
                    app.bookmarks.notice = None;
                }
                Task::none()
            }
            Message::BookmarkOpenExportFolder => self.open_bookmark_export_folder(),
            _ => Task::none(),
        }
    }

    fn toggle_bookmark(&mut self, message_id: MessageId) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        app.main.chat_pane.close_context_menu();
        let Some(peer_id) = app.main.chat_pane.peer_id else {
            return Task::none();
        };
        let Some(message) = app.main.chat_pane.message(message_id).cloned() else {
            app.push_text_toast("Message not found", None, Instant::now());
            return Task::none();
        };
        if message.peer_id != peer_id || message.id.0 <= 0 || message.service.is_some() {
            app.push_text_toast("Message can't be bookmarked", None, Instant::now());
            return Task::none();
        }
        let saved_at = unix_timestamp() as i64;
        match app.toggle_message_bookmark(&message, saved_at) {
            Ok(true) => {
                let _ = app.push_text_toast("Bookmark added", None, Instant::now());
            }
            Ok(false) => {
                let _ = app.push_text_toast("Bookmark removed", None, Instant::now());
            }
            Err(error) => {
                let _ = app.push_text_toast(
                    format!("Could not update bookmark: {error}"),
                    None,
                    Instant::now(),
                );
            }
        }
        Task::none()
    }

    fn export_bookmarks(
        &mut self,
        format: tgx_desktop::bookmarks::BookmarkExportFormat,
    ) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let account = app.bookmark_account_key();
        let directory = super::downloads_actions::effective_download_dir(app);
        let now = unix_timestamp() as i64;
        match app.bookmarks.export(format, &account, &directory, now) {
            Ok(path) => {
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("bookmarks")
                    .to_string();
                app.bookmarks.last_export_path = Some(path);
                app.bookmarks.notice = Some(BookmarkNotice {
                    text: format!("Exported {file_name} to {}", directory.display()),
                    is_error: false,
                });
                app.push_text_toast("Bookmarks exported", None, Instant::now());
            }
            Err(error) => {
                let text = format!("Export failed: {error}");
                app.bookmarks.notice = Some(BookmarkNotice {
                    text: text.clone(),
                    is_error: true,
                });
                app.push_text_toast(text, None, Instant::now());
            }
        }
        Task::none()
    }

    fn open_bookmark_export_folder(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let export_dir = app
            .bookmarks
            .last_export_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf);
        let directory =
            export_dir.unwrap_or_else(|| super::downloads_actions::effective_download_dir(app));
        if platform::open_local_path(&directory).is_err() {
            app.push_text_toast(
                format!("Could not open {}", directory.display()),
                None,
                Instant::now(),
            );
        }
        Task::none()
    }

    #[cfg(test)]
    pub(super) fn bookmark_test_entry_count(&self) -> usize {
        self.app
            .as_ref()
            .map(|app| app.bookmarks.entries.len())
            .unwrap_or(0)
    }

    #[cfg(test)]
    pub(super) fn bookmark_toast_texts(&self) -> Vec<String> {
        self.app
            .as_ref()
            .map(|app| {
                app.toasts
                    .toasts()
                    .filter_map(|toast| match &toast.message {
                        tgx_desktop::toast::ToastMessage::Text(text) => Some(text.clone()),
                        tgx_desktop::toast::ToastMessage::Key(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::download_tests::test_desktop;
    use tgx_core::model::{Media, MediaId, MediaKind, Message as CoreMessage, PeerId, SendState};
    use tgx_desktop::bookmarks::BookmarkExportFormat;

    fn text_message(peer_id: PeerId, message_id: MessageId, text: &str) -> CoreMessage {
        CoreMessage {
            id: message_id,
            peer_id,
            sender_id: Some(peer_id),
            date: 1_700_000_000,
            edit_date: None,
            text: text.into(),
            entities: Vec::new(),
            media: Some(Media {
                id: MediaId("m:1".into()),
                kind: MediaKind::Document,
                mime_type: Some("text/plain".into()),
                size: Some(12),
                file_name: Some("note.txt".into()),
                width: None,
                height: None,
                duration: None,
                downloadable: true,
                waveform: None,
            }),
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
    fn bookmark_toggle_manager_export_and_remove_flow() {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerId(77);
        let message_id = MessageId(55);
        let mut desktop = test_desktop(&dir, peer, text_message(peer, message_id, "saved text"));
        assert_eq!(desktop.bookmark_test_entry_count(), 0);

        let _ = desktop.update(Message::OpenMessageContextMenu(message_id));
        assert!(desktop.app().unwrap().main.chat_pane.context_menu.is_some());
        let _ = desktop.update(Message::ToggleBookmark(message_id));
        let app = desktop.app().unwrap();
        assert_eq!(desktop.bookmark_test_entry_count(), 1);
        assert!(app.is_message_bookmarked(peer, message_id));
        assert!(app.main.chat_pane.context_menu.is_none());
        assert!(app.bookmarks.path.exists());
        assert!(desktop
            .bookmark_toast_texts()
            .iter()
            .any(|text| text == "Bookmark added"));

        let _ = desktop.update(Message::OpenBookmarks);
        assert!(desktop.app().unwrap().bookmarks.open);
        let _ = desktop.update(Message::ExportBookmarks(BookmarkExportFormat::Json));
        let app = desktop.app().unwrap();
        let exported = app.bookmarks.last_export_path.clone().expect("export path");
        assert!(exported.exists());
        assert!(exported.starts_with(dir.path().join("downloads")));
        assert!(app.bookmarks.notice.is_some());

        let _ = desktop.update(Message::EscapePressed);
        assert!(!desktop.app().unwrap().bookmarks.open);

        let _ = desktop.update(Message::RemoveBookmark(peer, message_id));
        assert_eq!(desktop.bookmark_test_entry_count(), 0);
        assert!(!desktop
            .app()
            .unwrap()
            .is_message_bookmarked(peer, message_id));
        let reloaded = tgx_desktop::bookmarks::BookmarkState::load(
            dir.path().join(tgx_desktop::bookmarks::BOOKMARK_FILE_NAME),
        );
        assert!(reloaded.entries.is_empty());
    }

    #[test]
    fn open_bookmark_returns_to_chat_and_clear_removes_all() {
        let dir = tempfile::tempdir().unwrap();
        let peer = PeerId(77);
        let message_id = MessageId(55);
        let mut desktop = test_desktop(&dir, peer, text_message(peer, message_id, "saved text"));
        let _ = desktop.update(Message::OpenBookmarks);
        let _ = desktop.update(Message::ToggleBookmark(message_id));
        assert!(desktop.app().unwrap().bookmarks.open);

        let _ = desktop.update(Message::OpenBookmark(peer, message_id));
        let app = desktop.app().unwrap();
        assert!(!app.bookmarks.open);
        assert_eq!(app.main.chat_pane.peer_id, Some(peer));
        assert_eq!(app.main.chat_pane.jump_target, Some(message_id));

        let _ = desktop.update(Message::OpenBookmarks);
        let _ = desktop.update(Message::ClearBookmarks);
        assert_eq!(desktop.bookmark_test_entry_count(), 0);
        assert!(desktop
            .bookmark_toast_texts()
            .iter()
            .any(|text| text == "Bookmarks cleared"));
    }
}
