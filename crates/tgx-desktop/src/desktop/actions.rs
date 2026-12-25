//! Synchronous UI state transitions for drawer, settings, info panel, in-chat
//! search, photo viewer, composer helpers, and Escape dismissal.

use std::time::Instant;

use iced::Task;

use tgx_desktop::main_state::InfoPanel;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::search::SearchScope;
use tgx_desktop::theme::{ResolvedTheme, ThemeMode};

use super::{next_language, next_theme, views_chat, views_chat_list, Desktop, Message};

impl Desktop {
    pub(crate) fn handle_sync_message(&mut self, message: Message) -> Task<Message> {
        if super::community_actions::is_community_sync_message(&message) {
            let commands = self.prepare_community_message(message);
            let tasks: Vec<Task<Message>> = commands
                .into_iter()
                .map(|command| self.dispatch_command(command))
                .collect();
            return Task::batch(tasks);
        }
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
            Message::QrFallbackPhone => {
                app.start_phone();
                self.status_error = None;
            }
            Message::EmailInput(value) => app.auth.set_email_input(value),
            Message::EmailCodeInput(value) => app.auth.set_email_code(value),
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
                if app.set_search_query(value, Instant::now()) {
                    return views_chat_list::scroll_to_top();
                }
            }
            Message::ChatSearchSubmit => {
                let query = app.main.chat_list.search().query().to_string();
                if app.main.chat_list.search().deep_link().is_some() {
                    return self.open_url_link(query);
                }
                return Task::none();
            }
            Message::ChatSearchTab(tab) => {
                if app.set_search_tab(tab) {
                    return views_chat_list::scroll_to_top();
                }
            }
            Message::ChatSearchPostsSearch => {
                app.main.chat_list.start_posts_search();
            }
            Message::ClearChatSearch => {
                if app.set_search_query(String::new(), Instant::now()) {
                    return views_chat_list::scroll_to_top();
                }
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
            Message::ScrollMessages(offset) => return self.handle_scroll_messages(offset),
            Message::ScrollComments(offset) => return self.handle_scroll_comments(offset),
            Message::CommentRowHeightMeasured {
                peer_id,
                revision,
                index,
                height,
            } => {
                return self.handle_comment_row_measured(peer_id, revision, index, height);
            }
            Message::CommentViewportHeightMeasured(height) => {
                return self.handle_comment_viewport_measured(height);
            }
            Message::RowHeightMeasured {
                peer_id,
                revision,
                index,
                height,
            } => {
                return self.handle_message_row_measured(peer_id, revision, index, height);
            }
            Message::ViewportHeightMeasured(height) => {
                return self.handle_message_viewport_measured(height);
            }
            Message::JumpToBottom => {
                if app.main.chat_pane.has_more_newer {
                    return self.jump_to_live_bottom_non_blocking();
                }
                let _ = app.jump_to_bottom();
                app.main.chat_pane.jump_target = None;
                app.main.chat_pane.at_bottom = true;
                self.message_scroll.scroll_to_bottom();
                return self.message_scroll_task();
            }
            Message::MainBack => {
                if app.main.back() {
                    self.status_error = None;
                }
            }
            Message::ChatBack => return self.chat_back_non_blocking(),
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
                    if let Some(peer_id) = app.main.chat_pane.peer_id {
                        if let Some(command) = super::community_actions::load_info_tab_command(
                            app,
                            peer_id,
                            self.info_tab,
                        ) {
                            return self.dispatch_command(command);
                        }
                    }
                }
            }
            Message::CloseInfoPanel => {
                app.main.info_panel = None;
            }
            Message::SelectInfoTab(tab) => {
                self.info_tab = tab;
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    if let Some(command) =
                        super::community_actions::load_info_tab_command(app, peer_id, tab)
                    {
                        return self.dispatch_command(command);
                    }
                }
            }
            Message::OpenNews => {
                app.main.close_menu();
                app.main.info_panel = None;
                if let Some(command) = app.main.open_news() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.news.mark_failed();
                }
            }
            Message::CloseNews => {
                app.main.close_news();
            }
            Message::NewsTab(tab) => {
                if let Some(command) = app.main.select_news_tab(tab) {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.news.mark_failed();
                }
            }
            Message::NewsReload => {
                if let Some(command) = app.main.reload_news() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.news.mark_failed();
                }
            }
            Message::NewsLoadMore => {
                if let Some(command) = app.main.load_more_news() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.news.mark_failed();
                }
            }
            Message::NewsSearchInput(value) => {
                app.main.news.query = value;
            }
            Message::NewsSearchSubmit => {
                if let Some(command) = app.main.submit_news_search() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.news.mark_failed();
                }
            }
            Message::ToggleChatSearch => {
                let open = app.toggle_header_search();
                if open {
                    if let Some(peer_id) = app.main.chat_pane.peer_id {
                        app.set_message_search_scope(SearchScope::InChat(peer_id), Instant::now());
                    }
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        views_chat::CHAT_SEARCH_INPUT_ID,
                    ));
                } else {
                    app.cancel_search_and_clear();
                }
            }
            Message::ChatSearchQuery(query) => {
                app.set_message_search_query(query, Instant::now());
            }
            Message::ChatSearchNext => {
                let target = app
                    .select_next_search_result()
                    .then(|| {
                        app.main
                            .message_search
                            .selected_message()
                            .filter(|hit| app.main.chat_pane.peer_id == Some(hit.peer_id))
                            .map(|hit| hit.id)
                    })
                    .flatten();
                if let Some(message_id) = target {
                    return self.jump_to_message(message_id);
                }
            }
            Message::ChatSearchPrev => {
                let target = app
                    .select_previous_search_result()
                    .then(|| {
                        app.main
                            .message_search
                            .selected_message()
                            .filter(|hit| app.main.chat_pane.peer_id == Some(hit.peer_id))
                            .map(|hit| hit.id)
                    })
                    .flatten();
                if let Some(message_id) = target {
                    return self.jump_to_message(message_id);
                }
            }
            Message::CloseChatSearch => {
                app.main.header.search_open = false;
                app.cancel_search_and_clear();
            }
            Message::ComposerInput(value) => {
                let typing_cmd = app.set_composer_text(value.clone(), Instant::now());
                app.main.refresh_autocomplete();
                let mut extra_cmd = None;
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    if let Some((bot_username, query)) =
                        tgx_desktop::bots::detect_inline_query(&value)
                    {
                        let key = (peer_id, bot_username.clone(), query.clone());
                        if app.main.bots.last_inline_query.as_ref() != Some(&key) {
                            app.main.bots.last_inline_query = Some(key);
                            extra_cmd = Some(tgx_core::api::Command::QueryInlineBot {
                                peer_id,
                                bot_username,
                                query,
                                offset: String::new(),
                            });
                        }
                    } else {
                        app.main.bots.clear_inline_results();
                        if tgx_desktop::bots::detect_command_prefix(&value).is_some()
                            && !app.main.bots.commands_by_peer.contains_key(&peer_id)
                        {
                            extra_cmd = Some(tgx_core::api::Command::LoadBotCommands { peer_id });
                        }
                    }
                }
                if let Some(cmd) = extra_cmd {
                    return self.dispatch_command(cmd);
                }
                if let Some(command) = typing_cmd {
                    return self.dispatch_command(command);
                }
            }
            Message::ReplyTo(message_id) => {
                app.main.composer.begin_reply(message_id);
            }
            Message::CancelReplyOrEdit => {
                let _ = app.main.composer.cancel_banner();
            }
            Message::OpenMessageContextMenu(message_id) => {
                let _ = app.main.chat_pane.open_context_menu(message_id);
            }
            Message::CloseMessageContextMenu => {
                app.main.chat_pane.close_context_menu();
            }
            Message::OpenComments(message_id) => {
                if let Some(command) = app.main.open_comments(message_id) {
                    self.reset_comments_scroll();
                    return self.dispatch_command(command);
                }
            }
            Message::CloseComments => {
                app.main.close_comments();
                self.reset_comments_scroll();
                self.sync_message_scroll();
                return self.force_message_scroll_restore();
            }
            Message::RetryComments => {
                if let Some(command) = app.main.retry_comments() {
                    return self.dispatch_command(command);
                }
            }
            Message::LoadOlderComments => {
                if let Some(command) = app.main.load_older_comments() {
                    return self.dispatch_command(command);
                }
            }
            Message::RunMessageContextAction(message_id, action) => {
                app.main.chat_pane.close_context_menu();
                let Some(peer_id) = app.main.chat_pane.peer_id else {
                    return Task::none();
                };
                match app
                    .main
                    .perform_message_action(peer_id, message_id, action, None)
                {
                    tgx_desktop::message_list::MessageActionOutcome::Copy(copied) => {
                        app.copy_text(copied.clone());
                        return iced::clipboard::write(copied);
                    }
                    tgx_desktop::message_list::MessageActionOutcome::Reply { message_id } => {
                        app.main.composer.begin_reply(message_id);
                    }
                    tgx_desktop::message_list::MessageActionOutcome::Edit { message_id, text } => {
                        app.main.composer.begin_edit(message_id, text);
                    }
                    tgx_desktop::message_list::MessageActionOutcome::Command(command) => {
                        return self.dispatch_command(command);
                    }
                    tgx_desktop::message_list::MessageActionOutcome::NeedsForwardTarget(ids) => {
                        self.forward_message_ids = Some(ids);
                    }
                    tgx_desktop::message_list::MessageActionOutcome::Confirmation { .. }
                    | tgx_desktop::message_list::MessageActionOutcome::Selected(_)
                    | tgx_desktop::message_list::MessageActionOutcome::Disabled(_)
                    | tgx_desktop::message_list::MessageActionOutcome::Error(_) => {}
                }
            }
            Message::TranslateSelected(message_id) => {
                app.main.chat_pane.close_context_menu();
                let to_lang = tgx_desktop::tools::translation_target(&app.intro.language);
                let peer_id = app.main.chat_pane.peer_id;
                if let Some(command) = app.main.perform_translation(message_id, &to_lang) {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    if let Some(peer_id) = peer_id {
                        app.main.tools.fail_translations(peer_id);
                    }
                }
            }
            Message::ToggleTranslation(message_id) => {
                app.main.toggle_translation(message_id);
            }
            Message::OpenInstantView(message_id) => {
                app.main.chat_pane.close_context_menu();
                if let Some(command) = app.main.open_instant_view_for_message(message_id) {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.tools.fail_instant_view();
                }
            }
            Message::CopyMessageLink(message_id) => {
                app.main.chat_pane.close_context_menu();
                if let Some(link) = app.message_link(message_id) {
                    app.copy_text(link.clone());
                    return iced::clipboard::write(link);
                }
            }
            Message::CloseInstantView => {
                app.main.close_instant_view();
            }
            Message::RetryInstantView => {
                if let Some(command) = app.main.retry_instant_view() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.tools.fail_instant_view();
                }
            }
            Message::ToggleEmojiPicker => {
                if app.main.tools.picker.open {
                    app.main.close_picker();
                } else {
                    app.main.open_picker();
                }
            }
            Message::PickerTab(tab) => {
                if let Some(command) = app.main.select_picker_tab(tab) {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.tools.fail_sticker_catalog();
                }
            }
            Message::PickerQuery(query) => {
                app.main.tools.picker.query = query;
            }
            Message::PickerCategory(index) => {
                app.main.tools.picker.select_category(index);
            }
            Message::PickerSelectSet(set_id) => {
                app.main.tools.picker.selected_set = Some(set_id);
            }
            Message::PickerLoadStickers => {
                if let Some(command) = app.main.tools.load_sticker_sets_command() {
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                    app.main.tools.fail_sticker_catalog();
                }
            }
            Message::InsertEmoji(glyph) => {
                if let Some(command) = app.main.insert_emoji(&glyph, Instant::now()) {
                    return self.dispatch_command(command);
                }
            }
            Message::SendSticker(sticker_id) => {
                if let Some(command) = app.main.send_sticker_command(sticker_id) {
                    app.main.close_picker();
                    if app.runtime.is_some() {
                        return self.dispatch_command(command);
                    }
                }
            }
            Message::AutocompleteNext => {
                if app.main.tools.autocomplete.is_open() {
                    app.main.move_autocomplete(1);
                }
            }
            Message::AutocompletePrev => {
                if app.main.tools.autocomplete.is_open() {
                    app.main.move_autocomplete(-1);
                }
            }
            Message::AutocompleteAccept => {
                if app.main.tools.autocomplete.is_open() {
                    if let Some(command) = app.main.accept_autocomplete(Instant::now()) {
                        return self.dispatch_command(command);
                    }
                }
            }
            Message::SelectAutocomplete(index) => {
                if index < app.main.tools.autocomplete.items.len() {
                    app.main.tools.autocomplete.selected = index;
                    if let Some(command) = app.main.accept_autocomplete(Instant::now()) {
                        return self.dispatch_command(command);
                    }
                }
            }
            Message::OpenSelectText(message_id) => {
                app.main.chat_pane.close_context_menu();
                if let Some(msg) = app.main.chat_pane.message(message_id) {
                    if !msg.text.trim().is_empty() {
                        self.select_text_editor = Some((
                            message_id,
                            iced::widget::text_editor::Content::with_text(&msg.text),
                        ));
                    }
                }
            }
            Message::SelectTextEditorAction(action) => {
                if !action.is_edit() {
                    if let Some((_, content)) = &mut self.select_text_editor {
                        content.perform(action);
                    }
                }
            }
            Message::CopySelectedTextModal => {
                if let Some((_, content)) = &self.select_text_editor {
                    let copied = content.selection().unwrap_or_else(|| content.text());
                    app.copy_text(copied.clone());
                    self.select_text_editor = None;
                    return iced::clipboard::write(copied);
                }
            }
            Message::CopyAllTextModal => {
                if let Some((_, content)) = &self.select_text_editor {
                    let copied = content.text();
                    app.copy_text(copied.clone());
                    self.select_text_editor = None;
                    return iced::clipboard::write(copied);
                }
            }
            Message::CloseSelectText => {
                self.select_text_editor = None;
            }
            Message::ToggleMessageSelection(message_id) => {
                app.main.chat_pane.selection.toggle(message_id);
            }
            Message::CopySelectedMessages => {
                let copied = app
                    .main
                    .chat_pane
                    .selection
                    .copy_selected_text(&app.main.chat_pane.messages);
                app.main.chat_pane.selection.exit();
                if !copied.is_empty() {
                    app.copy_text(copied.clone());
                    return iced::clipboard::write(copied);
                }
            }
            Message::ForwardSelectedMessages => {
                let ids = app.main.chat_pane.selection.selected_ids();
                if !ids.is_empty() {
                    self.forward_message_ids = Some(ids);
                }
            }
            Message::DeleteSelectedMessages => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    let ids = app.main.chat_pane.selection.selected_ids();
                    if !ids.is_empty() {
                        app.main.chat_pane.pending_delete =
                            Some(tgx_desktop::message_list::PendingDelete {
                                peer_id,
                                message_ids: ids,
                            });
                    }
                }
            }
            Message::ExitMessageSelection => {
                app.main.chat_pane.selection.exit();
            }
            Message::ConfirmDeleteMessages => {
                app.main.chat_pane.selection.exit();
                if let Some(command) = app.main.confirm_pending_delete() {
                    return self.dispatch_command(command);
                }
            }
            Message::CancelDeleteMessages => {
                app.main.cancel_pending_delete();
            }
            Message::ConfirmForwardTo(to_peer) => {
                let ids = self.forward_message_ids.take().unwrap_or_default();
                app.main.chat_pane.selection.exit();
                if let Some(from_peer) = app.main.chat_pane.peer_id {
                    if !ids.is_empty() {
                        return self.dispatch_command(tgx_core::api::Command::ForwardMessages {
                            from_peer,
                            to_peer,
                            message_ids: ids,
                        });
                    }
                }
            }
            Message::CancelForwardPicker => {
                self.forward_message_ids = None;
            }
            Message::PickAttachment => {
                let _ = app.pick_attachment_files();
            }
            Message::RemoveAttachment(index) => {
                let _ = app.main.composer.attachments.remove(index);
            }
            Message::OpenPhotoViewer(message_id) => {
                let opened = app.open_photo_viewer_for_message(message_id);
                let is_photo = app
                    .main
                    .active_media_state(message_id)
                    .is_some_and(|state| state.kind == tgx_core::model::MediaKind::Photo);
                if opened && is_photo {
                    return self.prefetch_media_non_blocking(message_id);
                }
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
                return self.force_message_scroll_restore();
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
                if section == SettingsSection::Contacts {
                    let commands = app.main.community.load_contacts_commands();
                    let tasks: Vec<Task<Message>> = commands
                        .into_iter()
                        .map(|command| self.dispatch_command(command))
                        .collect();
                    return Task::batch(tasks);
                }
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
            Message::ToggleFormattingToolbar => {
                app.main.scheduled.toolbar_open = !app.main.scheduled.toolbar_open;
            }
            Message::ApplyFormat(fmt) => {
                let next = tgx_desktop::composer::formatting::apply_format_to_text(
                    &app.main.composer.text,
                    fmt,
                );
                let _ = app.main.composer.set_text(next, Instant::now());
            }
            Message::ToggleSchedulePicker => {
                app.main.scheduled.picker_open = !app.main.scheduled.picker_open;
            }
            Message::SetSchedulePreset(preset) => {
                let now = tgx_core::session::unix_timestamp() as i64;
                app.main.composer.schedule_date = Some(
                    tgx_desktop::composer::formatting::compute_schedule_timestamp(now, preset),
                );
                app.main.scheduled.picker_open = false;
                app.main.scheduled.toolbar_open = true;
            }
            Message::ScheduleCustomMinutesInput(val) => {
                app.main.scheduled.custom_minutes_input = val
                    .chars()
                    .filter(|ch| ch.is_ascii_digit())
                    .take(5)
                    .collect();
            }
            Message::ApplyCustomScheduleMinutes => {
                if let Ok(mins) = app.main.scheduled.custom_minutes_input.parse::<i64>() {
                    let now = tgx_core::session::unix_timestamp() as i64;
                    let ts = now.saturating_add(mins.max(1) * 60);
                    app.main.composer.schedule_date = Some(ts);
                    app.main.scheduled.picker_open = false;
                    app.main.scheduled.toolbar_open = true;
                }
            }
            Message::ClearScheduleDate => {
                app.main.composer.schedule_date = None;
            }
            Message::ToggleScheduledPanel => {
                app.main.scheduled.panel_open = !app.main.scheduled.panel_open;
                if app.main.scheduled.panel_open {
                    if let Some(peer_id) = app.main.chat_pane.peer_id {
                        return self.dispatch_command(
                            tgx_core::api::Command::LoadScheduledMessages { peer_id },
                        );
                    }
                }
            }
            Message::RefreshScheduledMessages => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    return self.dispatch_command(tgx_core::api::Command::LoadScheduledMessages {
                        peer_id,
                    });
                }
            }
            Message::SendScheduledNow(message_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    return self.dispatch_command(tgx_core::api::Command::SendScheduledNow {
                        peer_id,
                        message_ids: vec![message_id],
                    });
                }
            }
            Message::DeleteScheduled(message_id) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    return self.dispatch_command(
                        tgx_core::api::Command::DeleteScheduledMessages {
                            peer_id,
                            message_ids: vec![message_id],
                        },
                    );
                }
            }
            Message::ToggleSpoiler(message_id) => {
                if !app.main.revealed_spoilers.remove(&message_id) {
                    app.main.revealed_spoilers.insert(message_id);
                }
            }
            Message::PressInlineCallback {
                peer_id,
                message_id,
                data,
            } => {
                return self.dispatch_command(tgx_core::api::Command::PressBotCallback {
                    peer_id,
                    message_id,
                    data,
                });
            }
            Message::OpenBotUrl(url) => {
                return self.open_url_link(url);
            }
            Message::OpenLinkTarget(target) => {
                return self.open_link_target(target);
            }
            Message::JumpTo(message_id) => {
                return self.jump_to_message(message_id);
            }
            Message::ConfirmExternalLink => {
                return self.confirm_external_link();
            }
            Message::CancelExternalLink => {
                return self.cancel_external_link();
            }
            Message::SwitchInlineQuery(query) => {
                let text = if query.is_empty() {
                    "@".to_string()
                } else {
                    format!("@bot {query}")
                };
                let _ = app.main.composer.set_text(text, Instant::now());
                app.main.refresh_autocomplete();
            }
            Message::PressReplyKey(label) => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    return self.dispatch_command(tgx_core::api::Command::SendText {
                        peer_id,
                        text: label,
                        reply_to: None,
                    });
                }
            }
            Message::DismissReplyKeyboard => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    app.main.bots.reply_keyboard_hidden.insert(peer_id);
                }
            }
            Message::SelectBotCommand(cmd) => {
                let _ = app
                    .main
                    .composer
                    .set_text(format!("/{cmd} "), Instant::now());
                app.main.refresh_autocomplete();
            }
            Message::SendInlineResult {
                query_id,
                result_id,
            } => {
                if let Some(peer_id) = app.main.chat_pane.peer_id {
                    let reply_to = app.main.composer.reply_to;
                    app.main.bots.clear_inline_results();
                    app.main.composer.clear_after_send(Instant::now());
                    return self.dispatch_command(tgx_core::api::Command::SendInlineBotResult {
                        peer_id,
                        query_id,
                        result_id,
                        reply_to,
                    });
                }
            }
            Message::CloseInlineResults => {
                app.main.bots.clear_inline_results();
            }
            Message::DismissCallbackAlert => {
                app.main.bots.callback_alert = None;
            }
            Message::PlayMedia(message_id) => {
                let Some(peer_id) = app.main.active_message_peer(message_id) else {
                    return Task::none();
                };
                if self.player.is_active_for(peer_id, message_id) {
                    self.player.toggle_play_pause();
                    if self.player.snapshot().has_video {
                        self.media_viewer_open = true;
                    }
                    return Task::none();
                }
                let Some(msg) = app.main.active_message(message_id).cloned() else {
                    return Task::none();
                };
                let Some(media) = msg.media.clone() else {
                    return Task::none();
                };
                self.video_frame_handle = None;
                let title = media
                    .file_name
                    .clone()
                    .unwrap_or_else(|| format!("{:?} #{}", media.kind, message_id.0));
                let target = tgx_desktop::media::MediaPlaybackTarget {
                    peer_id,
                    message_id,
                    kind: media.kind,
                    title,
                    source_path: None,
                    total_bytes: media.size,
                    duration_secs: media.duration.map(f64::from),
                };
                let is_video = target.is_video();
                let downloaded_path = app
                    .main
                    .active_media_state(message_id)
                    .and_then(|s| match &s.phase {
                        tgx_desktop::message_list::MediaPhase::Downloaded { path } => {
                            Some(std::path::PathBuf::from(path))
                        }
                        _ => None,
                    })
                    .filter(|p| p.exists());
                if let Some(path) = downloaded_path {
                    self.player.play_local_file(target, path);
                    if is_video {
                        self.media_viewer_open = true;
                    }
                } else {
                    let cache_root = self
                        .paths
                        .cache_root
                        .clone()
                        .unwrap_or_else(|| std::env::temp_dir().join("tgx-stream"));
                    let backing = cache_root
                        .join("streams")
                        .join(format!("stream_{}_{}.bin", peer_id.0, message_id.0));
                    let notifier = self.stream_chunk_notifier(peer_id, message_id);
                    let offsets = self
                        .player
                        .start_progressive_stream_with_notifier(target, backing, notifier);
                    if is_video {
                        self.media_viewer_open = true;
                    }
                    return self.dispatch_stream_offsets(peer_id, message_id, offsets);
                }
            }
            Message::PlayerTogglePlayPause => {
                self.player.toggle_play_pause();
            }
            Message::PlayerSeekFraction(frac) => {
                let offsets = self.player.seek_fraction(frac);
                return self.dispatch_player_stream_offsets(offsets);
            }
            Message::PlayerSeekRelative(delta) => {
                let offsets = self.player.seek_relative(delta);
                return self.dispatch_player_stream_offsets(offsets);
            }
            Message::PlayerToggleMute => {
                self.player.toggle_mute();
            }
            Message::PlayerAdjustVolume(delta) => {
                let next = self.player.snapshot().volume + delta;
                self.player.set_volume(next);
            }
            Message::PlayerOpenViewer => {
                self.media_viewer_open = true;
            }
            Message::PlayerCloseViewer => {
                self.media_viewer_open = false;
                if self.player.snapshot().has_video {
                    self.player.pause();
                }
                return self.force_message_scroll_restore();
            }
            Message::PlayerStop => {
                self.media_viewer_open = false;
                self.video_frame_handle = None;
                self.player.stop();
                return self.force_message_scroll_restore();
            }
            Message::EscapePressed => {
                if app.pending_external_link.is_some() {
                    app.cancel_external_link();
                } else if app.main.tools.autocomplete.is_open() {
                    app.main.tools.autocomplete.clear();
                } else if app.main.tools.instant_view.open {
                    app.main.close_instant_view();
                } else if app.main.tools.picker.open {
                    app.main.close_picker();
                } else if app.main.community.reaction_picker.is_some() {
                    app.main.community.close_reaction_picker();
                } else if self.select_text_editor.is_some() {
                    self.select_text_editor = None;
                } else if self.forward_message_ids.is_some() {
                    self.forward_message_ids = None;
                } else if app.main.chat_pane.pending_delete.is_some() {
                    app.main.cancel_pending_delete();
                } else if app.main.chat_pane.context_menu.is_some() {
                    app.main.chat_pane.close_context_menu();
                } else if app.main.chat_pane.selection.active {
                    app.main.chat_pane.selection.exit();
                } else if self.media_viewer_open {
                    self.media_viewer_open = false;
                    if self.player.snapshot().has_video {
                        self.player.pause();
                    }
                    return self.force_message_scroll_restore();
                } else if app.viewer().is_some() {
                    app.viewer_close();
                    return self.force_message_scroll_restore();
                } else if app.main.comments.is_some() {
                    app.main.close_comments();
                    self.reset_comments_scroll();
                    self.sync_message_scroll();
                    return self.force_message_scroll_restore();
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
                } else if app.main.news.open {
                    app.main.news.close();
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
