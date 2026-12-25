//! Root app state machine and headless boot/auth wiring.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tgx_core::api::{ApiError, Command, Event, RequestId};
use tgx_core::config::{load_config, write_config, AppConfig};
use tgx_core::model::AccountId;
use tgx_core::session::clear_session;
use tgx_runtime::RuntimeHandle;
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::StoreHandle;

use crate::auth::{AccessibilityChecklist, AuthFlow, AuthScreen, BackOutcome, FocusTarget};
use crate::bookmarks::{BookmarkState, BOOKMARK_FILE_NAME};
use crate::error_boundary::RecoveryScreen;
use crate::i18n::{LocaleCatalog, MessageKey};
use crate::local_folders::{LocalFoldersState, LOCAL_FOLDER_FILE_NAME};
use crate::main_state::MainState;
use crate::media::MediaCache;
use crate::notifications::{FakeNotificationBackend, NotificationDispatcher, NotificationSettings};
use crate::passcode::PasscodeState;
use crate::platform::PlatformServices;
use crate::settings::{
    AppearanceSettings, PasscodeEntryState, ProfileEditorState, SettingsState, StorageSettings,
};
use crate::theme::{SystemTheme, ThemeState};
use crate::toast::ToastQueue;
use crate::validation::{validate_api_credentials, validate_phone};
use crate::window::WindowState;
use crate::windows::WindowRole;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Boot,
    Config,
    Intro,
    Auth,
    Locked,
    Main,
    Recovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootStatus {
    Loading,
    MissingConfig,
    InvalidConfig,
    Ready,
    AutoLogin,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigForm {
    pub api_id: String,
    pub api_hash: String,
    pub error: Option<MessageKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickSettings {
    pub language: String,
    pub theme: String,
    pub appearance: AppearanceSettings,
    pub notifications: NotificationSettings,
    pub storage: StorageSettings,
}

impl Default for QuickSettings {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: "system".to_string(),
            appearance: AppearanceSettings::default(),
            notifications: NotificationSettings::default(),
            storage: StorageSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntroState {
    pub language: String,
    pub theme: String,
    pub qr_deferred: bool,
    pub qr_error: Option<MessageKey>,
}

impl Default for IntroState {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: "system".to_string(),
            qr_deferred: false,
            qr_error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LogoutPrompt {
    pub visible: bool,
    pub clear_local_data: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    Submit,
    Back,
    PasteCode(String),
    Character(char),
    Backspace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewModel {
    pub screen: Screen,
    pub title: MessageKey,
    pub subtitle: Option<MessageKey>,
    pub labels: Vec<MessageKey>,
    pub primary_action: Option<MessageKey>,
    pub error: Option<MessageKey>,
    pub error_args: Vec<(String, String)>,
    pub focus_order: Vec<FocusTarget>,
    pub busy: bool,
    pub qr_deferred: bool,
    pub signup_unsupported: bool,
    pub existing_account: Option<i64>,
    pub flood_seconds: Option<u64>,
    pub password_masked: bool,
    pub code_len: usize,
    pub account_label: Option<String>,
    pub logout_prompt: LogoutPrompt,
}

pub struct App {
    pub screen: Screen,
    pub boot_status: BootStatus,
    pub config_path: PathBuf,
    pub quick_settings_path: PathBuf,
    pub passcode_path: PathBuf,
    pub passcode: PasscodeState,
    pub screen_after_unlock: Option<Screen>,
    pub account_manager: Option<tgx_runtime::AccountManager>,
    pub account_switcher: crate::accounts::AccountSwitcherState,
    pub boot_started_at: std::time::Instant,
    pub first_cached_paint_at: Option<std::time::Instant>,
    pub config: Option<AppConfig>,
    pub config_form: ConfigForm,
    pub intro: IntroState,
    pub auth: AuthFlow,
    pub runtime: Option<RuntimeHandle>,
    pub store: Option<StoreHandle>,
    pub accounts: Vec<AccountRecord>,
    pub active_account: Option<AccountId>,
    pub session_path: Option<PathBuf>,
    pub session_revoked_notice: bool,
    pub logout: LogoutPrompt,
    pub last_request_id: Option<RequestId>,
    pub main: MainState,
    pub theme: ThemeState,
    pub window: WindowState,
    pub window_role: WindowRole,
    pub window_state_path: PathBuf,
    pub recovery: Option<RecoveryScreen>,
    pub should_quit: bool,
    pub cache_root: Option<PathBuf>,
    pub media_cache: Option<MediaCache>,
    pub settings_state: SettingsState,
    pub profile: ProfileEditorState,
    pub appearance: AppearanceSettings,
    pub notification_settings: NotificationSettings,
    pub notification_dispatcher: NotificationDispatcher<FakeNotificationBackend>,
    pub storage: StorageSettings,
    pub bookmarks: BookmarkState,
    pub local_folders: LocalFoldersState,
    pub locale_catalog: LocaleCatalog,
    pub toasts: ToastQueue,
    pub platform: PlatformServices,
    pub sessions: Vec<String>,
    pub pending_session_termination: Option<String>,
    pub passcode_entry: PasscodeEntryState,
    pub self_peer: Option<tgx_core::model::Peer>,
    pub pending_external_link: Option<String>,
    pub pending_link_resolution: Option<crate::message_links::PendingLinkResolution>,
    pub deep_link_notice: Option<MessageKey>,
}

impl App {
    /// Start in the boot screen; call [`Self::complete_boot`] to transition.
    pub fn new_booting(config_path: PathBuf) -> Self {
        let boot_started_at = std::time::Instant::now();
        let quick_settings_path = config_path.with_file_name("ui-settings.json");
        let window_state_path = config_path.with_file_name("window-state.json");
        let passcode_path = config_path.with_file_name("passcode.json");
        let passcode = PasscodeState::load(&passcode_path);
        let quick = if passcode.is_configured() {
            QuickSettings::default()
        } else {
            fs::read_to_string(&quick_settings_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<QuickSettings>(&raw).ok())
                .unwrap_or_default()
        };
        let window = WindowState::load(&window_state_path);
        let bookmarks = BookmarkState::load(config_path.with_file_name(BOOKMARK_FILE_NAME));
        let local_folders =
            LocalFoldersState::load(config_path.with_file_name(LOCAL_FOLDER_FILE_NAME));
        let mut theme = ThemeState::from_quick_settings(&quick.theme, SystemTheme::default());
        quick.appearance.apply(&mut theme);
        let main = MainState::new(window.width);
        let notification_dispatcher = NotificationDispatcher::new(
            quick.notifications.clone(),
            FakeNotificationBackend::new(),
        );
        Self {
            screen: Screen::Boot,
            boot_status: BootStatus::Loading,
            config_path,
            quick_settings_path,
            passcode_path,
            passcode,
            screen_after_unlock: None,
            account_manager: None,
            account_switcher: crate::accounts::AccountSwitcherState::new(),
            boot_started_at,
            first_cached_paint_at: None,
            config: None,
            config_form: ConfigForm::default(),
            intro: IntroState {
                language: quick.language,
                theme: quick.theme,
                qr_deferred: false,
                qr_error: None,
            },
            auth: AuthFlow::new(),
            runtime: None,
            store: None,
            accounts: Vec::new(),
            active_account: None,
            session_path: None,
            session_revoked_notice: false,
            logout: LogoutPrompt::default(),
            last_request_id: None,
            main,
            theme,
            window,
            window_role: WindowRole::Main,
            window_state_path,
            recovery: None,
            should_quit: false,
            cache_root: None,
            media_cache: None,
            settings_state: SettingsState::new(),
            profile: ProfileEditorState::default(),
            appearance: quick.appearance,
            notification_settings: quick.notifications,
            notification_dispatcher,
            storage: quick.storage,
            bookmarks,
            local_folders,
            locale_catalog: LocaleCatalog::embedded(),
            toasts: ToastQueue::default(),
            platform: PlatformServices::new(),
            sessions: Vec::new(),
            pending_session_termination: None,
            passcode_entry: PasscodeEntryState::default(),
            self_peer: None,
            pending_external_link: None,
            pending_link_resolution: None,
            deep_link_notice: None,
        }
    }

    /// Boot to Config, Intro, or Main using config/account state.
    pub fn boot(config_path: PathBuf, accounts: Vec<AccountRecord>, authorized: bool) -> Self {
        let mut app = Self::new_booting(config_path);
        app.complete_boot(accounts, authorized);
        app
    }

    pub fn complete_boot(&mut self, accounts: Vec<AccountRecord>, authorized: bool) {
        let loaded = load_config(&self.config_path);
        self.complete_boot_with_config(accounts, authorized, loaded);
    }

    pub fn complete_boot_with_config(
        &mut self,
        accounts: Vec<AccountRecord>,
        authorized: bool,
        loaded: anyhow::Result<Option<AppConfig>>,
    ) {
        self.accounts = accounts;
        let target = match loaded {
            Ok(Some(config)) => {
                self.config = Some(config);
                self.boot_status = BootStatus::Ready;
                let active = self.accounts.iter().find(|account| account.is_active);
                if authorized {
                    if let Some(account) = active {
                        self.active_account = Some(AccountId(account.account_id.to_string()));
                        self.main
                            .chat_pane
                            .set_self_peer_id(tgx_core::model::PeerId(account.account_id));
                        self.boot_status = BootStatus::AutoLogin;
                        Screen::Main
                    } else {
                        Screen::Intro
                    }
                } else {
                    Screen::Intro
                }
            }
            Ok(None) => {
                self.boot_status = BootStatus::MissingConfig;
                self.config_form.error = Some(MessageKey::ConfigMissing);
                Screen::Config
            }
            Err(_) => {
                self.boot_status = BootStatus::InvalidConfig;
                self.config_form.error = Some(MessageKey::ConfigMissing);
                Screen::Config
            }
        };
        if self.active_account.is_some() {
            self.sync_local_folders_to_chat_list();
        }
        self.apply_boot_lock(target);
    }

    pub fn save_config(&mut self, api_id: &str, api_hash: &str) -> Result<(), MessageKey> {
        match validate_api_credentials(api_id, api_hash) {
            Ok(config) => {
                if write_config(&self.config_path, &config).is_err() {
                    self.config_form.error = Some(MessageKey::ConfigMissing);
                    return Err(MessageKey::ConfigMissing);
                }
                self.config = Some(config);
                self.config_form.error = None;
                self.boot_status = BootStatus::Ready;
                self.screen = Screen::Intro;
                Ok(())
            }
            Err(key) => {
                self.config_form.error = Some(key);
                Err(key)
            }
        }
    }

    pub fn set_quick_settings(&mut self, language: &str, theme: &str) {
        self.intro.language = language.to_string();
        self.intro.theme = theme.to_string();
        let mode = crate::theme::ThemeMode::parse(theme);
        self.appearance.set_theme(mode);
        self.appearance.apply(&mut self.theme);
        let _ = self.save_settings();
    }

    pub fn start_qr(&mut self) -> Command {
        self.intro.qr_error = None;
        self.auth = AuthFlow::new();
        self.screen = Screen::Auth;
        self.auth.start_qr()
    }

    pub fn submit_email(&mut self) -> Result<Command, MessageKey> {
        self.auth.submit_email_command()
    }

    pub fn start_phone(&mut self) {
        self.auth = AuthFlow::new();
        self.screen = Screen::Auth;
        self.intro.qr_error = None;
    }

    pub fn set_phone_input(&mut self, input: impl Into<String>) {
        self.auth.set_phone_input(input);
        self.refresh_existing_account();
    }

    fn refresh_existing_account(&mut self) {
        self.auth.existing_account = validate_phone(self.auth.country, &self.auth.phone_input)
            .ok()
            .and_then(|phone| {
                self.accounts
                    .iter()
                    .find(|account| account.phone.as_deref() == Some(phone.as_str()))
                    .map(|account| account.account_id)
            });
    }

    pub fn submit_phone(&mut self) -> Result<Command, MessageKey> {
        match self.auth.submit_phone_command() {
            Ok(command) => {
                self.refresh_existing_account();
                Ok(command)
            }
            Err(key) => {
                self.auth.error = Some(key);
                self.auth.error_args.clear();
                Err(key)
            }
        }
    }

    pub fn submit_code(&mut self) -> Result<Command, MessageKey> {
        match self.auth.submit_code_command() {
            Ok(command) => Ok(command),
            Err(key) => {
                self.auth.error = Some(key);
                Err(key)
            }
        }
    }

    pub fn submit_password(&mut self) -> Result<Command, MessageKey> {
        match self.auth.submit_password_command() {
            Ok(command) => Ok(command),
            Err(key) => {
                self.auth.error = Some(key);
                Err(key)
            }
        }
    }

    pub fn submit_signup(&mut self) -> Result<Command, MessageKey> {
        match self.auth.submit_signup_command() {
            Ok(command) => Ok(command),
            Err(key) => {
                self.auth.error = Some(key);
                Err(key)
            }
        }
    }

    pub fn resend_code(&mut self) -> Result<Command, MessageKey> {
        self.auth.resend_command()
    }

    pub fn switch_to_existing_account(&mut self) -> Option<Command> {
        let account_id = self.auth.existing_account?;
        let account_id = AccountId(account_id.to_string());
        self.active_account = Some(account_id.clone());
        self.sync_local_folders_to_chat_list();
        self.screen = Screen::Main;
        Some(Command::StartAccount { account_id })
    }

    pub fn attach_runtime(&mut self, runtime: RuntimeHandle) {
        self.runtime = Some(runtime);
    }

    pub fn attach_store(&mut self, store: StoreHandle) {
        self.store = Some(store);
    }

    pub fn set_session_path(&mut self, path: PathBuf) {
        self.session_path = Some(path);
    }

    pub async fn send_command(&mut self, command: Command) -> Result<RequestId, ApiError> {
        let runtime = self
            .runtime
            .clone()
            .ok_or_else(|| ApiError::Internal("runtime not attached".to_string()))?;
        let is_auth_request = matches!(
            command,
            Command::RequestLoginCode { .. }
                | Command::SubmitLoginCode { .. }
                | Command::CheckPassword { .. }
                | Command::SignUp { .. }
                | Command::RequestQrLogin
        );
        let request_id = runtime.send(command).await?;
        self.last_request_id = Some(request_id);
        if self.screen == Screen::Auth && is_auth_request {
            self.auth.begin_request(request_id);
        }
        Ok(request_id)
    }

    pub fn go_back(&mut self) -> Option<Command> {
        if self.screen != Screen::Auth {
            return None;
        }
        match self.auth.back() {
            BackOutcome::CancelledRequest { request_id, .. } => {
                if request_id.is_some() {
                    Some(Command::CancelAuth)
                } else {
                    None
                }
            }
            BackOutcome::ExitAuth { request_id } => {
                self.auth = AuthFlow::new();
                self.screen = Screen::Intro;
                request_id.map(|_| Command::CancelAuth)
            }
        }
    }

    pub fn handle_key(&mut self, action: KeyAction) -> Result<Option<Command>, MessageKey> {
        if self.screen == Screen::Locked {
            match action {
                KeyAction::Character(ch) => self.passcode.push_char(ch),
                KeyAction::Backspace => self.passcode.backspace(),
                KeyAction::Submit => {
                    let _ = self.submit_passcode_entry(std::time::Instant::now())?;
                }
                KeyAction::Back | KeyAction::PasteCode(_) => {}
            }
            return Ok(None);
        }
        self.record_user_activity(std::time::Instant::now());
        match action {
            KeyAction::Back => Ok(self.go_back()),
            KeyAction::Submit => self.submit_for_current_screen().map(Some),
            KeyAction::PasteCode(input) => {
                if self.screen != Screen::Auth || self.auth.screen != AuthScreen::Code {
                    return Ok(None);
                }
                let complete = self.auth.paste_code(&input);
                if complete {
                    self.submit_code().map(Some)
                } else {
                    Ok(None)
                }
            }
            KeyAction::Character(ch) => {
                if self.screen != Screen::Auth {
                    return Ok(None);
                }
                match self.auth.screen {
                    AuthScreen::Code => {
                        if self.auth.push_code_char(ch) {
                            self.submit_code().map(Some)
                        } else {
                            Ok(None)
                        }
                    }
                    AuthScreen::Phone => {
                        if ch.is_ascii_digit() || ch == '+' || ch == ' ' {
                            let mut value = self.auth.phone_input.clone();
                            value.push(ch);
                            self.set_phone_input(value);
                        }
                        Ok(None)
                    }
                    AuthScreen::Password => {
                        self.auth.password.push(ch);
                        Ok(None)
                    }
                    _ => Ok(None),
                }
            }
            KeyAction::Backspace => {
                if self.screen == Screen::Auth {
                    match self.auth.screen {
                        AuthScreen::Code => self.auth.backspace_code(),
                        AuthScreen::Phone => {
                            let mut value = self.auth.phone_input.clone();
                            value.pop();
                            self.set_phone_input(value);
                        }
                        AuthScreen::Password => {
                            self.auth.password.pop();
                        }
                        _ => {}
                    }
                }
                Ok(None)
            }
        }
    }

    fn submit_for_current_screen(&mut self) -> Result<Command, MessageKey> {
        match self.auth.screen {
            AuthScreen::Phone => self.submit_phone(),
            AuthScreen::Code => self.submit_code(),
            AuthScreen::Password => self.submit_password(),
            AuthScreen::Signup => self.submit_signup(),
            AuthScreen::Email => self.submit_email(),
            AuthScreen::Qr => Ok(self.auth.start_qr()),
        }
    }

    pub async fn handle_event(&mut self, event: Event) -> Vec<Command> {
        let (event, extra_commands, upserted, removed) = if self.screen == Screen::Main {
            self.reconcile_outbox_event(event)
        } else {
            (event, Vec::new(), Vec::new(), Vec::new())
        };
        let mut commands = if self.screen == Screen::Main {
            self.main.apply_event(&event)
        } else {
            // Keep connection state synchronized even if runtime events arrive
            // while still on Boot/Intro/Auth/Locked screens.
            match &event {
                Event::ConnectionChanged { state } => {
                    self.main.banner.on_connection(*state);
                    self.main.chat_list.set_connection(*state);
                }
                Event::Reconnected { .. } => {
                    self.main.banner.on_reconnected();
                    self.main
                        .chat_list
                        .set_connection(tgx_core::api::ConnectionState::Connected);
                }
                _ => {}
            }
            Vec::new()
        };
        commands.extend(extra_commands);
        if self.screen == Screen::Main {
            if let Event::PeerResolved { username, peer, .. } = &event {
                commands.extend(self.handle_peer_resolved(username, peer.clone()).await);
            }
        }
        if (!upserted.is_empty() || !removed.is_empty())
            && self
                .persist_outbox_reconcile(&upserted, &removed)
                .await
                .is_err()
        {
            self.main.composer.error = Some(MessageKey::MainErrorTitle);
        }
        match event {
            Event::CodeSent { phone, .. } => {
                self.auth.on_code_sent(phone);
                self.screen = Screen::Auth;
            }
            Event::PasswordRequired { hint, .. } => {
                self.auth.on_password_required(hint);
                self.screen = Screen::Auth;
            }
            Event::QrLoginToken {
                url, expires_unix, ..
            } => {
                let now = tgx_core::session::unix_timestamp() as i64;
                self.auth.on_qr_token(url, expires_unix, now);
                self.screen = Screen::Auth;
            }
            Event::EmailRequired { email_pattern, .. } => {
                self.auth.on_email_required(email_pattern);
                self.screen = Screen::Auth;
            }
            Event::EmailCodeSent { email_pattern, .. } => {
                self.auth.on_email_code_sent(email_pattern);
                self.screen = Screen::Auth;
            }
            Event::EmailVerified { email, .. } => {
                self.auth.on_email_verified(email);
                self.screen = Screen::Auth;
            }
            Event::LoginCompleted { account_id, .. } => {
                self.auth.on_login_completed();
                self.persist_login_account(account_id.clone()).await;
                self.active_account = Some(account_id);
                self.screen = Screen::Main;
                self.session_revoked_notice = false;
                return vec![Command::LoadSelf];
            }
            Event::AuthFailed { error, .. } => {
                self.auth.on_auth_failed(&error);
            }
            Event::FloodWaitStarted { seconds, .. } => {
                self.auth.on_flood_wait(seconds);
            }
            Event::SessionRevoked { .. } => {
                self.handle_session_revoked();
            }
            Event::AuthStateChanged {
                state: tgx_core::api::AuthState::LoggedOut,
                ..
            } if self.screen == Screen::Main => {
                self.handle_session_revoked();
            }
            Event::Error { error, .. } if self.screen == Screen::Auth => {
                self.auth.on_auth_failed(&error);
            }
            Event::SessionListUpdated { session_ids, .. } => {
                self.sessions = session_ids;
            }
            Event::SelfUpdated { peer } => {
                self.self_peer = Some(peer.clone());
                self.main.chat_pane.set_self_peer_id(peer.id);
                self.main.chat_list.set_peers(vec![peer.clone()]);
                if self.profile.saving || self.profile.is_dirty() {
                    self.profile.mark_saved(Some(&peer));
                } else {
                    self.profile_from_peer(&peer);
                }
            }
            Event::PeerUpdated { peer } => {
                if self
                    .self_peer
                    .as_ref()
                    .is_some_and(|existing| existing.id == peer.id)
                {
                    self.self_peer = Some(peer);
                }
            }
            Event::MessageUpserted { message } if self.screen == Screen::Main => {
                if !message.outbound && message.service.is_none() {
                    let muted = self
                        .main
                        .chat_list
                        .dialog(message.peer_id)
                        .and_then(|dialog| dialog.mute_until)
                        .is_some_and(|until| until > tgx_core::session::unix_timestamp() as i64);
                    let title = self
                        .main
                        .chat_list
                        .peer(message.peer_id)
                        .map(|peer| peer.display_name.clone())
                        .unwrap_or_else(|| format!("Peer {}", message.peer_id.0));
                    let body = if message.text.is_empty() {
                        "Media".to_string()
                    } else {
                        message.text.clone()
                    };
                    self.dispatch_notification(message.peer_id, message.id, title, body, muted);
                }
            }
            Event::Error { error, .. } if self.screen == Screen::Main => {
                let _ = error;
                self.toasts
                    .push(MessageKey::MainErrorTitle, None, std::time::Instant::now());
                if self.profile.saving {
                    self.profile.mark_error(MessageKey::MainErrorTitle);
                }
            }
            _ => {}
        }
        commands
    }

    pub async fn poll_event(&mut self) -> Result<Option<Vec<Command>>, ApiError> {
        let Some(runtime) = self.runtime.clone() else {
            return Ok(None);
        };
        match runtime.try_recv_event().await? {
            Some(event) => Ok(Some(self.handle_event(event).await)),
            None => Ok(None),
        }
    }

    async fn persist_login_account(&mut self, account_id: AccountId) {
        let numeric_id = account_id.0.parse::<i64>().unwrap_or(1);
        let record = AccountRecord {
            account_id: numeric_id,
            label: format!("Account {}", numeric_id),
            phone: self.auth.normalized_phone.clone(),
            user_id: None,
            is_active: true,
            sort_order: numeric_id,
        };
        if let Some(store) = self.store.clone() {
            let exists = store
                .list_accounts()
                .await
                .map(|accounts| accounts.iter().any(|a| a.account_id == numeric_id))
                .unwrap_or(false);
            if !exists {
                let _ = store.add_account(record.clone()).await;
            }
            let _ = store.activate_account(numeric_id).await;
            if let Ok(accounts) = store.list_accounts().await {
                self.accounts = accounts;
                return;
            }
        }
        if !self
            .accounts
            .iter()
            .any(|account| account.account_id == numeric_id)
        {
            self.accounts.push(record);
        }
    }

    pub(crate) fn handle_session_revoked(&mut self) {
        self.session_revoked_notice = true;
        self.screen = Screen::Auth;
        self.auth.reset_for_relogin();
        self.auth.error = Some(MessageKey::SessionRevoked);
        self.auth.error_args.clear();
    }

    pub fn request_logout(&mut self) {
        self.logout = LogoutPrompt {
            visible: true,
            clear_local_data: false,
        };
    }

    pub fn cancel_logout(&mut self) {
        self.logout.visible = false;
    }

    pub fn toggle_clear_local_data(&mut self) {
        self.logout.clear_local_data = !self.logout.clear_local_data;
    }

    pub async fn confirm_logout(&mut self, clear_local_data: bool) -> Result<(), ApiError> {
        if !self.logout.visible {
            return Ok(());
        }
        let active_id = self.active_account.clone();
        // Clear local data before runtime shutdown closes the store handle.
        if clear_local_data {
            if let Some(store) = self.store.clone() {
                let _ = store.delete_local_data(true).await;
                if let Some(root) = self.cache_root.clone() {
                    let _ = store.clear_cache(root).await;
                }
            }
            if let Some(cache) = &mut self.media_cache {
                cache.clear();
            }
            if let Some(numeric_id) = active_id.as_ref().and_then(|id| id.0.parse::<i64>().ok()) {
                self.accounts
                    .retain(|account| account.account_id != numeric_id);
            }
        }
        if let (Some(runtime), Some(account_id)) = (self.runtime.clone(), active_id.clone()) {
            let _ = runtime.send(Command::LogoutAccount { account_id }).await;
            let _ = runtime.shutdown().await;
        }
        self.runtime = None;
        if let Some(path) = self.session_path.clone() {
            if let Err(error) = clear_session(Path::new(&path)) {
                return Err(ApiError::Storage(error.to_string()));
            }
        }
        if clear_local_data {
            self.active_account = None;
            self.store = None;
            self.session_path = None;
        }
        self.sync_account_switcher();
        self.logout = LogoutPrompt::default();
        self.screen = Screen::Intro;
        self.auth = AuthFlow::new();
        self.session_revoked_notice = false;
        Ok(())
    }

    pub fn accessibility_checklist(&self) -> AccessibilityChecklist {
        self.auth.accessibility_checklist()
    }

    pub fn view_model(&self) -> ViewModel {
        let mut model = ViewModel {
            screen: self.screen,
            title: MessageKey::AppTitle,
            subtitle: None,
            labels: Vec::new(),
            primary_action: None,
            error: None,
            error_args: Vec::new(),
            focus_order: Vec::new(),
            busy: false,
            qr_deferred: self.intro.qr_deferred,
            signup_unsupported: false,
            existing_account: self.auth.existing_account,
            flood_seconds: None,
            password_masked: false,
            code_len: self.auth.code.len(),
            account_label: self.active_account.as_ref().and_then(|active| {
                self.accounts
                    .iter()
                    .find(|account| account.account_id.to_string() == active.0)
                    .map(|account| account.label.clone())
            }),
            logout_prompt: self.logout,
        };
        match self.screen {
            Screen::Boot => {
                model.subtitle = Some(MessageKey::BootLoading);
            }
            Screen::Config => {
                model.title = MessageKey::ConfigTitle;
                model.subtitle = Some(MessageKey::ConfigMissing);
                model.labels = vec![
                    MessageKey::ConfigApiIdLabel,
                    MessageKey::ConfigApiHashLabel,
                    MessageKey::ConfigSave,
                ];
                model.primary_action = Some(MessageKey::ConfigSave);
                model.error = self.config_form.error;
            }
            Screen::Intro => {
                model.title = MessageKey::IntroTitle;
                model.labels = vec![
                    MessageKey::IntroPhone,
                    MessageKey::IntroLanguage,
                    MessageKey::IntroTheme,
                ];
                model.primary_action = Some(MessageKey::IntroPhone);
                model.error = self.intro.qr_error;
            }
            Screen::Locked => {
                model.title = MessageKey::PasswordTitle;
                model.subtitle = Some(MessageKey::PasswordHint);
                model.labels = vec![MessageKey::PasswordLabel, MessageKey::PasswordSubmit];
                model.primary_action = Some(MessageKey::PasswordSubmit);
                model.error = self.passcode.error;
                model.password_masked = true;
            }
            Screen::Main => {}
            Screen::Recovery => {
                model.title = MessageKey::MainErrorTitle;
                model.error = self
                    .recovery
                    .as_ref()
                    .map(|recovery| recovery.failure.title_key());
                model.primary_action = Some(MessageKey::Retry);
                model.labels = self
                    .recovery
                    .as_ref()
                    .map(|recovery| {
                        recovery
                            .actions
                            .iter()
                            .map(|action| action.label_key())
                            .collect()
                    })
                    .unwrap_or_default();
            }
            Screen::Auth => {
                model.busy = self.auth.busy;
                model.error = self.auth.error;
                model.error_args = self.auth.error_args.clone();
                model.focus_order = self.auth.focus_order();
                model.flood_seconds = self.auth.flood_seconds;
                model.signup_unsupported = self.auth.signup_unsupported;
                match self.auth.screen {
                    AuthScreen::Phone => {
                        model.title = MessageKey::PhoneTitle;
                        model.labels = vec![
                            MessageKey::PhoneCountry,
                            MessageKey::PhoneLabel,
                            MessageKey::PhoneContinue,
                        ];
                        model.primary_action = Some(MessageKey::PhoneContinue);
                    }
                    AuthScreen::Code => {
                        model.title = MessageKey::CodeTitle;
                        model.subtitle = Some(MessageKey::CodeSentTo);
                        if let Some(phone) = &self.auth.normalized_phone {
                            model.error_args.push(("phone".to_string(), phone.clone()));
                        }
                        model.labels = vec![
                            MessageKey::CodeLabel,
                            MessageKey::CodeResend,
                            MessageKey::CodeCall,
                            MessageKey::CodeSubmit,
                        ];
                        model.primary_action = Some(MessageKey::CodeSubmit);
                    }
                    AuthScreen::Password => {
                        model.title = MessageKey::PasswordTitle;
                        if let Some(hint) = &self.auth.hint {
                            model.subtitle = Some(MessageKey::PasswordHint);
                            model.error_args.push(("hint".to_string(), hint.clone()));
                        }
                        model.labels = vec![MessageKey::PasswordLabel, MessageKey::PasswordSubmit];
                        model.primary_action = Some(MessageKey::PasswordSubmit);
                        model.password_masked = true;
                    }
                    AuthScreen::Signup => {
                        model.title = MessageKey::SignupTitle;
                        model.labels = vec![
                            MessageKey::SignupFirstName,
                            MessageKey::SignupLastName,
                            MessageKey::SignupUnsupported,
                        ];
                        model.primary_action = Some(MessageKey::SignupUnsupported);
                    }
                    AuthScreen::Email => {
                        model.title = MessageKey::EmailDeferred;
                        model.labels = vec![MessageKey::Back];
                    }
                    AuthScreen::Qr => {
                        model.title = MessageKey::QrDeferred;
                        model.labels = vec![MessageKey::QrFallbackPhone, MessageKey::Back];
                        model.qr_deferred = false;
                    }
                }
            }
        }
        model
    }
}
