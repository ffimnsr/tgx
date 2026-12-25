//! Desktop local-folder actions: manager modal lifecycle, folder CRUD,
//! username resolution, entry management, rail selection, and context-menu
//! add/remove toggles.

use std::time::Instant;

use iced::Task;

use tgx_core::api::Command;
use tgx_core::model::{FolderId, Peer, PeerId};
use tgx_core::session::unix_timestamp;
use tgx_desktop::local_folders::{
    parse_local_folder_add_target, LocalFolderAddTarget, LocalFolderId, LocalFolderNotice,
    PendingLocalFolderAdd,
};
use tgx_desktop::main_shell::ACTIVE_FOLDER_SETTING;
use tgx_desktop::main_state::ChatOpenMode;
use tgx_desktop::App;
use tgx_store::actor::StoreHandle;

use super::{views_chat_list, Desktop, Message};

impl Desktop {
    pub(super) fn handle_local_folders_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenLocalFolders => self.open_local_folders(),
            Message::CloseLocalFolders => {
                if let Some(app) = self.app.as_mut() {
                    close_manager(app);
                }
                Task::none()
            }
            Message::ChooseLocalFolder(folder_id) => {
                self.choose_local_folder_non_blocking(folder_id)
            }
            Message::LocalFolderNameInput(value) => {
                if let Some(app) = self.app.as_mut() {
                    app.local_folders.name_input = value;
                }
                Task::none()
            }
            Message::LocalFolderCreate => {
                self.create_local_folder();
                Task::none()
            }
            Message::LocalFolderSelect(folder_id) => {
                if let Some(app) = self.app.as_mut() {
                    let account = app.bookmark_account_key();
                    if app.local_folders.select(&account, folder_id) {
                        app.local_folders.add_input.clear();
                        app.local_folders.pending_add = None;
                    }
                }
                Task::none()
            }
            Message::LocalFolderRenameInput(value) => {
                if let Some(app) = self.app.as_mut() {
                    app.local_folders.rename_input = value;
                }
                Task::none()
            }
            Message::LocalFolderRename(folder_id) => {
                self.rename_local_folder(folder_id);
                Task::none()
            }
            Message::LocalFolderDelete(folder_id) => self.delete_local_folder(folder_id),
            Message::LocalFolderAddInput(value) => {
                if let Some(app) = self.app.as_mut() {
                    app.local_folders.add_input = value;
                }
                Task::none()
            }
            Message::LocalFolderAddSubmit => self.submit_local_folder_add(),
            Message::LocalFolderRemovePeer(folder_id, peer_id) => {
                self.remove_local_folder_peer(folder_id, peer_id);
                Task::none()
            }
            Message::LocalFolderOpenEntry(peer_id) => self.open_local_folder_entry(peer_id),
            Message::ToggleChatListLocalFolder(peer_id, folder_id) => {
                self.toggle_chat_list_local_folder(peer_id, folder_id);
                Task::none()
            }
            Message::DismissLocalFolderNotice => {
                if let Some(app) = self.app.as_mut() {
                    app.local_folders.notice = None;
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn open_local_folders(&mut self) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            app.main.close_menu();
            app.main.close_chat_list_menu();
            app.main.chat_pane.close_context_menu();
            app.main.header.close_menu();
            app.main.downloads.open = false;
            app.main.downloads.location_editor = None;
            app.bookmarks.open = false;
            app.bookmarks.notice = None;
            app.local_folders.open = true;
            let account = app.bookmark_account_key();
            app.local_folders.prepare_open(&account);
            app.sync_local_folders_to_chat_list();
        }
        Task::none()
    }

