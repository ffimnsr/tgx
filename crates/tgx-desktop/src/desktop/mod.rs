//! Desktop shell state, runtime wiring, and async action bridge.

mod actions;
mod icons;
mod message;
mod style;
mod tasks;
mod view;
mod views_auth;
mod views_bots;
mod views_chat;
mod views_chat_list;
mod views_drawer;
mod views_info;
mod views_main;
mod views_overlays;
mod views_player;
mod views_rail;
mod views_rich_text;
mod views_scheduled;
mod views_settings;

pub use message::Message;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::keyboard::key::Named;
use iced::keyboard::{Event as KeyEvent, Key};
use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Subscription, Task, Theme};

use tgx_core::api::Command;
use tgx_core::model::{AccountId, MessageId, PeerId};
use tgx_core::session::{resolve_config_path, resolve_session_path};
use tgx_store::paths::{database_path, media_cache_dir};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{
    MessageListItem, VirtualList, DEFAULT_MESSAGE_ESTIMATE, DEFAULT_MESSAGE_OVERSCAN,
};
use tgx_desktop::theme::SystemTheme;
use tgx_desktop::{App, KeyAction, Screen};

use view::view;

const TICK_INTERVAL: Duration = Duration::from_millis(50);
const MESSAGE_ROW_HEIGHT: f32 = DEFAULT_MESSAGE_ESTIMATE;
const MIN_WINDOW_WIDTH: u32 = 480;
const MIN_WINDOW_HEIGHT: u32 = 360;

