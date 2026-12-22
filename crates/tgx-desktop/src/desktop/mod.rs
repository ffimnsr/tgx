//! Desktop shell state, runtime wiring, and async action bridge.

mod style;
mod view;
mod views_auth;
mod views_main;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::widget::operation::scroll_to;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Subscription, Task, Theme};

use tgx_core::api::{ApiError, Command, ConnectionState, RequestId};
use tgx_core::config::{load_config, AppConfig};
use tgx_core::model::{AccountId, FolderId, MessageId, PeerId};
use tgx_core::session::{resolve_config_path, resolve_session_path, SessionOptions};
use tgx_runtime::{spawn_runtime, GrammersBackend, RuntimeConfig, RuntimeHandle};
use tgx_store::actor::{spawn_store_actor, StoreHandle, DEFAULT_CAPACITY};
use tgx_store::paths::{database_path, media_cache_dir};

use tgx_desktop::error_boundary::{RecoveryAction, StartupFailure};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::message_list::{
    MessageListItem, VirtualList, DEFAULT_MESSAGE_ESTIMATE, DEFAULT_MESSAGE_OVERSCAN,
};
use tgx_desktop::{App, KeyAction, Screen};

use view::view;

const TICK_INTERVAL: Duration = Duration::from_millis(50);
const MESSAGE_ROW_HEIGHT: f32 = DEFAULT_MESSAGE_ESTIMATE;
const MIN_WINDOW_WIDTH: u32 = 480;
const MIN_WINDOW_HEIGHT: u32 = 360;

pub const INITIAL_WINDOW_HEIGHT: u32 = 720;

#[derive(Clone)]
struct DesktopPaths {
    config_path: PathBuf,
    db_path: PathBuf,
    session_path: PathBuf,
    cache_root: Option<PathBuf>,
}

type SharedApp = Arc<Mutex<Option<Box<App>>>>;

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

#[derive(Clone)]
pub enum Message {
    Booted(SharedApp),
    AppReturned(SharedApp, Option<MessageKey>),
    RuntimeReady(RuntimeHandle),
    AuthCommandReady(Result<RequestId, ApiError>),
    CommandReady(Result<RequestId, ApiError>),
    Tick,
    Noop,
    WindowResized(u32, u32),
    CloseRequested,
    Exit,
    ConfigApiId(String),
    ConfigApiHash(String),
    SaveConfig,
    IntroContinue,
    CycleTheme,
    CycleLanguage,
    PhoneInput(String),
    CodeInput(String),
    PasswordInput(String),
    SubmitAuth,
    ResendCode,
    AuthBack,
    SwitchExistingAccount,
    LockedInput(String),
    LockedSubmit,
    ChooseFolder(Option<FolderId>),
    ChatSearch(String),
    RefreshChats,
    OpenChat(PeerId),
    ChatListScrolled(f32, f32),
    ScrollMessages(f32),
    MainBack,
    LoadOlder,
    ComposerInput(String),
    SendComposer,
    OpenSettings(SettingsSection),
    SettingsBack,
    LogoutPrompt,
    LogoutCancel,
    LogoutToggleClearData,
    LogoutConfirm,
    RecoverRetry,
    RecoverClearCache,
}

