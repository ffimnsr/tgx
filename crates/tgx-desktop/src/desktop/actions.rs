//! Synchronous UI state transitions for drawer, settings, info panel, in-chat
//! search, photo viewer, composer helpers, and Escape dismissal.

use std::time::Instant;

use iced::Task;

use tgx_desktop::main_state::InfoPanel;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::search::SearchScope;
use tgx_desktop::theme::{ResolvedTheme, ThemeMode};

use super::{next_language, next_theme, Desktop, Message};

impl Desktop {
    pub(crate) fn handle_sync_message(&mut self, message: Message) -> Task<Message> {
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
            Message::CycleCountry => {
                app.auth.cycle_country();
            }
            Message::OsThemeChanged(system) => {
                let _ = app.on_os_theme_changed(system);
            }
            Message::PhoneInput(value) => app.set_phone_input(value),
            Message::PasswordInput(value) => app.auth.password = value,
            Message::LockedInput(value) => app.passcode.entry = value,
            Message::ChatSearch(value) => {
                let _ = app.set_search_query(value, Instant::now());
            }
            Message::ClearChatSearch => {
                let _ = app.set_search_query(String::new(), Instant::now());
            }
            Message::ReconnectRuntime => {
                app.main
                    .banner
                    .on_connection(tgx_core::api::ConnectionState::Connecting);
                app.main
                    .chat_list
                    .set_connection(tgx_core::api::ConnectionState::Connecting);
                return self.dispatch_command(tgx_core::api::Command::Reconnect);
            }
            Message::ChatListScrolled(offset, viewport) => {
                app.main.chat_list.set_scroll_offset(offset);
                app.main.chat_list.set_viewport(viewport);
            }
            Message::ScrollMessages(offset) => {
                self.message_scroll.set_scroll_offset(offset);
                self.applied_scroll_offset = self.message_scroll.scroll_offset();
                let max_offset = (self.message_scroll.total_height()
                    - self.message_scroll.viewport_height())
                .max(0.0);
                app.main.chat_pane.at_bottom = self.applied_scroll_offset + 24.0 >= max_offset;
            }
            Message::JumpToBottom => {
                let _ = app.jump_to_bottom();
                app.main.chat_pane.at_bottom = true;
                self.message_scroll.scroll_to_bottom();
                return self.message_scroll_task();
            }
            Message::MainBack => {
                if app.main.back() {
                    self.status_error = None;
                }
            }
            Message::ToggleDrawer => {
                if app.main.menu.open {
                    app.main.close_menu();
                } else {
                    app.sync_account_switcher();
                    app.open_app_menu();
                }
            }
            Message::CloseDrawer => {
                app.main.close_menu();
            }
            Message::ToggleDrawerAccounts => {
                self.drawer_accounts_open = !self.drawer_accounts_open;
            }
            Message::ToggleNightMode => {
                let next = match app.theme.resolved() {
                    ResolvedTheme::Dark => ThemeMode::Light,
                    ResolvedTheme::Light => ThemeMode::Dark,
                };
                let _ = app.set_theme_mode(next);
            }
            Message::SelectAccount(_account_id) => {
                app.main.close_menu();
            }
            Message::ToggleInfoPanel => {
                if app.main.info_panel.is_some() {
                    app.main.info_panel = None;
                } else {
                    app.main.open_info(InfoPanel::ChatInfo);
                }
            }
            Message::CloseInfoPanel => {
                app.main.info_panel = None;
            }
            Message::SelectInfoTab(tab) => {
                self.info_tab = tab;
            }
            Message::ToggleChatSearch => {
                let open = app.toggle_header_search();
                if open {
                    if let Some(peer_id) = app.main.chat_pane.peer_id {
                        app.set_message_search_scope(SearchScope::InChat(peer_id), Instant::now());
                    }
                } else {
                    app.cancel_search_and_clear();
                }
            }
            Message::ChatSearchQuery(query) => {
                app.set_message_search_query(query, Instant::now());
            }
            Message::ChatSearchNext => {
                let _ = app.select_next_search_result();
            }
            Message::ChatSearchPrev => {
                let _ = app.select_previous_search_result();
            }
            Message::CloseChatSearch => {
                app.main.header.search_open = false;
                app.cancel_search_and_clear();
            }
            Message::ComposerInput(value) => {
                if let Some(command) = app.set_composer_text(value, Instant::now()) {
                    return self.dispatch_command(command);
                }
            }
            Message::ReplyTo(message_id) => {
                app.main.composer.begin_reply(message_id);
            }
            Message::CancelReplyOrEdit => {
                let _ = app.main.composer.cancel_banner();
            }
            Message::PickAttachment => {
                let _ = app.pick_attachment_files();
            }
            Message::RemoveAttachment(index) => {
                let _ = app.main.composer.attachments.remove(index);
            }
            Message::OpenPhotoViewer(message_id) => {
                let _ = app.open_photo_viewer_for_message(message_id);
            }
            Message::ViewerNext => {
                let _ = app.viewer_next();
            }
            Message::ViewerPrev => {
                let _ = app.viewer_previous();
            }
            Message::ViewerZoomIn => {
                let _ = app.viewer_zoom_in();
            }
            Message::ViewerZoomOut => {
                let _ = app.viewer_zoom_out();
            }
            Message::ViewerClose => {
                app.viewer_close();
            }
            Message::OpenSettingsHome => {
                app.main.close_menu();
                app.open_settings(SettingsSection::Account);
                self.settings_home = true;
            }
            Message::OpenSettings(section) => {
                app.main.close_menu();
                app.open_settings(section);
                self.settings_home = false;
            }
            Message::SettingsBack => {
                if !self.settings_home {
                    self.settings_home = true;
                } else {
                    app.main.settings = None;
                }
            }
            Message::CloseSettings => {
                app.main.settings = None;
                self.settings_home = false;
            }
            Message::SetThemeMode(mode) => {
                let _ = app.set_theme_mode(mode);
            }
            Message::SetAccent(accent) => {
                let _ = app.set_accent(accent);
            }
            Message::SetWallpaper(wallpaper) => {
                let _ = app.set_wallpaper(wallpaper);
            }
            Message::SetFontScale(percent) => {
                let _ = app.set_font_scale_percent(percent);
            }
            Message::ToggleReducedMotion => {
                let next = !app.theme.reduced_motion();
                let _ = app.set_reduced_motion(next);
            }
            Message::ToggleNotificationsEnabled => {
                let next = !app.notification_settings.enabled;
                let _ = app.set_notifications_enabled(next);
            }
            Message::ToggleNotificationsPreviews => {
                let next = !app.notification_settings.previews;
                let _ = app.set_notifications_previews(next);
            }
            Message::ToggleNotificationsSound => {
                let next = !app.notification_settings.sound;
                let _ = app.set_notifications_sound(next);
            }
            Message::ToggleNotificationsMuted => {
                let next = !app.notification_settings.muted;
                let _ = app.set_notifications_muted(next);
            }
            Message::SelectLanguage(locale) => {
                let _ = app.set_language(&locale);
            }
            Message::RequestClearCache => {
                app.main.close_menu();
                app.request_clear_cache();
            }
            Message::CancelClearCache => {
                app.cancel_clear_cache();
            }
            Message::LogoutPrompt => {
                app.main.close_menu();
                app.request_logout();
            }
            Message::LogoutCancel => app.cancel_logout(),
            Message::LogoutToggleClearData => app.toggle_clear_local_data(),
            Message::DismissToast(id) => {
                let _ = app.dismiss_toast(id);
            }
            Message::EscapePressed => {
                if app.viewer().is_some() {
                    app.viewer_close();
                } else if app.logout.visible {
                    app.cancel_logout();
                } else if app.is_confirming_clear_cache() {
                    app.cancel_clear_cache();
                } else if app.main.settings.is_some() {
                    if !self.settings_home {
                        self.settings_home = true;
                    } else {
                        app.main.settings = None;
                    }
                } else if app.main.menu.open {
                    app.main.close_menu();
                } else if app.main.header.search_open {
                    app.main.header.search_open = false;
                    app.cancel_search_and_clear();
                } else if app.main.composer.reply_to.is_some()
                    || app.main.composer.edit_target.is_some()
                {
                    let _ = app.main.composer.cancel_banner();
                } else if app.main.info_panel.is_some() {
                    app.main.info_panel = None;
                }
            }
            _ => {}
        }
        Task::none()
    }
}
