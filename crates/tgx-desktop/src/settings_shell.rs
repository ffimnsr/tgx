//! App wiring for settings, profile, sessions, notifications, toasts, deep
//! links, and platform services.

use std::path::Path;
use std::time::Instant;

use tgx_core::api::Command;
use tgx_core::model::{MessageId, Peer, PeerId};

use crate::about::AboutInfo;
use crate::app::{App, QuickSettings};
use crate::deep_links::{parse_deep_link, DeepLinkAction, DeepLinkRouteOutcome};
use crate::i18n::MessageKey;
use crate::menu::SettingsSection;
use crate::notifications::DesktopNotification;
use crate::platform::Clipboard;
use crate::settings::{SettingsRowId, StorageSettings};
use crate::theme::ThemeMode;
use crate::toast::ToastAction;

impl App {
    pub fn save_settings(&mut self) -> Result<(), MessageKey> {
        let quick = QuickSettings {
            language: self.intro.language.clone(),
            theme: self.intro.theme.clone(),
            appearance: self.appearance.clone(),
            notifications: self.notification_settings.clone(),
            storage: self.storage.clone(),
        };
        if let Some(parent) = self.quick_settings_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let rendered =
            serde_json::to_string_pretty(&quick).map_err(|_| MessageKey::MainErrorTitle)?;
        let payload = if self.passcode.is_configured() {
            self.passcode
                .encrypt_settings(rendered.as_bytes())
                .map_err(|_| MessageKey::MainErrorTitle)?
        } else {
            rendered.into_bytes()
        };
        std::fs::write(&self.quick_settings_path, payload)
            .map_err(|_| MessageKey::MainErrorTitle)?;
        Ok(())
    }

    pub fn label(&self, key: MessageKey) -> String {
        self.locale_catalog.translate(&self.intro.language, key)
    }

    pub fn set_language(&mut self, locale: &str) -> Result<bool, MessageKey> {
        if !self.locale_catalog.has_locale(locale) {
            return Ok(false);
        }
        self.intro.language = locale.to_string();
        self.save_settings()?;
        Ok(true)
    }

    pub fn reload_locales(&mut self, locales_root: &Path) -> Result<usize, MessageKey> {
        self.locale_catalog
            .reload_from_dir(locales_root)
            .map_err(|_| MessageKey::MainErrorTitle)
    }

    pub fn supported_locales(&self) -> Vec<String> {
        self.locale_catalog.supported_locales()
    }

    pub fn open_settings(&mut self, section: SettingsSection) {
        self.settings_state.open(section);
        self.main.settings = Some(section);
    }

    pub fn settings_back(&mut self) -> bool {
        if self.settings_state.back() {
            self.main.settings = self.settings_state.section;
            return true;
        }
        self.settings_state.close();
        self.main.settings = None;
        false
    }

    pub fn settings_search(&mut self, query: impl Into<String>) {
        self.settings_state.set_query(query);
    }

    pub fn settings_search_results(&self) -> Vec<crate::settings::SettingsSearchResult> {
        self.settings_state.search(&self.settings_state.query)
    }