pub struct Desktop {
    app: Option<App>,
    paths: DesktopPaths,
    message_scroll: VirtualList,
    message_items: Vec<MessageListItem>,
    applied_scroll_offset: f32,
    last_chat: Option<PeerId>,
    last_first_message: Option<MessageId>,
    last_screen: Option<Screen>,
    window_height: u32,
    runtime_starting: bool,
    status_error: Option<MessageKey>,
    closing: bool,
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
        };
        let task = Task::perform(bootstrap(Box::new(app), paths), |app| {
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
        Subscription::batch([tick, window])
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
            Message::SubmitAuth => self.submit_auth(),
            Message::CodeInput(value) => self.code_input(value),
            Message::ResendCode => self.resend_code(),
            Message::AuthBack => self.auth_back(),
            Message::SwitchExistingAccount => match self.app.take() {
                Some(app) => Task::perform(switch_existing_account(Box::new(app)), map_app_result),
                None => Task::none(),
            },
            Message::LockedSubmit => self.locked_submit(),
            Message::ChooseFolder(folder_id) => match self.app.take() {
                Some(app) => Task::perform(select_folder(Box::new(app), folder_id), map_app_result),
                None => Task::none(),
            },
            Message::RefreshChats => match self.app.take() {
                Some(app) => Task::perform(refresh_chats(Box::new(app)), map_app_result),
                None => Task::none(),
            },
            Message::OpenChat(peer_id) => match self.app.take() {
                Some(app) => Task::perform(open_chat(Box::new(app), peer_id), map_app_result),
                None => Task::none(),
            },
            Message::LoadOlder => match self.app.take() {
                Some(app) => Task::perform(load_older(Box::new(app)), map_app_result),
                None => Task::none(),
            },
            Message::SendComposer => match self.app.take() {
                Some(app) => Task::perform(send_composer(Box::new(app)), map_app_result),
                None => Task::none(),
            },
            Message::LogoutConfirm => {
                let clear = self
                    .app
                    .as_ref()
                    .is_some_and(|app| app.logout.clear_local_data);
                match self.app.take() {
                    Some(app) => {
                        Task::perform(confirm_logout(Box::new(app), clear), map_app_result)
                    }
                    None => Task::none(),
                }
            }
            Message::RecoverRetry => match self.app.take() {
                Some(app) => {
                    self.runtime_starting = false;
                    Task::perform(bootstrap(Box::new(app), self.paths.clone()), |app| {
                        Message::Booted(share(app))
                    })
                }
                None => Task::none(),
            },
            Message::RecoverClearCache => match self.app.take() {
                Some(app) => Task::perform(clear_cache_recovery(Box::new(app)), map_app_result),
                None => Task::none(),
            },
            other => self.sync_message(other),
        }
    }

    fn sync_message(&mut self, message: Message) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        match message {
            Message::ConfigApiId(value) => app.config_form.api_id = value,
            Message::ConfigApiHash(value) => app.config_form.api_hash = value,
            Message::IntroContinue => {
                app.start_phone();
                self.status_error = None;
            }
            Message::CycleTheme => {
                let next = next_theme(&app.intro.theme);
                let language = app.intro.language.clone();
                app.set_quick_settings(&language, next);
            }
            Message::CycleLanguage => {
                let next = next_language(app);
                let theme = app.intro.theme.clone();
                app.set_quick_settings(&next, &theme);
            }
            Message::PhoneInput(value) => app.set_phone_input(value),
            Message::PasswordInput(value) => app.auth.password = value,
            Message::LockedInput(value) => app.passcode.entry = value,
            Message::ChatSearch(value) => {
                let _ = app.set_search_query(value, Instant::now());
            }
            Message::ChatListScrolled(offset, viewport) => {
                app.main.chat_list.set_scroll_offset(offset);
                app.main.chat_list.set_viewport(viewport);
            }
            Message::ScrollMessages(offset) => {
                self.message_scroll.set_scroll_offset(offset);
                self.applied_scroll_offset = self.message_scroll.scroll_offset();
            }
            Message::MainBack => {
                if app.main.back() {
                    self.status_error = None;
                }
            }
            Message::ComposerInput(value) => {
                if let Some(command) = app.set_composer_text(value, Instant::now()) {
                    return self.dispatch_command(command);
                }
            }
            Message::OpenSettings(section) => app.open_settings(section),
            Message::SettingsBack => {
                app.settings_back();
            }
            Message::LogoutPrompt => app.request_logout(),
            Message::LogoutCancel => app.cancel_logout(),
            Message::LogoutToggleClearData => app.toggle_clear_local_data(),
            _ => {}
        }
        Task::none()
    }

    fn tick(&mut self) -> Task<Message> {
        let now = Instant::now();
        let mut events_seen = false;
        if let Some(app) = self.app.as_mut() {
            app.tick_main();
            app.auth.tick_flood();
            app.tick_passcode(now);
            let _ = app.tick_toasts(now);

            // Runtime event handling only touches in-memory channels and the
            // dedicated store actor thread, so it is safe to drain synchronously
            // from the update loop without waiting on network I/O.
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
            let _ = iced::futures::executor::block_on(app.tick_composer_draft(now));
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

    fn dispatch_command(&self, command: Command) -> Task<Message> {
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
                main_commands = app.initialize_main();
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

    fn message_scroll_task(&mut self) -> Task<Message> {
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
            async move { spawn_grammers_runtime(&config, account_id, session_path, store) },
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
        (self.window_height.saturating_sub(150)).max(120) as f32
    }

    fn message_viewport(&self) -> f32 {
        (self.window_height.saturating_sub(190)).max(120) as f32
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

    pub(crate) fn min_window_size() -> (u32, u32) {
        (MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
    }
}

async fn bootstrap(mut app: Box<App>, paths: DesktopPaths) -> Box<App> {
    app.set_session_path(paths.session_path.clone());
    if let Some(cache_root) = paths.cache_root.clone() {
        app.set_cache_root(cache_root);
    }

    let store = match spawn_store_actor(&paths.db_path, DEFAULT_CAPACITY) {
        Ok(store) => store,
        Err(error) => {
            app.complete_boot(Vec::new(), false);
            app.enter_recovery(StartupFailure::StoreOpen {
                detail: error.to_string(),
            });
            return app;
        }
    };
    app.attach_store(store.clone());
    let accounts = match store.list_accounts().await {
        Ok(accounts) => accounts,
        Err(error) => {
            app.complete_boot(Vec::new(), false);
            app.enter_recovery(StartupFailure::StoreOpen {
                detail: error.to_string(),
            });
            return app;
        }
    };
    let config = load_config(&paths.config_path).ok().flatten();
    let active_id = accounts
        .iter()
        .find(|account| account.is_active)
        .map(|account| AccountId(account.account_id.to_string()));
    let authorized = config.is_some() && active_id.is_some() && paths.session_path.exists();
    app.complete_boot(accounts, authorized);

    if let Some(config) = config {
        let account_id = active_id.unwrap_or_else(|| AccountId("0".to_string()));
        let runtime = spawn_grammers_runtime(
            &config,
            account_id,
            paths.session_path.clone(),
            Some(store.clone()),
        );
        app.attach_runtime(runtime);
    }

    if app.screen == Screen::Main {
        let _ = app.load_cached_chat_list().await;
        let mut commands = app.initialize_main();
        commands.push(Command::LoadSelf);
        for command in commands {
            let _ = app.send_command(command).await;
        }
    }
    app
}

fn spawn_grammers_runtime(
    config: &AppConfig,
    account_id: AccountId,
    session_path: PathBuf,
    store: Option<StoreHandle>,
) -> RuntimeHandle {
    let backend = GrammersBackend::new(
        account_id.clone(),
        config.telegram_api_id,
        config.telegram_api_hash.clone(),
        session_path,
        SessionOptions::default(),
    );
    spawn_runtime(backend, store, RuntimeConfig::new(account_id))
}

async fn open_chat(mut app: Box<App>, peer_id: PeerId) -> (Box<App>, Option<MessageKey>) {
    match app.select_chat(peer_id).await {
        Ok(commands) => {
            for command in commands {
                if app.send_command(command).await.is_err() {
                    return (app, Some(MessageKey::MainErrorTitle));
                }
            }
            (app, None)
        }
        Err(key) => (app, Some(key)),
    }
}

async fn send_composer(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    let online = app.main.chat_list.connection() == ConnectionState::Connected;
    let error = app.send_composer(online, Instant::now()).await.err();
    (app, error)
}

async fn select_folder(
    mut app: Box<App>,
    folder_id: Option<FolderId>,
) -> (Box<App>, Option<MessageKey>) {
    match app.select_folder(folder_id).await {
        Ok(command) => {
            if app.send_command(command).await.is_err() {
                (app, Some(MessageKey::MainErrorTitle))
            } else {
                (app, None)
            }
        }
        Err(_) => (app, Some(MessageKey::MainErrorTitle)),
    }
}

async fn refresh_chats(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    let error = app.refresh_chat_list().await.err();
    (app, error)
}

async fn load_older(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    let error = app
        .load_older_history()
        .await
        .err()
        .map(|_| MessageKey::MainErrorTitle);
    (app, error)
}

async fn switch_existing_account(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    if let Some(command) = app.switch_to_existing_account() {
        let _ = app.send_command(command).await;
    }
    let _ = app.load_cached_chat_list().await;
    let mut commands = app.initialize_main();
    commands.push(Command::LoadSelf);
    for command in commands {
        let _ = app.send_command(command).await;
    }
    (app, None)
}

async fn confirm_logout(
    mut app: Box<App>,
    clear_local_data: bool,
) -> (Box<App>, Option<MessageKey>) {
    let error = app
        .confirm_logout(clear_local_data)
        .await
        .err()
        .map(|_| MessageKey::MainErrorTitle);
    (app, error)
}

async fn clear_cache_recovery(mut app: Box<App>) -> (Box<App>, Option<MessageKey>) {
    let error = app
        .recover(RecoveryAction::ClearCache)
        .await
        .err()
        .map(|_| MessageKey::MainErrorTitle);
    (app, error)
}

fn first_message_id(items: &[MessageListItem]) -> Option<MessageId> {
    items
        .iter()
        .find_map(|item| item.message_ids().first().copied())
}

fn next_theme(current: &str) -> &'static str {
    match current {
        "system" => "light",
        "light" => "dark",
        _ => "system",
    }
}

fn next_language(app: &App) -> String {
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
}
