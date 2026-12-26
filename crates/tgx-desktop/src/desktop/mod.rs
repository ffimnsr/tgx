//! Desktop shell state, runtime wiring, and async action bridge.

mod actions;
mod async_actions;
mod bookmarks_actions;
mod call_actions;
mod call_bridge;
mod chat_cache;
mod chat_list_menu_actions;
mod comment_scroll;
mod community_actions;
#[cfg(test)]
mod download_tests;
mod downloads_actions;
mod forward_picker_actions;
#[cfg(test)]
mod forward_picker_tests;
mod icons;
mod image_cache;
mod interactions;
mod local_folders_actions;
mod message;
mod root;
mod scroll_sync;
mod scroll_sync_helpers;
mod selectable_text;
#[cfg(test)]
mod selectable_text_tests;
mod shared_media_actions;
mod shared_media_layout;
mod shimmer;
mod streaming;
mod style;
mod style_ui;
mod subscriptions;
mod tasks;
mod thumbnail_scheduler;
mod tick;
mod view;
mod views_auth;
mod views_bookmarks;
mod views_bots;
mod views_bubble_ui;
mod views_calls;
mod views_chat;
mod views_chat_list;
mod views_comments;
mod views_community;
mod views_context_menu;
mod views_downloads;
mod views_drawer;
mod views_info;
mod views_info_shared;
mod views_local_folders;
mod views_main;
mod views_media_grid;
mod views_message_tail;
mod views_messages;
mod views_news;
mod views_overlays;
mod views_player;
mod views_rail;
mod views_rich_text;
mod views_scheduled;
mod views_selectable_text;
mod views_settings;
mod views_tools;
mod voice_actions;

pub use message::{Message, WindowKey};
pub use root::Root;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::{Task, Theme};

use tgx_core::api::Command;
use tgx_core::model::{AccountId, MessageId, PeerId};
use tgx_core::session::{resolve_config_path, resolve_session_path};
use tgx_store::paths::{database_path, media_cache_dir};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{MessageListItem, VirtualList, DEFAULT_MESSAGE_ESTIMATE};
use tgx_desktop::{App, KeyAction, Screen};

use view::view;

const HOUSEKEEPING_INTERVAL: Duration = Duration::from_millis(250);
const MIN_WINDOW_WIDTH: u32 = 480;
const MIN_WINDOW_HEIGHT: u32 = 360;
const MESSAGE_OVERSCAN: usize = 5;

pub const INITIAL_WINDOW_HEIGHT: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InfoTab {
    #[default]
    Overview,
    Media,
    Videos,
    Files,
    Links,
    Members,
    Stats,
}

#[derive(Clone)]
pub(crate) struct DesktopPaths {
    pub(crate) config_path: PathBuf,
    pub(crate) db_path: PathBuf,
    pub(crate) session_path: PathBuf,
    pub(crate) cache_root: Option<PathBuf>,
}

pub(crate) type SharedApp = Arc<Mutex<Option<Box<App>>>>;

fn share(app: Box<App>) -> SharedApp {
    Arc::new(Mutex::new(Some(app)))
}

fn take(shared: &SharedApp) -> Option<Box<App>> {
    shared.lock().ok().and_then(|mut guard| guard.take())
}

fn take_app(shared: &SharedApp) -> Option<App> {
    take(shared).map(|app| *app)
}

fn map_app_result((app, error): (Box<App>, Option<MessageKey>)) -> Message {
    Message::AppReturned(share(app), error)
}