    pub fn activate_settings_row(
        &mut self,
        row: SettingsRowId,
    ) -> Result<Vec<Command>, MessageKey> {
        match row {
            SettingsRowId::Profile => {
                self.profile = crate::settings::ProfileEditorState::default();
                let mut commands = Vec::new();
                if let Some(peer_id) = self.main.chat_pane.peer_id {
                    if let Some(peer) = self.main.chat_list.peer(peer_id) {
                        self.profile = crate::settings::ProfileEditorState::from_peer(peer);
                    }
                }
                let opener = self.main.focus.overlay_focus();
                self.main
                    .overlays
                    .push(crate::overlay::OverlayKind::ProfileEditor, opener);
                commands.push(Command::LoadSelf);
                Ok(commands)
            }
            SettingsRowId::Sessions => Ok(vec![Command::LoadSessions]),
            SettingsRowId::Theme => {
                let next = match self.appearance.theme_mode() {
                    ThemeMode::System => ThemeMode::Light,
                    ThemeMode::Light => ThemeMode::Dark,
                    ThemeMode::Dark => ThemeMode::System,
                };
                self.set_theme_mode(next)?;
                Ok(Vec::new())
            }
            SettingsRowId::Accent => {
                let next = match self.appearance.accent {
                    None => Some(0x2563EB),
                    Some(0x2563EB) => Some(0x10B981),
                    _ => None,
                };
                self.set_accent(next)?;
                Ok(Vec::new())
            }
            SettingsRowId::Wallpaper => {
                let next = if self.appearance.wallpaper.is_some() {
                    None
                } else {
                    Some("default".into())
                };
                self.set_wallpaper(next)?;
                Ok(Vec::new())
            }
            SettingsRowId::FontScale => {
                let next = if self.appearance.font_scale_percent >= 125 {
                    100
                } else {
                    self.appearance.font_scale_percent + 10
                };
                self.set_font_scale_percent(next)?;
                Ok(Vec::new())
            }
            SettingsRowId::Notifications => {
                self.set_notifications_enabled(!self.notification_settings.enabled)?;
                Ok(Vec::new())
            }
            SettingsRowId::Mute => {
                self.set_notifications_muted(!self.notification_settings.muted)?;
                Ok(Vec::new())
            }
            SettingsRowId::Passcode => {
                self.passcode_entry.open();
                let opener = self.main.focus.overlay_focus();
                self.main
                    .overlays
                    .push(crate::overlay::OverlayKind::PasscodeSetup, opener);
                Ok(Vec::new())
            }
            SettingsRowId::Cache => {
                self.settings_state.status = Some(MessageKey::SettingsRowCache);
                let opener = self.main.focus.overlay_focus();
                self.main
                    .overlays
                    .push(crate::overlay::OverlayKind::ConfirmClearCache, opener);
                Ok(Vec::new())
            }
            SettingsRowId::DownloadDir => Ok(Vec::new()),
            SettingsRowId::Retention => Ok(Vec::new()),
            SettingsRowId::Language => {
                let locales = self.supported_locales();
                let next = locales
                    .iter()
                    .find(|locale| *locale != &self.intro.language)
                    .cloned()
                    .unwrap_or_else(|| "en".into());
                self.set_language(&next)?;
                Ok(Vec::new())
            }
            SettingsRowId::NetworkDeferred => {
                self.settings_state.status = Some(MessageKey::SettingsRowNetworkDeferred);
                Ok(Vec::new())
            }
            SettingsRowId::About => {
                let opener = self.main.focus.overlay_focus();
                self.main
                    .overlays
                    .push(crate::overlay::OverlayKind::About, opener);
                Ok(Vec::new())
            }
        }
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) -> Result<(), MessageKey> {
        self.appearance.set_theme(mode);
        self.intro.theme = mode.as_str().to_string();
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_accent(&mut self, accent: Option<u32>) -> Result<(), MessageKey> {
        self.appearance.set_accent(accent);
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_wallpaper(&mut self, wallpaper: Option<String>) -> Result<(), MessageKey> {
        self.appearance.set_wallpaper(wallpaper);
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) -> Result<(), MessageKey> {
        self.appearance.reduced_motion = reduced;
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_right_to_left(&mut self, rtl: bool) -> Result<(), MessageKey> {
        self.appearance.right_to_left = rtl;
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_font_scale_percent(&mut self, percent: u32) -> Result<(), MessageKey> {
        self.appearance.set_font_scale_percent(percent);
        self.appearance.apply(&mut self.theme);
        self.save_settings()
    }

    pub fn set_notifications_enabled(&mut self, enabled: bool) -> Result<(), MessageKey> {
        self.notification_settings.enabled = enabled;
        self.notification_dispatcher
            .set_settings(self.notification_settings.clone());
        self.save_settings()
    }

    pub fn set_notifications_previews(&mut self, previews: bool) -> Result<(), MessageKey> {
        self.notification_settings.previews = previews;
        self.notification_dispatcher
            .set_settings(self.notification_settings.clone());
        self.save_settings()
    }

    pub fn set_notifications_sound(&mut self, sound: bool) -> Result<(), MessageKey> {
        self.notification_settings.sound = sound;
        self.notification_dispatcher
            .set_settings(self.notification_settings.clone());
        self.save_settings()
    }

    pub fn set_notifications_muted(&mut self, muted: bool) -> Result<(), MessageKey> {
        self.notification_settings.muted = muted;
        self.notification_dispatcher
            .set_settings(self.notification_settings.clone());
        self.save_settings()
    }

    pub fn preview_notification(&mut self) -> Option<DesktopNotification> {
        self.notification_dispatcher.preview()
    }

    pub fn dispatch_notification(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        title: impl Into<String>,
        body: impl Into<String>,
        chat_muted: bool,
    ) -> Option<DesktopNotification> {
        let active_peer = if self.screen == crate::app::Screen::Main {
            self.main.chat_pane.peer_id
        } else {
            None
        };
        let title = title.into();
        let body = body.into();
        self.notification_dispatcher.dispatch(
            active_peer,
            crate::notifications::NotificationRequest {
                peer_id,
                message_id,
                title: &title,
                body: &body,
                chat_muted,
            },
        )
    }

    pub fn set_storage_settings(&mut self, settings: StorageSettings) -> Result<(), MessageKey> {
        self.storage = settings;
        self.set_media_cache_limit(self.storage.cache_limit_bytes);
        self.save_settings()
    }

    pub fn set_download_dir(&mut self, path: impl Into<String>) -> Result<(), MessageKey> {
        self.storage.set_download_dir(path);
        self.save_settings()
    }

    pub fn set_cache_retention_days(&mut self, days: u32) -> Result<(), MessageKey> {
        self.storage.set_retention_days(days);
        self.save_settings()
    }

    pub fn set_storage_cache_limit(&mut self, bytes: u64) -> Result<(), MessageKey> {
        self.storage.set_cache_limit_bytes(bytes);
        self.set_media_cache_limit(bytes);
        self.save_settings()
    }

    pub fn profile_from_peer(&mut self, peer: &Peer) {
        self.profile = crate::settings::ProfileEditorState::from_peer(peer);
    }

    pub fn submit_profile(&mut self) -> Result<Command, MessageKey> {
        let command = self.profile.command()?;
        self.profile.mark_saving();
        Ok(command)
    }

    pub fn request_terminate_session(&mut self, session_id: impl Into<String>) {
        self.pending_session_termination = Some(session_id.into());
    }

    pub fn cancel_terminate_session(&mut self) {
        self.pending_session_termination = None;
    }

    pub fn confirm_terminate_session(&mut self) -> Result<Command, MessageKey> {
        let session_id = self
            .pending_session_termination
            .take()
            .ok_or(MessageKey::MainErrorTitle)?;
        Ok(Command::TerminateSession { session_id })
    }

    pub fn about_info(&self) -> AboutInfo {
        AboutInfo::current(self.session_path.as_deref().and_then(Path::parent))
    }

    pub fn push_toast(
        &mut self,
        message: MessageKey,
        action: Option<ToastAction>,
        now: Instant,
    ) -> u64 {
        self.toasts.push(message, action, now)
    }

    pub fn tick_toasts(&mut self, now: Instant) -> Vec<u64> {
        self.toasts.tick(now)
    }

    pub fn dismiss_toast(&mut self, id: u64) -> Option<crate::toast::Toast> {
        self.toasts.dismiss(id)
    }

    pub fn toast_action(&mut self, id: u64) -> Option<ToastAction> {
        self.toasts.take_action(id)
    }

    pub fn route_deep_link(&mut self, input: &str) -> DeepLinkRouteOutcome {
        let action = parse_deep_link(input);
        match &action {
            DeepLinkAction::ExternalUrl { .. } => {
                if let DeepLinkAction::ExternalUrl { url, .. } = &action {
                    self.pending_external_link = Some(url.clone());
                }
                self.deep_link_notice = None;
                DeepLinkRouteOutcome {
                    action,
                    navigated: false,
                    requires_confirmation: true,
                }
            }
            DeepLinkAction::Unsupported { .. } => {
                self.deep_link_notice = Some(MessageKey::SettingsDeepLinkUnsupported);
                DeepLinkRouteOutcome {
                    action,
                    navigated: false,
                    requires_confirmation: false,
                }
            }
            DeepLinkAction::OpenChat { username, peer_id } => {
                let resolved = self.resolve_deep_link_peer(username.as_deref(), *peer_id);
                let navigated = resolved.is_some();
                if let Some(peer_id) = resolved {
                    self.main.open_chat(peer_id);
                }
                DeepLinkRouteOutcome {
                    action,
                    navigated,
                    requires_confirmation: false,
                }
            }
            DeepLinkAction::OpenMessage {
                username,
                peer_id,
                message_id,
            } => {
                let resolved = self.resolve_deep_link_peer(username.as_deref(), *peer_id);
                let navigated = resolved.is_some();
                if let Some(peer_id) = resolved {
                    self.main.open_chat(peer_id);
                    let _ = self.main.jump_to_message(*message_id);
                }
                DeepLinkRouteOutcome {
                    action,
                    navigated,
                    requires_confirmation: false,
                }
            }
            DeepLinkAction::Join { .. } => {
                self.deep_link_notice = Some(MessageKey::SettingsDeepLinkUnsupported);
                DeepLinkRouteOutcome {
                    action,
                    navigated: false,
                    requires_confirmation: false,
                }
            }
        }
    }

    pub(crate) fn resolve_deep_link_peer(
        &self,
        username: Option<&str>,
        peer_id: Option<PeerId>,
    ) -> Option<PeerId> {
        if let Some(peer_id) = peer_id {
            if self.main.chat_list.dialog(peer_id).is_some() {
                return Some(peer_id);
            }
        }
        if let Some(username) = username {
            return self
                .main
                .chat_list
                .peer_ids()
                .iter()
                .copied()
                .find(|peer_id| {
                    self.main
                        .chat_list
                        .peer(*peer_id)
                        .and_then(|peer| peer.username.as_deref())
                        .is_some_and(|value| value.eq_ignore_ascii_case(username))
                });
        }
        None
    }

    pub fn confirm_external_link(&mut self) -> Option<String> {
        self.pending_external_link.take()
    }

    pub fn cancel_external_link(&mut self) {
        self.pending_external_link = None;
    }

    pub fn pick_attachment_files(&mut self) -> Result<usize, MessageKey> {
        let paths = crate::platform::FileDialog::pick_files(&mut self.platform.file_dialog);
        self.main.composer.paste_files(paths)
    }

    pub fn queue_file_dialog_picks(&mut self, paths: Vec<std::path::PathBuf>) {
        self.platform.file_dialog.queue_picks(paths);
    }

    pub fn queue_save_dialog_path(&mut self, path: Option<std::path::PathBuf>) {
        self.platform.file_dialog.queue_save(path);
    }

    pub fn save_dialog_path(&mut self, suggested_name: &str) -> Option<std::path::PathBuf> {
        crate::platform::FileDialog::save_file(&mut self.platform.file_dialog, suggested_name)
    }

    pub fn copy_text(&mut self, text: impl Into<String>) {
        self.platform.clipboard.set_text(text.into());
    }

    pub fn paste_text(&mut self, now: Instant) -> bool {
        let Some(text) = self.platform.clipboard.get_text() else {
            return false;
        };
        self.main.composer.paste_text(&text, now)
    }

    pub fn copy_media_paths(&mut self, paths: Vec<std::path::PathBuf>) {
        self.platform.clipboard.set_file_paths(paths);
    }

    pub fn paste_files(&mut self) -> Result<usize, MessageKey> {
        let paths = self.platform.clipboard.get_file_paths();
        self.main.composer.paste_files(paths)
    }

    pub fn seed_clipboard_text(&mut self, text: impl Into<String>) {
        self.platform.clipboard.seed_text(text);
    }

    pub fn seed_clipboard_files(&mut self, paths: Vec<std::path::PathBuf>) {
        self.platform.clipboard.seed_files(paths);
    }
}