    fn choose_local_folder_non_blocking(&mut self, folder_id: LocalFolderId) -> Task<Message> {
        let (changed, store) = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.sync_local_folders_to_chat_list();
            let account = app.bookmark_account_key();
            if app.local_folders.folder(&account, folder_id).is_none() {
                app.push_text_toast("Local folder not found", None, Instant::now());
                return Task::none();
            }
            app.main.folder_id = None;
            let changed = app.main.chat_list.set_active_local_folder(Some(folder_id));
            if changed {
                app.main.refresh_screens();
            }
            (changed, app.store.clone())
        };
        if !changed {
            return Task::none();
        }
        self.status_error = None;
        let mut tasks = vec![
            self.after_app_change(),
            self.dispatch_command(Command::LoadDialogs { folder_id: None }),
            views_chat_list::scroll_to_top(),
        ];
        tasks.push(persist_active_folder_task(
            store,
            Some(FolderId(-folder_id.0)),
        ));
        Task::batch(tasks)
    }

    fn create_local_folder(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let account = app.bookmark_account_key();
        let name = app.local_folders.name_input.clone();
        let now = unix_timestamp() as i64;
        match app.local_folders.create_folder(&account, &name, now) {
            Ok(id) => {
                app.local_folders.name_input.clear();
                app.local_folders.selected = Some(id);
                app.local_folders.rename_input = app
                    .local_folders
                    .folder_name(&account, id)
                    .unwrap_or_default();
                app.local_folders.notice = None;
                app.sync_local_folders_to_chat_list();
                app.push_text_toast("Local folder created", None, Instant::now());
            }
            Err(error) => fail(app, format!("Could not create local folder: {error}")),
        }
    }

    fn rename_local_folder(&mut self, folder_id: LocalFolderId) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let account = app.bookmark_account_key();
        let name = app.local_folders.rename_input.clone();
        match app.local_folders.rename_folder(&account, folder_id, &name) {
            Ok(true) => {
                app.local_folders.rename_input = app
                    .local_folders
                    .folder_name(&account, folder_id)
                    .unwrap_or_default();
                app.local_folders.notice = None;
                app.sync_local_folders_to_chat_list();
                app.push_text_toast("Local folder renamed", None, Instant::now());
            }
            Ok(false) => {}
            Err(error) => fail(app, format!("Could not rename local folder: {error}")),
        }
    }

    fn delete_local_folder(&mut self, folder_id: LocalFolderId) -> Task<Message> {
        let (was_active, store) = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            let account = app.bookmark_account_key();
            match app.local_folders.delete_folder(&account, folder_id) {
                Ok(false) | Err(_) => {
                    fail(app, "Could not delete local folder");
                    return Task::none();
                }
                Ok(true) => {}
            }
            let was_active = app.main.chat_list.active_local_folder() == Some(folder_id);
            if was_active {
                app.main.folder_id = None;
                app.main.chat_list.set_active_folder(None);
                app.main.refresh_screens();
            }
            if app.local_folders.selected == Some(folder_id) {
                let next = app
                    .local_folders
                    .folders_for_account(&account)
                    .first()
                    .map(|folder| (folder.id, folder.name.clone()));
                match next {
                    Some((id, name)) => {
                        app.local_folders.selected = Some(id);
                        app.local_folders.rename_input = name;
                    }
                    None => {
                        app.local_folders.selected = None;
                        app.local_folders.rename_input.clear();
                    }
                }
            }
            app.local_folders.notice = None;
            app.sync_local_folders_to_chat_list();
            app.push_text_toast("Local folder deleted", None, Instant::now());
            (was_active, app.store.clone())
        };
        if was_active {
            self.status_error = None;
            Task::batch([
                persist_active_folder_task(store, None),
                self.after_app_change(),
            ])
        } else {
            Task::none()
        }
    }

    fn submit_local_folder_add(&mut self) -> Task<Message> {
        let mut dispatch = None;
        if let Some(app) = self.app.as_mut() {
            let account = app.bookmark_account_key();
            let Some(folder_id) = app.local_folders.selected else {
                fail(app, "Select or create a local folder first");
                return Task::none();
            };
            let Some(folder_name) = app.local_folders.folder_name(&account, folder_id) else {
                fail(app, "Local folder not found");
                return Task::none();
            };
            let input = app.local_folders.add_input.clone();
            if input.trim().is_empty() && app.local_folders.pending_add.is_some() {
                return Task::none();
            }
            match parse_local_folder_add_target(&input) {
                Err(error) => fail(app, error),
                Ok(LocalFolderAddTarget::Peer(peer_id)) => {
                    match stored_peer(app, &account, peer_id) {
                        Some(peer) => {
                            add_peer_to_folder(app, &account, folder_id, &folder_name, peer)
                        }
                        None => fail(app, "Chat not found; use an @username or t.me link"),
                    }
                }
                Ok(LocalFolderAddTarget::Username(username)) => {
                    let known = app
                        .main
                        .chat_list
                        .peer_by_username(&username)
                        .and_then(|peer_id| app.main.chat_list.peer(peer_id).cloned());
                    if let Some(peer) = known {
                        add_peer_to_folder(app, &account, folder_id, &folder_name, peer);
                    } else if app.runtime.is_some() {
                        app.local_folders.pending_add = Some(PendingLocalFolderAdd {
                            folder_id,
                            username: username.clone(),
                            started_at: unix_timestamp() as i64,
                        });
                        app.local_folders.notice =
                            Some(LocalFolderNotice::info(format!("Resolving @{username}...")));
                        app.local_folders.add_input.clear();
                        dispatch = Some(Command::ResolveUsername { username });
                    } else {
                        fail(
                            app,
                            format!("Not connected to resolve @{username}; open the chat once while online first"),
                        );
                    }
                }
            }
        }
        match dispatch {
            Some(command) => self.dispatch_command(command),
            None => Task::none(),
        }
    }

    fn remove_local_folder_peer(&mut self, folder_id: LocalFolderId, peer_id: PeerId) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let account = app.bookmark_account_key();
        let folder_name = app
            .local_folders
            .folder_name(&account, folder_id)
            .unwrap_or_else(|| "local folder".to_string());
        match app.local_folders.remove_peer(&account, folder_id, peer_id) {
            Ok(true) => {
                app.local_folders.notice = Some(LocalFolderNotice::info(format!(
                    "Removed from {folder_name}"
                )));
                app.sync_local_folders_to_chat_list();
                app.push_text_toast(format!("Removed from {folder_name}"), None, Instant::now());
            }
            Ok(false) => {}
            Err(error) => fail(app, format!("Could not remove chat: {error}")),
        }
    }

    fn open_local_folder_entry(&mut self, peer_id: PeerId) -> Task<Message> {
        if let Some(app) = self.app.as_mut() {
            close_manager(app);
            app.sync_local_folders_to_chat_list();
            if app.main.chat_list.peer(peer_id).is_none() {
                app.push_text_toast("Chat not found", None, Instant::now());
                return Task::none();
            }
        } else {
            return Task::none();
        }
        self.open_chat_non_blocking_with_mode(peer_id, None, ChatOpenMode::Forward)
    }

    fn toggle_chat_list_local_folder(&mut self, peer_id: PeerId, folder_id: LocalFolderId) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        app.main.close_chat_list_menu();
        let account = app.bookmark_account_key();
        let Some(folder_name) = app.local_folders.folder_name(&account, folder_id) else {
            app.push_text_toast("Local folder not found", None, Instant::now());
            return;
        };
        if app.local_folders.contains(&account, folder_id, peer_id) {
            match app.local_folders.remove_peer(&account, folder_id, peer_id) {
                Ok(true) => {
                    app.sync_local_folders_to_chat_list();
                    app.push_text_toast(
                        format!("Removed from {folder_name}"),
                        None,
                        Instant::now(),
                    );
                }
                Ok(false) => {}
                Err(error) => fail(app, format!("Could not remove chat: {error}")),
            }
            return;
        }
        let Some(peer) = stored_peer(app, &account, peer_id) else {
            app.push_text_toast("Chat not found", None, Instant::now());
            return;
        };
        add_peer_to_folder(app, &account, folder_id, &folder_name, peer);
    }

    #[cfg(test)]
    pub(super) fn local_folder_toast_texts(&self) -> Vec<String> {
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

fn close_manager(app: &mut App) {
    app.local_folders.open = false;
    app.local_folders.notice = None;
    app.local_folders.pending_add = None;
}

fn fail(app: &mut App, text: impl Into<String>) {
    let text = text.into();
    app.local_folders.notice = Some(LocalFolderNotice::error(text.clone()));
    app.push_text_toast(text, None, Instant::now());
}

fn peer_label(peer: &Peer) -> String {
    peer.username
        .as_deref()
        .map(str::trim)
        .filter(|username| !username.is_empty())
        .map(|username| format!("@{username}"))
        .or_else(|| {
            let name = peer.display_name.trim();
            (!name.is_empty()).then(|| name.to_string())
        })
        .unwrap_or_else(|| format!("Chat {}", peer.id.0))
}

fn stored_peer(app: &App, account: &str, peer_id: PeerId) -> Option<Peer> {
    app.main.chat_list.peer(peer_id).cloned().or_else(|| {
        app.local_folders
            .folders_for_account(account)
            .iter()
            .flat_map(|folder| folder.entries.iter())
            .find(|entry| entry.peer.id == peer_id)
            .map(|entry| entry.peer.clone())
    })
}

fn add_peer_to_folder(
    app: &mut App,
    account: &str,
    folder_id: LocalFolderId,
    folder_name: &str,
    peer: Peer,
) {
    let label = peer_label(&peer);
    let now = unix_timestamp() as i64;
    match app
        .local_folders
        .add_peer(account, folder_id, peer.clone(), now)
    {
        Ok(true) => {
            app.local_folders.add_input.clear();
            app.local_folders.notice = Some(LocalFolderNotice::info(format!(
                "Added {label} to {folder_name}"
            )));
            app.main.chat_list.set_peers(vec![peer]);
            app.sync_local_folders_to_chat_list();
            app.push_text_toast(
                format!("Added {label} to {folder_name}"),
                None,
                Instant::now(),
            );
        }
        Ok(false) => {
            app.local_folders.notice = Some(LocalFolderNotice::info(format!(
                "{label} is already in {folder_name}"
            )));
        }
        Err(error) => fail(app, format!("Could not add {label}: {error}")),
    }
}

fn persist_active_folder_task(
    store: Option<StoreHandle>,
    folder_id: Option<FolderId>,
) -> Task<Message> {
    let Some(store) = store else {
        return Task::none();
    };
    let encoded =
        serde_json::to_string(&folder_id.map(|id| id.0)).unwrap_or_else(|_| "null".to_string());
    Task::future(async move {
        let _ = store.set_setting_json(ACTIVE_FOLDER_SETTING, encoded).await;
    })
    .discard()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::download_tests::test_desktop;
    use tgx_core::api::{Event, RequestId};
    use tgx_core::model::{
        AccountId, Dialog, Media, MediaId, MediaKind, Message as CoreMessage, MessageId, PeerKind,
        SendState,
    };
    use tgx_desktop::local_folders::LocalFoldersState;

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

    fn dialog(peer_id: PeerId) -> Dialog {
        Dialog {
            peer_id,
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: None,
            last_message_date: None,
            mute_until: None,
            sort_key: 1,
        }
    }

    fn user_peer(id: i64, name: &str, username: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::User,
            username: Some(username.to_string()),
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn channel_peer(id: i64, name: &str, username: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::Channel,
            username: Some(username.to_string()),
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn desktop_with_chat(dir: &tempfile::TempDir) -> Desktop {
        let peer = PeerId(77);
        let mut desktop = test_desktop(dir, peer, text_message(peer, MessageId(1), "hello"));
        let app = desktop.app.as_mut().unwrap();
        app.active_account = Some(AccountId("7".into()));
        app.main
            .chat_list
            .apply_dialogs(vec![dialog(peer)], vec![user_peer(77, "Ada", "ada")]);
        app.sync_local_folders_to_chat_list();
        desktop
    }

    #[test]
    fn manager_create_add_rename_remove_and_persist_flow() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = desktop_with_chat(&dir);
        let _ = desktop.update(Message::OpenLocalFolders);
        assert!(desktop.app().unwrap().local_folders.open);

        let _ = desktop.update(Message::LocalFolderNameInput("News".into()));
        let _ = desktop.update(Message::LocalFolderCreate);
        let folder_id = {
            let app = desktop.app().unwrap();
            assert_eq!(app.local_folders.folders_for_account("7").len(), 1);
            let tab = app
                .main
                .chat_list
                .folder_tabs()
                .into_iter()
                .find(|tab| tab.is_local())
                .unwrap();
            assert_eq!(tab.title, "News");
            assert_eq!(tab.local_folder_id, app.local_folders.selected);
            app.local_folders.selected.unwrap()
        };
        assert!(desktop
            .local_folder_toast_texts()
            .iter()
            .any(|text| text == "Local folder created"));

        let _ = desktop.update(Message::LocalFolderAddInput("@ada".into()));
        let _ = desktop.update(Message::LocalFolderAddSubmit);
        {
            let app = desktop.app().unwrap();
            assert!(app.local_folders.contains("7", folder_id, PeerId(77)));
            assert!(app
                .local_folders
                .notice
                .as_ref()
                .is_some_and(|notice| notice.text.contains("Added @ada to News")));
        }
        assert!(desktop
            .local_folder_toast_texts()
            .iter()
            .any(|text| text == "Added @ada to News"));

        let _ = desktop.update(Message::LocalFolderRenameInput("Updates".into()));
        let _ = desktop.update(Message::LocalFolderRename(folder_id));
        {
            let app = desktop.app().unwrap();
            assert_eq!(
                app.local_folders.folder_name("7", folder_id).as_deref(),
                Some("Updates")
            );
            assert!(app
                .main
                .chat_list
                .folder_tabs()
                .iter()
                .any(|tab| tab.is_local() && tab.title == "Updates"));
        }

        let _ = desktop.update(Message::LocalFolderAddInput("@missing".into()));
        let _ = desktop.update(Message::LocalFolderAddSubmit);
        assert!(desktop
            .app()
            .unwrap()
            .local_folders
            .notice
            .as_ref()
            .is_some_and(|notice| notice.is_error
                && notice.text.contains("Not connected to resolve @missing")));

        let _ = desktop.update(Message::LocalFolderRemovePeer(folder_id, PeerId(77)));
        assert!(!desktop
            .app()
            .unwrap()
            .local_folders
            .contains("7", folder_id, PeerId(77)));
        assert!(desktop
            .local_folder_toast_texts()
            .iter()
            .any(|text| text == "Removed from Updates"));

        let reloaded = LocalFoldersState::load(dir.path().join("local_folders.json"));
        assert_eq!(
            reloaded.folder_name("7", folder_id).as_deref(),
            Some("Updates")
        );
        assert!(reloaded.folder("7", folder_id).unwrap().entries.is_empty());

        let _ = desktop.update(Message::EscapePressed);
        assert!(!desktop.app().unwrap().local_folders.open);
    }

    #[test]
    fn choose_local_folder_shows_nonjoined_channel_and_opens_without_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = desktop_with_chat(&dir);
        let channel = channel_peer(88, "Public Channel", "pubchan");
        let folder_id = {
            let app = desktop.app.as_mut().unwrap();
            let folder_id = app.local_folders.create_folder("7", "Channels", 1).unwrap();
            assert!(app
                .local_folders
                .add_peer("7", folder_id, channel, 2)
                .unwrap());
            app.sync_local_folders_to_chat_list();
            folder_id
        };

        let _ = desktop.update(Message::ChooseLocalFolder(folder_id));
        {
            let app = desktop.app().unwrap();
            assert_eq!(app.main.chat_list.active_local_folder(), Some(folder_id));
            assert_eq!(app.main.chat_list.active_folder(), None);
            assert_eq!(app.main.folder_id, None);
            assert_eq!(app.main.chat_list.peer_ids(), &[PeerId(88)]);
            assert_eq!(app.main.chat_list.row_count(), 1);
            assert!(app
                .main
                .chat_list
                .row(PeerId(88))
                .unwrap()
                .last_message
                .contains("Not joined"));
            let tabs = app.main.chat_list.folder_tabs();
            assert!(tabs.iter().any(|tab| tab.is_local() && tab.active));
            assert!(!tabs.iter().any(|tab| tab.is_all() && tab.active));
        }

        let _ = desktop.update(Message::OpenLocalFolders);
        let _ = desktop.update(Message::LocalFolderOpenEntry(PeerId(88)));
        {
            let app = desktop.app().unwrap();
            assert!(!app.local_folders.open);
            assert_eq!(app.main.chat_pane.peer_id, Some(PeerId(88)));
            assert!(app.main.chat_list.dialog(PeerId(88)).is_none());
        }

        let _ = desktop.update(Message::OpenLocalFolders);
        let _ = desktop.update(Message::LocalFolderDelete(folder_id));
        {
            let app = desktop.app().unwrap();
            assert!(app.local_folders.folders_for_account("7").is_empty());
            assert_eq!(app.main.chat_list.active_local_folder(), None);
            assert_eq!(app.main.chat_list.active_folder(), None);
            assert_eq!(app.main.chat_list.row_count(), 1);
        }
        assert!(desktop
            .local_folder_toast_texts()
            .iter()
            .any(|text| text == "Local folder deleted"));
    }

    #[test]
    fn context_menu_toggle_and_pending_username_resolution_update_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = desktop_with_chat(&dir);
        let folder_id = {
            let app = desktop.app.as_mut().unwrap();
            let id = app.local_folders.create_folder("7", "Reading", 1).unwrap();
            app.sync_local_folders_to_chat_list();
            id
        };

        let _ = desktop.update(Message::OpenChatListContextMenu(PeerId(77), Some((10, 10))));
        assert!(desktop.app().unwrap().main.chat_list_menu.is_some());
        let _ = desktop.update(Message::ToggleChatListLocalFolder(PeerId(77), folder_id));
        {
            let app = desktop.app().unwrap();
            assert!(app.main.chat_list_menu.is_none());
            assert!(app.local_folders.contains("7", folder_id, PeerId(77)));
        }
        assert!(desktop
            .local_folder_toast_texts()
            .iter()
            .any(|text| text == "Added @ada to Reading"));

        let _ = desktop.update(Message::ToggleChatListLocalFolder(PeerId(77), folder_id));
        assert!(!desktop
            .app()
            .unwrap()
            .local_folders
            .contains("7", folder_id, PeerId(77)));

        let new_peer = channel_peer(91, "New Channel", "newchan");
        {
            let app = desktop.app.as_mut().unwrap();
            app.local_folders.pending_add = Some(PendingLocalFolderAdd {
                folder_id,
                username: "newchan".into(),
                started_at: 0,
            });
        }
        let _ = desktop.update(Message::RuntimeEvents(vec![Event::PeerResolved {
            request_id: RequestId(1),
            username: "newchan".into(),
            peer: Some(new_peer),
        }]));
        {
            let app = desktop.app().unwrap();
            assert!(app.local_folders.pending_add.is_none());
            assert!(app.local_folders.contains("7", folder_id, PeerId(91)));
            assert!(app.local_folders.notice.as_ref().is_some_and(
                |notice| !notice.is_error && notice.text == "Added @newchan to Reading"
            ));
        }

        {
            let app = desktop.app.as_mut().unwrap();
            app.local_folders.pending_add = Some(PendingLocalFolderAdd {
                folder_id,
                username: "missing".into(),
                started_at: 0,
            });
        }
        let _ = desktop.update(Message::RuntimeEvents(vec![Event::PeerResolved {
            request_id: RequestId(2),
            username: "missing".into(),
            peer: None,
        }]));
        let app = desktop.app().unwrap();
        assert!(app.local_folders.pending_add.is_none());
        assert!(app
            .local_folders
            .notice
            .as_ref()
            .is_some_and(|notice| notice.is_error && notice.text == "Could not resolve @missing"));
    }
}