pub struct Desktop {
    pub(crate) app: Option<App>,
    paths: DesktopPaths,
    pub(crate) message_scroll: VirtualList,
    message_items: Vec<MessageListItem>,
    message_index: HashMap<MessageId, usize>,
    pub(crate) comment_scroll: VirtualList,
    comment_items: Vec<MessageListItem>,
    last_comment_revision: u64,
    last_comment_origin: Option<(PeerId, MessageId)>,
    last_comment_peers_revision: u64,
    pub(crate) applied_comment_scroll_offset: f32,
    pub(crate) comment_scroll_targets: Vec<f32>,
    comment_stick_bottom: bool,
    last_render_revision: u64,
    last_non_append_revision: u64,
    last_peers_revision: u64,
    cached_message_count: usize,
    pub(crate) applied_scroll_offset: f32,
    pub(crate) programmatic_scroll_targets: Vec<f32>,
    pub(crate) scroll_thumb_deadline: Option<Instant>,
    pub(crate) shimmer_frame: u32,
    last_chat: Option<PeerId>,
    last_first_message: Option<MessageId>,
    last_screen: Option<Screen>,
    window_height: u32,
    runtime_starting: bool,
    pub(crate) status_error: Option<MessageKey>,
    closing: bool,
    pub(crate) drawer_accounts_open: bool,
    pub(crate) settings_home: bool,
    pub(crate) info_tab: InfoTab,
    pub(crate) player: tgx_desktop::media::MediaPlaybackController,
    pub(crate) voice_recorder: tgx_desktop::media::VoiceRecorder,
    pub(crate) call_rtc: call_bridge::CallRtcBridge,
    pub(crate) media_viewer_open: bool,
    pub(crate) video_frame_handle: Option<(u64, iced::widget::image::Handle)>,
    pub(crate) selectable_text: HashMap<(PeerId, MessageId), iced::widget::text_editor::Content>,
    pub(crate) forward_picker: Option<tgx_desktop::forward_picker::ForwardPickerState>,
    pub(crate) history_cache: chat_cache::DesktopHistoryCache,
}

impl Desktop {
    pub fn boot() -> (Self, Task<Message>) {
        let config_path = resolve_config_path().unwrap_or_else(|_| PathBuf::from("config.toml"));
        let session_path =
            resolve_session_path(None).unwrap_or_else(|_| config_path.with_file_name("session"));
        let db_path = database_path().unwrap_or_else(|_| config_path.with_file_name("store.db"));
        let cache_root = media_cache_dir().ok();
        let paths = DesktopPaths {
            config_path: config_path.clone(),
            db_path,
            session_path,
            cache_root,
        };
        let app = App::new_booting(config_path);
        let state = Self {
            app: None,
            paths: paths.clone(),
            message_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            message_index: HashMap::new(),
            comment_scroll: VirtualList::estimated(
                0,
                DEFAULT_MESSAGE_ESTIMATE,
                520.0,
                MESSAGE_OVERSCAN,
            ),
            comment_items: Vec::new(),
            last_comment_revision: 0,
            last_comment_origin: None,
            last_comment_peers_revision: 0,
            applied_comment_scroll_offset: 0.0,
            comment_scroll_targets: Vec::new(),
            comment_stick_bottom: true,
            last_render_revision: 0,
            last_non_append_revision: 0,
            last_peers_revision: 0,
            cached_message_count: 0,
            applied_scroll_offset: 0.0,
            programmatic_scroll_targets: Vec::new(),
            scroll_thumb_deadline: None,
            shimmer_frame: 0,
            last_chat: None,
            last_first_message: None,
            last_screen: None,
            window_height: INITIAL_WINDOW_HEIGHT,
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Overview,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
            call_rtc: call_bridge::CallRtcBridge::default(),
            media_viewer_open: false,
            video_frame_handle: None,
            selectable_text: HashMap::new(),
            forward_picker: None,
            history_cache: chat_cache::DesktopHistoryCache::default(),
        };
        let task = Task::perform(tasks::bootstrap(Box::new(app), paths), |app| {
            Message::Booted(share(app))
        });
        (state, task)
    }

    pub fn title(&self) -> String {
        "tgx".to_string()
    }

    pub fn theme(&self) -> Theme {
        match &self.app {
            Some(app) => style::iced_theme(&app.theme.palette()),
            None => style::default_iced_theme(),
        }
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        view(self)
    }