pub const INITIAL_WINDOW_HEIGHT: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InfoTab {
    #[default]
    Media,
    Files,
    Links,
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
    pub(crate) applied_scroll_offset: f32,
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
    pub(crate) media_viewer_open: bool,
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
            message_scroll: VirtualList::fixed(
                0,
                MESSAGE_ROW_HEIGHT,
                520.0,
                DEFAULT_MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            applied_scroll_offset: 0.0,
            last_chat: None,
            last_first_message: None,
            last_screen: None,
            window_height: INITIAL_WINDOW_HEIGHT,
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Media,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            media_viewer_open: false,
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

    pub fn subscription(&self) -> Subscription<Message> {
        let tick = iced::time::every(TICK_INTERVAL).map(|_| Message::Tick);
        let window = iced::window::events().map(|(_, event)| match event {
            iced::window::Event::Resized(size) => {
                Message::WindowResized(size.width.round() as u32, size.height.round() as u32)
            }
            iced::window::Event::CloseRequested => Message::CloseRequested,
            _ => Message::Noop,
        });
        let keys = iced::keyboard::listen().map(|event| match event {
            KeyEvent::KeyPressed {
                key: Key::Named(Named::Escape),
                ..
            } => Message::EscapePressed,
            _ => Message::Noop,
        });
        let os_theme = iced::system::theme_changes().map(|mode| match mode {
            iced::theme::Mode::Dark => Message::OsThemeChanged(SystemTheme::Dark),
            _ => Message::OsThemeChanged(SystemTheme::Light),
        });
        Subscription::batch([tick, window, keys, os_theme])
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        view(self)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Booted(shared) => {
                self.app = take_app(&shared);
                self.runtime_starting = false;
                self.after_app_change()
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
            Message::SwitchExistingAccount => self.run_in_place(|app| {
                iced::futures::executor::block_on(tasks::switch_existing_account(app))
            }),
            Message::LockedSubmit => self.locked_submit(),
            Message::ChooseFolder(folder_id) => self.run_in_place(|app| {
                iced::futures::executor::block_on(tasks::select_folder(app, folder_id))
            }),
            Message::RefreshChats => self
                .run_in_place(|app| iced::futures::executor::block_on(tasks::refresh_chats(app))),
            Message::OpenChat(peer_id) => self.run_in_place(|app| {
                iced::futures::executor::block_on(tasks::open_chat(app, peer_id))
            }),
            Message::LoadOlder => {
                self.run_in_place(|app| iced::futures::executor::block_on(tasks::load_older(app)))
            }
            Message::SendComposer => self
                .run_in_place(|app| iced::futures::executor::block_on(tasks::send_composer(app))),
            Message::DownloadMedia(message_id) => self.run_in_place(|app| {
                iced::futures::executor::block_on(tasks::download_media(app, message_id))
            }),
            Message::ConfirmClearCache => self.run_in_place(|app| {
                iced::futures::executor::block_on(tasks::confirm_clear_cache(app))
            }),
            Message::LogoutConfirm => {
                let clear = self
                    .app
                    .as_ref()
                    .is_some_and(|app| app.logout.clear_local_data);
                self.run_in_place(|app| {
                    iced::futures::executor::block_on(tasks::confirm_logout(app, clear))
                })
            }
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
            other => self.handle_sync_message(other),
        }
    }

    fn run_in_place<F>(&mut self, action: F) -> Task<Message>
    where
        F: FnOnce(&mut App) -> Option<MessageKey>,
    {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let error = action(app);
        self.status_error = error;
        self.after_app_change()
    }

    fn tick(&mut self) -> Task<Message> {
        let now = Instant::now();
        let now_unix = tgx_core::session::unix_timestamp() as i64;
        let mut events_seen = false;
        let mut screen_changed = false;
        let mut qr_command = None;
        let mut stream_commands = Vec::new();
        if let Some(app) = self.app.as_mut() {
            app.tick_main();
            app.auth.tick_flood();
            app.tick_passcode(now);
            let _ = app.tick_toasts(now);
            if app.screen == Screen::Auth && app.runtime.is_some() {
                match app.auth.tick_qr(now_unix) {
                    tgx_desktop::auth::QrTickAction::Poll => {
                        qr_command = Some(Command::PollQrLogin);
                    }
                    tgx_desktop::auth::QrTickAction::RefreshExpired => {
                        qr_command = Some(Command::RequestQrLogin);
                    }
                    tgx_desktop::auth::QrTickAction::None => {}
                }
            }

            loop {
                match iced::futures::executor::block_on(app.poll_event()) {
                    Ok(Some(commands)) => {
                        events_seen = true;
                        for command in commands {
                            let _ = iced::futures::executor::block_on(app.send_command(command));
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
            for chunk in std::mem::take(&mut app.main.incoming_stream_chunks) {
                let next_offsets = self.player.on_stream_chunk(
                    chunk.peer_id,
                    chunk.message_id,
                    chunk.offset,
                    chunk.bytes,
                    chunk.total_size,
                    chunk.eof,
                );
                for next_offset in next_offsets {
                    stream_commands.push(Command::StreamMediaChunk {
                        peer_id: chunk.peer_id,
                        message_id: chunk.message_id,
                        offset: next_offset,
                        limit: tgx_core::api::raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE as u32,
                    });
                }
            }
            let _ = iced::futures::executor::block_on(app.tick_composer_draft(now));
            let _ = iced::futures::executor::block_on(app.run_message_search_tick(now));
            screen_changed = self.last_screen != Some(app.screen);
        }
        self.player.poll();
        if !stream_commands.is_empty() {
            let tasks: Vec<Task<Message>> = stream_commands
                .into_iter()
                .map(|cmd| self.dispatch_command(cmd))
                .collect();
            return Task::batch(tasks);
        }
        if let Some(command) = qr_command {
            return self.launch_auth_command(command);
        }
        if screen_changed {
            return self.after_app_change();
        }
        if events_seen {
            self.sync_message_scroll();
            return self.message_scroll_task();
        }
        Task::none()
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
        let command_task = Task::batch(
            main_commands
                .into_iter()
                .map(|command| self.dispatch_command(command)),
        );
        let runtime_task = self.ensure_runtime(next_screen);
        let scroll_task = self.message_scroll_task();
        Task::batch([command_task, runtime_task, scroll_task])
    }

    pub(crate) fn message_scroll_task(&mut self) -> Task<Message> {
        let target = self.message_scroll.scroll_offset();
        if (target - self.applied_scroll_offset).abs() <= 0.5 {
            return Task::none();
        }
        self.applied_scroll_offset = target;
        scroll_to::<Message>(
            tgx_desktop::widgets::virtual_list::id(),
            AbsoluteOffset {
                x: None,
                y: Some(target),
            },
        )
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
        self.runtime_starting = true;
        Task::perform(
            async move { tasks::spawn_grammers_runtime(&config, account_id, session_path, store) },
            Message::RuntimeReady,
        )
    }

    fn sync_message_scroll(&mut self) {
        let Some(app) = self.app.as_ref() else {
            return;
        };
        let items = app.main.message_items();
        let count = items.len();
        let chat = app.main.chat_pane.peer_id;
        let first = first_message_id(&items);
        let viewport = self.message_viewport();
        if self.last_chat != chat {
            self.last_chat = chat;
            self.message_scroll = VirtualList::fixed(
                count,
                MESSAGE_ROW_HEIGHT,
                viewport,
                DEFAULT_MESSAGE_OVERSCAN,
            );
            self.message_scroll.scroll_to_bottom();
        } else if count > self.message_scroll.item_count() {
            let old_count = self.message_scroll.item_count();
            let prepended = self.last_first_message.and_then(|id| {
                items
                    .iter()
                    .position(|item| item.message_ids().contains(&id))
                    .filter(|index| *index > 0)
            });
            if let Some(index) = prepended {
                let inserted = count.saturating_sub(old_count).min(index);
                self.message_scroll.prepend(inserted);
                if self.message_scroll.item_count() != count {
                    self.message_scroll.set_item_count(count);
                }
            } else {
                self.message_scroll.set_item_count(count);
                if app.main.chat_pane.at_bottom {
                    self.message_scroll.scroll_to_bottom();
                }
            }
        } else if count < self.message_scroll.item_count() {
            self.message_scroll.set_item_count(count);
        }
        self.last_first_message = first;
        self.message_scroll.set_viewport_height(viewport);
        self.message_items = items;
    }

    fn chat_viewport(&self) -> f32 {
        (self.window_height.saturating_sub(72)).max(120) as f32
    }

    fn message_viewport(&self) -> f32 {
        (self.window_height.saturating_sub(124)).max(120) as f32
    }

    pub(crate) fn app(&self) -> Option<&App> {
        self.app.as_ref()
    }

    pub(crate) fn message_scroll(&self) -> &VirtualList {
        &self.message_scroll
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

    pub(crate) fn min_window_size() -> (u32, u32) {
        (MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
    }
}

fn first_message_id(items: &[MessageListItem]) -> Option<MessageId> {
    items
        .iter()
        .find_map(|item| item.message_ids().first().copied())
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
mod tests {
    use super::*;
    use tgx_desktop::menu::SettingsSection;
    use tgx_desktop::theme::ThemeMode;

    #[test]
    fn shared_app_slot_is_single_take_and_cloneable() {
        let dir = tempfile::TempDir::new().unwrap();
        let app = App::new_booting(dir.path().join("config.toml"));
        let shared = share(Box::new(app));
        let cloned = shared.clone();
        assert!(take_app(&shared).is_some());
        assert!(take_app(&cloned).is_none());
    }

    #[test]
    fn theme_cycle_matches_persisted_values() {
        assert_eq!(next_theme("system"), "light");
        assert_eq!(next_theme("light"), "dark");
        assert_eq!(next_theme("dark"), "system");
    }

    #[test]
    fn ui_overlays_and_escape_stack_unwinds_in_tdesktop_order() {
        let dir = tempfile::TempDir::new().unwrap();
        let app = App::new_booting(dir.path().join("config.toml"));
        let mut desktop = Desktop {
            app: Some(app),
            paths: DesktopPaths {
                config_path: dir.path().join("config.toml"),
                db_path: dir.path().join("store.db"),
                session_path: dir.path().join("session"),
                cache_root: None,
            },
            message_scroll: VirtualList::fixed(
                0,
                MESSAGE_ROW_HEIGHT,
                520.0,
                DEFAULT_MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            applied_scroll_offset: 0.0,
            last_chat: None,
            last_first_message: None,
            last_screen: None,
            window_height: INITIAL_WINDOW_HEIGHT,
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Media,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            media_viewer_open: false,
        };

        let _ = desktop.update(Message::ToggleDrawer);
        assert!(desktop.app().unwrap().main.menu.open);
        let _ = desktop.update(Message::ToggleNightMode);
        assert_eq!(desktop.app().unwrap().theme.mode(), ThemeMode::Dark);
        let _ = desktop.update(Message::OpenSettingsHome);
        assert!(!desktop.app().unwrap().main.menu.open);
        assert!(desktop.settings_home());
        assert!(desktop.app().unwrap().main.settings.is_some());

        let _ = desktop.update(Message::OpenSettings(SettingsSection::Appearance));
        assert!(!desktop.settings_home());
        let _ = desktop.update(Message::EscapePressed);
        assert!(desktop.settings_home());
        let _ = desktop.update(Message::EscapePressed);
        assert!(desktop.app().unwrap().main.settings.is_none());

        let _ = desktop.update(Message::ToggleInfoPanel);
        assert!(desktop.app().unwrap().main.info_panel.is_some());
        let _ = desktop.update(Message::EscapePressed);
        assert!(desktop.app().unwrap().main.info_panel.is_none());
    }

    #[test]
    fn truncate_line_clamps_multiline_previews() {
        assert_eq!(style::truncate_line("hello\nsecond line", 10), "hello");
        assert_eq!(style::truncate_line("abcdefghij", 6), "abcde…");
    }

    #[test]
    fn boot_with_env_config_skips_config_screen_without_toml() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.complete_boot_with_config(
            Vec::new(),
            false,
            Ok(Some(tgx_core::config::AppConfig {
                telegram_api_id: 123456,
                telegram_api_hash: "0123456789abcdef0123456789abcdef".to_string(),
            })),
        );
        assert_eq!(app.screen, Screen::Intro);
        assert!(app.config.is_some());
    }

    #[test]
    fn connection_changed_before_main_screen_is_preserved() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = Screen::Intro;
        let _ = iced::futures::executor::block_on(app.handle_event(
            tgx_core::api::Event::ConnectionChanged {
                state: tgx_core::api::ConnectionState::Connected,
            },
        ));
        assert_eq!(
            app.main.banner.connection(),
            tgx_core::api::ConnectionState::Connected
        );
        assert_eq!(app.main.banner.message_key(), None);
    }

    #[test]
    fn switching_chat_keeps_app_mounted_without_splash() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut app = App::new_booting(dir.path().join("missing-config.toml"));
        app.screen = Screen::Main;
        let mut desktop = Desktop {
            app: Some(app),
            paths: DesktopPaths {
                config_path: dir.path().join("config.toml"),
                db_path: dir.path().join("store.db"),
                session_path: dir.path().join("session"),
                cache_root: None,
            },
            message_scroll: VirtualList::fixed(
                0,
                MESSAGE_ROW_HEIGHT,
                520.0,
                DEFAULT_MESSAGE_OVERSCAN,
            ),
            message_items: Vec::new(),
            applied_scroll_offset: 0.0,
            last_chat: None,
            last_first_message: None,
            last_screen: Some(Screen::Main),
            window_height: INITIAL_WINDOW_HEIGHT,
            runtime_starting: false,
            status_error: None,
            closing: false,
            drawer_accounts_open: false,
            settings_home: false,
            info_tab: InfoTab::Media,
            player: tgx_desktop::media::MediaPlaybackController::new(),
            media_viewer_open: false,
        };
        let _ = desktop.update(Message::OpenChat(PeerId(42)));
        assert!(desktop.app().is_some());
    }
}