    /// Run a lightweight housekeeping timer only when time-driven UI state is
    /// active (playback clock, toasts, flood-wait countdown, QR auth poll, or
    /// debounced draft/search/passcode timers). Idle windows run zero timers.
    fn needs_housekeeping_tick(&self) -> bool {
        let playback_active = !matches!(
            self.player.snapshot().status,
            tgx_desktop::media::PlaybackStatus::Idle
                | tgx_desktop::media::PlaybackStatus::Paused
                | tgx_desktop::media::PlaybackStatus::Ended
                | tgx_desktop::media::PlaybackStatus::Error(_)
        );
        let voice_active = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.voice.is_active());
        let calls_active = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.calls.needs_tick());
        if playback_active || voice_active || calls_active || self.scroll_thumb_deadline.is_some() {
            return true;
        }
        let Some(app) = self.app.as_ref() else {
            return false;
        };
        !app.toasts.is_empty()
            || app.main.banner.flood_seconds().is_some()
            || app.auth.flood_seconds.is_some()
            || app.main.composer.draft.is_dirty()
            || app.passcode.is_configured()
            || (app.screen == Screen::Auth && app.runtime.is_some())
            || matches!(
                app.main.message_search.phase,
                tgx_desktop::search::MessageSearchPhase::Debouncing
            )
            || matches!(
                app.main.chat_list.search_phase(),
                tgx_desktop::chat_list::SearchPhase::Debouncing
            )
            || app.main.chat_list.needs_global_search_tick()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Booted(shared) => {
                self.app = take_app(&shared);
                self.runtime_starting = false;
                // `tasks::bootstrap` already dispatched `StartAccount`, `LoadFolders`,
                // `LoadDialogs`, and `LoadSelf` when booting straight into `Screen::Main`;
                // mark `last_screen` so `after_app_change` does not fire a duplicate wave.
                let prewarm = if let Some(app) = self.app.as_ref() {
                    if app.screen == Screen::Main && app.runtime.is_some() {
                        self.last_screen = Some(Screen::Main);
                    }
                    if app.screen == Screen::Main {
                        chat_cache::prewarm_top_chats_task(app, &self.history_cache)
                    } else {
                        Task::none()
                    }
                } else {
                    Task::none()
                };
                let downloads = self.load_downloads_task();
                Task::batch([self.after_app_change(), prewarm, downloads])
            }
            Message::AppReturned(shared, error) => {
                self.app = take_app(&shared);
                if error.is_some() {
                    self.status_error = error;
                }
                self.after_app_change()
            }
            Message::RuntimeReady(runtime) => {
                self.runtime_starting = false;
                let mut refresh = false;
                if let Some(app) = &mut self.app {
                    app.attach_runtime(runtime);
                    refresh = app.screen == Screen::Main;
                }
                if refresh {
                    self.after_app_change()
                } else {
                    Task::none()
                }
            }
            Message::RuntimeEvents(events) => self.handle_runtime_events(events),
            Message::VideoFrameReady => {
                self.sync_video_frame_handle();
                Task::none()
            }
            Message::ImageDecoded => Task::none(),
            Message::ShimmerTick => {
                self.advance_shimmer();
                Task::none()
            }
            Message::ChatCacheHydrated {
                peer_id,
                messages,
                draft,
                cached_thumbs,
            } => self.handle_chat_cache_hydrated(peer_id, messages, draft, cached_thumbs),
            Message::ChatHistoryPrewarmed(entries) => self.handle_chat_history_prewarmed(entries),
            Message::DiskThumbnailsReady { peer_id, thumbs } => {
                self.handle_disk_thumbnails_ready(peer_id, thumbs)
            }

            Message::CacheCleared(ok) => {
                if ok {
                    self.status_error = None;
                    if let Some(app) = self.app.as_mut() {
                        app.push_toast(MessageKey::SettingsCacheCleared, None, Instant::now());
                    }
                } else {
                    self.status_error = Some(MessageKey::MainErrorTitle);
                }
                Task::none()
            }
            Message::AccountsSynced(accounts) => {
                if let Some(app) = self.app.as_mut() {
                    app.accounts = accounts;
                    app.sync_account_switcher();
                }
                Task::none()
            }
            Message::ChatSearchStarted(result) => {
                if let Ok(req_id) = result {
                    if let Some(app) = self.app.as_mut() {
                        app.note_message_search_request(req_id);
                    }
                }
                Task::none()
            }
            Message::ChatListSearchStarted(result) => {
                if let Ok(req_id) = result {
                    if let Some(app) = self.app.as_mut() {
                        app.note_search_request(req_id);
                    }
                }
                Task::none()
            }
            Message::ChatGlobalSearchStarted(result) => {
                if result.is_err() {
                    if let Some(app) = self.app.as_mut() {
                        app.main.chat_list.stop_global_search();
                    }
                }
                Task::none()
            }
            Message::AuthCommandReady(result) => {
                if let Some(app) = &mut self.app {
                    match result {
                        Ok(request_id) => {
                            if app.auth.busy && app.auth.request_id.is_none() {
                                app.last_request_id = Some(request_id);
                                app.auth.begin_request(request_id);
                            }
                        }
                        Err(_) => {
                            app.auth.busy = false;
                            app.auth.error = Some(MessageKey::MainErrorTitle);
                        }
                    }
                }
                Task::none()
            }
            Message::CommandReady(result) => {
                if result.is_err() {
                    self.status_error = Some(MessageKey::MainErrorTitle);
                }
                Task::none()
            }
            Message::Tick => self.tick(),
            Message::Noop => Task::none(),
            Message::WindowResized(width, height) => self.resize(width, height),
            Message::CloseRequested => self.close(),
            Message::Exit => iced::exit(),
            Message::SaveConfig => self.save_config(),
            Message::StartQrLogin => {
                let command = self.app.as_mut().map(|app| app.start_qr());
                match command {
                    Some(command) => self.launch_auth_command(command),
                    None => Task::none(),
                }
            }
            Message::RefreshQrLogin => {
                let command = self.app.as_mut().map(|app| app.auth.start_qr());
                match command {
                    Some(command) => self.launch_auth_command(command),
                    None => Task::none(),
                }
            }
            Message::SubmitAuth => self.submit_auth(),
            Message::CodeInput(value) => self.code_input(value),
            Message::ResendCode => self.resend_code(),
            Message::AuthBack => self.auth_back(),
            Message::SwitchExistingAccount => self.switch_existing_account_non_blocking(),
            Message::LockedSubmit => self.locked_submit(),
            Message::ChooseFolder(folder_id) => self.choose_folder_non_blocking(folder_id),
            Message::RefreshChats => self.refresh_chats_non_blocking(),
            Message::OpenChat(peer_id) => self.open_chat_non_blocking(peer_id, None),
            Message::OpenChatAt(peer_id, message_id) => {
                self.open_chat_non_blocking(peer_id, Some(message_id))
            }
            Message::OpenChatListContextMenu(peer_id, anchor) => {
                self.open_chat_list_menu(peer_id, anchor)
            }
            Message::CloseChatListContextMenu => self.close_chat_list_menu(),
            Message::ToggleChatListFolderSubmenu => self.toggle_chat_list_folder_submenu(),
            Message::ToggleChatListFolder(peer_id, folder_id) => {
                self.toggle_chat_list_folder(peer_id, folder_id)
            }
            Message::RunChatContextAction(peer_id, action) => {
                self.run_chat_context_action(peer_id, action)
            }
            Message::LoadOlder => self.load_older_non_blocking(),
            Message::SendComposer => self.send_composer_non_blocking(),
            message @ (Message::ToggleVoiceRecording
            | Message::CancelVoiceRecording
            | Message::FinishVoiceRecording) => self.handle_voice_message(message),
            Message::DownloadMedia(message_id) => {
                let task = self.download_media_non_blocking(message_id);
                self.sync_message_scroll();
                Task::batch([task, self.message_scroll_task()])
            }
            Message::RunMessageContextAction(
                message_id,
                tgx_desktop::message_list::MessageContextAction::Download,
            ) => {
                let task = self.enqueue_download_from_context_menu(message_id);
                self.sync_message_scroll();
                Task::batch([task, self.message_scroll_task()])
            }
            message @ (Message::OpenDownloads
            | Message::CloseDownloads
            | Message::DownloadPause(_)
            | Message::DownloadStart(_)
            | Message::DownloadRemove(_)
            | Message::DownloadMoveUp(_)
            | Message::DownloadMoveDown(_)
            | Message::DownloadSetFilter(_)
            | Message::DownloadPauseAll
            | Message::DownloadResumeAll
            | Message::DownloadClearCompleted
            | Message::DownloadChangeLocation(_)
            | Message::DownloadChangeDefaultLocation
            | Message::DownloadResetDefaultLocation
            | Message::DownloadOpenFolder(_)
            | Message::DownloadLocationInput(_)
            | Message::DownloadLocationSubmit
            | Message::DownloadLocationCancel
            | Message::DownloadManagerStarted { .. }
            | Message::DownloadPersisted { .. }
            | Message::DownloadsLoaded(_)) => self.handle_download_manager_message(message),
            message @ (Message::ToggleBookmark(_)
            | Message::OpenBookmarks
            | Message::CloseBookmarks
            | Message::OpenBookmark(_, _)
            | Message::RemoveBookmark(_, _)
            | Message::ClearBookmarks
            | Message::ExportBookmarks(_)
            | Message::DismissBookmarkNotice
            | Message::BookmarkOpenExportFolder) => self.handle_bookmark_message(message),
            message @ (Message::OpenLocalFolders
            | Message::CloseLocalFolders
            | Message::ChooseLocalFolder(_)
            | Message::LocalFolderNameInput(_)
            | Message::LocalFolderCreate
            | Message::LocalFolderSelect(_)
            | Message::LocalFolderRenameInput(_)
            | Message::LocalFolderRename(_)
            | Message::LocalFolderDelete(_)
            | Message::LocalFolderAddInput(_)
            | Message::LocalFolderAddSubmit
            | Message::LocalFolderRemovePeer(_, _)
            | Message::LocalFolderOpenEntry(_)
            | Message::ToggleChatListLocalFolder(_, _)
            | Message::DismissLocalFolderNotice) => self.handle_local_folders_message(message),
            Message::EscapePressed
                if self
                    .app
                    .as_ref()
                    .is_some_and(|app| app.main.chat_list_menu.is_some()) =>
            {
                self.close_chat_list_menu()
            }
            Message::EscapePressed
                if self.app.as_ref().is_some_and(|app| app.local_folders.open) =>
            {
                if let Some(app) = self.app.as_mut() {
                    app.local_folders.open = false;
                    app.local_folders.notice = None;
                    app.local_folders.pending_add = None;
                }
                Task::none()
            }
            Message::EscapePressed if self.app.as_ref().is_some_and(|app| app.bookmarks.open) => {
                if let Some(app) = self.app.as_mut() {
                    app.bookmarks.open = false;
                    app.bookmarks.notice = None;
                }
                Task::none()
            }
            Message::EscapePressed
                if self.app.as_ref().is_some_and(|app| {
                    app.main.downloads.open || app.main.downloads.location_editor.is_some()
                }) =>
            {
                self.handle_download_escape()
            }
            Message::ConfirmClearCache => self.confirm_clear_cache_non_blocking(),
            Message::LogoutConfirm => self.confirm_logout_non_blocking(),
            Message::RecoverRetry => match self.app.take() {
                Some(app) => {
                    self.runtime_starting = false;
                    Task::perform(tasks::bootstrap(Box::new(app), self.paths.clone()), |app| {
                        Message::Booted(share(app))
                    })
                }
                None => Task::none(),
            },
            Message::RecoverClearCache => match self.app.take() {
                Some(app) => {
                    Task::perform(tasks::clear_cache_recovery(Box::new(app)), map_app_result)
                }
                None => Task::none(),
            },
            Message::OpenMessageContextMenuAt(message_id, x, y) => {
                if let Some(app) = self.app.as_mut() {
                    app.main.header.close_menu();
                    let _ = app.open_message_context_menu(message_id);
                    if let Some(menu) = app.main.chat_pane.context_menu.as_mut() {
                        menu.anchor = Some((x, y));
                    }
                }
                Task::none()
            }
            Message::ToggleChatHeaderMenu => {
                if let Some(app) = self.app.as_mut() {
                    app.main.chat_pane.close_context_menu();
                    app.main.header.toggle_menu();
                }
                Task::none()
            }
            Message::CloseChatHeaderMenu => {
                if let Some(app) = self.app.as_mut() {
                    app.main.header.close_menu();
                }
                Task::none()
            }
            Message::EscapePressed
                if self
                    .app
                    .as_ref()
                    .is_some_and(|app| app.main.header.menu_open) =>
            {
                if let Some(app) = self.app.as_mut() {
                    app.main.header.close_menu();
                }
                Task::none()
            }
            Message::CopyText(text) => self.copy_text_task(text),
            Message::SelectableTextAction {
                peer_id,
                message_id,
                action,
            } => {
                self.perform_selectable_text_action(peer_id, message_id, action);
                Task::none()
            }
            message @ (Message::SelectInfoTab(_) | Message::InfoPanelScrolled { .. }) => {
                self.handle_shared_media_ui_message(message)
            }
            other if other.is_call_message() => self.handle_call_message(other),
            other => {
                let sync = self.handle_sync_message(other);
                let media_counts = self.ensure_shared_media_counts();
                Task::batch([sync, media_counts])
            }
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Task<Message> {
        self.window_height = height.max(MIN_WINDOW_HEIGHT);
        let chat_viewport = self.chat_viewport();
        let message_viewport = self.message_viewport();
        if let Some(app) = &mut self.app {
            app.window.width = width.max(MIN_WINDOW_WIDTH);
            app.window.height = self.window_height;
            app.main.apply_width(app.window.width);
            app.main.chat_list.set_viewport(chat_viewport);
            app.set_message_viewport(message_viewport);
        }
        self.sync_message_scroll();
        self.message_scroll_task()
    }

    fn close(&mut self) -> Task<Message> {
        if self.closing {
            return Task::none();
        }
        self.closing = true;
        self.player.stop();
        self.voice_recorder.cancel();
        self.call_rtc.leave_group();
        self.call_rtc.clear_one_to_one();
        let Some(app) = self.app.as_mut() else {
            return iced::exit();
        };
        let _ = app.save_window_state();
        let runtime = app.runtime.clone();
        let store = app.store.clone();
        Task::perform(
            async move {
                if let Some(runtime) = runtime {
                    let _ = runtime.shutdown().await;
                }
                if let Some(store) = store {
                    let _ = store.shutdown().await;
                }
            },
            |_| Message::Exit,
        )
    }

    fn save_config(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let api_id = app.config_form.api_id.clone();
        let api_hash = app.config_form.api_hash.clone();
        match app.save_config(&api_id, &api_hash) {
            Ok(()) => {
                self.status_error = None;
                self.after_app_change()
            }
            Err(_) => Task::none(),
        }
    }

    fn submit_auth(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.screen != Screen::Auth || app.auth.busy {
                return Task::none();
            }
            match app.handle_key(KeyAction::Submit) {
                Ok(Some(command)) => Some(command),
                _ => None,
            }
        };
        match command {
            Some(command) => self.launch_auth_command(command),
            None => Task::none(),
        }
    }

    fn code_input(&mut self, value: String) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.auth.busy {
                return Task::none();
            }
            let complete = app.auth.paste_code(&value);
            if complete {
                match app.handle_key(KeyAction::Submit) {
                    Ok(Some(command)) => Some(command),
                    _ => None,
                }
            } else {
                None
            }
        };
        match command {
            Some(command) => self.launch_auth_command(command),
            None => Task::none(),
        }
    }

    fn resend_code(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.auth.busy {
                return Task::none();
            }
            match app.resend_code() {
                Ok(command) => Some(command),
                Err(key) => {
                    app.auth.error = Some(key);
                    None
                }
            }
        };
        match command {
            Some(command) => self.launch_auth_command(command),
            None => Task::none(),
        }
    }

    fn auth_back(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.go_back()
        };
        match command {
            Some(command) => self.dispatch_command(command),
            None => Task::none(),
        }
    }

    fn locked_submit(&mut self) -> Task<Message> {
        {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            if app.submit_passcode_entry(Instant::now()).is_err() {
                return Task::none();
            }
        }
        self.after_app_change()
    }

    fn launch_auth_command(&mut self, command: Command) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        if app.runtime.is_none() {
            app.auth.busy = false;
            app.auth.error = Some(MessageKey::MainErrorTitle);
            return Task::none();
        }
        let runtime = app.runtime.clone();
        app.auth.busy = true;
        if let Some(runtime) = runtime {
            return Task::perform(
                async move { runtime.send(command).await },
                Message::AuthCommandReady,
            );
        }
        Task::none()
    }

    pub(crate) fn dispatch_command(&self, command: Command) -> Task<Message> {
        let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) else {
            return Task::none();
        };
        if runtime.try_send(command.clone()).is_ok() {
            return Task::none();
        }
        Task::perform(
            async move { runtime.send(command).await },
            Message::CommandReady,
        )
    }

    fn after_app_change(&mut self) -> Task<Message> {
        let mut main_commands = Vec::new();
        let mut next_screen = None;
        let chat_viewport = self.chat_viewport();
        let message_viewport = self.message_viewport();
        if let Some(app) = self.app.as_mut() {
            let previous = self.last_screen.replace(app.screen);
            if previous != Some(app.screen) && app.screen == Screen::Main {
                if let Some(account_id) = app.active_account.clone() {
                    main_commands.push(Command::StartAccount { account_id });
                }
                main_commands.extend(app.initialize_main());
                main_commands.push(Command::LoadSelf);
            }
            app.main.chat_list.set_viewport(chat_viewport);
            app.set_message_viewport(message_viewport);
            next_screen = Some(app.screen);
        }
        self.sync_message_scroll();
        let mut command_tasks: Vec<Task<Message>> = main_commands
            .into_iter()
            .map(|command| self.dispatch_command(command))
            .collect();
        command_tasks.push(self.media_thumbnail_task());
        let command_task = Task::batch(command_tasks);
        let runtime_task = self.ensure_runtime(next_screen);
        let scroll_task = self.message_scroll_task();
        Task::batch([command_task, runtime_task, scroll_task])
    }

    fn ensure_runtime(&mut self, screen: Option<Screen>) -> Task<Message> {
        if self.runtime_starting || screen.is_none() {
            return Task::none();
        }
        let Some(app) = self.app.as_ref() else {
            return Task::none();
        };
        if app.runtime.is_some()
            || app.screen == Screen::Boot
            || app.screen == Screen::Config
            || app.screen == Screen::Recovery
        {
            return Task::none();
        }
        let Some(config) = app.config.clone() else {
            return Task::none();
        };
        let store = app.store.clone();
        let account_id = app
            .active_account
            .clone()
            .unwrap_or_else(|| AccountId("0".to_string()));
        let session_path = self.paths.session_path.clone();
        let media_cache_root = self.paths.cache_root.clone();
        self.runtime_starting = true;
        Task::perform(
            async move {
                tasks::spawn_grammers_runtime(
                    &config,
                    account_id,
                    session_path,
                    store,
                    media_cache_root,
                )
            },
            Message::RuntimeReady,
        )
    }

    pub(crate) fn app(&self) -> Option<&App> {
        self.app.as_ref()
    }

    fn sync_video_frame_handle(&mut self) {
        let frame = self.player.latest_video_frame();
        let _ = tgx_desktop::media::update_video_frame_handle(&mut self.video_frame_handle, frame);
    }

    pub(crate) fn message_scroll(&self) -> &VirtualList {
        &self.message_scroll
    }

    pub(crate) fn comment_scroll(&self) -> &VirtualList {
        &self.comment_scroll
    }

    pub(crate) fn comment_items(&self) -> &[MessageListItem] {
        &self.comment_items
    }

    pub(crate) fn message_items(&self) -> &[MessageListItem] {
        &self.message_items
    }

    pub(crate) fn status_error(&self) -> Option<MessageKey> {
        self.status_error
    }

    pub(crate) fn drawer_accounts_open(&self) -> bool {
        self.drawer_accounts_open
    }

    pub(crate) fn settings_home(&self) -> bool {
        self.settings_home
    }

    pub(crate) fn info_tab(&self) -> InfoTab {
        self.info_tab
    }
}

pub(crate) fn next_theme(current: &str) -> &'static str {
    match current {
        "system" => "light",
        "light" => "dark",
        _ => "system",
    }
}

pub(crate) fn next_language(app: &App) -> String {
    let locales = app.supported_locales();
    if locales.is_empty() {
        return app.intro.language.clone();
    }
    let current = locales
        .iter()
        .position(|locale| locale == &app.intro.language)
        .unwrap_or(0);
    locales[(current + 1) % locales.len()].clone()
}

#[cfg(test)]
mod call_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod tests;
