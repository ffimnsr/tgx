//! Main chat shell views: folders, chat list, virtualized history, composer,
//! settings, and logout confirmation.

use iced::widget::{button, container, row, scrollable, space, text, text_input, Column, Row};
use iced::{Alignment, Element, Fill, Length};

use tgx_core::api::ConnectionState;
use tgx_core::model::SendState;
use tgx_desktop::chat_list::{ChatRow, FolderTab, DEFAULT_ROW_HEIGHT};
use tgx_desktop::composer::SendButtonState;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::LayoutMode;
use tgx_desktop::media::format_size;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::message_list::{MessageBubble, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::virtual_list;
use tgx_desktop::App;

use super::style;
use super::view::{error_text, key_text};
use super::{Desktop, Message};

pub fn main_view<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: &ThemePalette,
) -> Element<'a, Message> {
    let palette = *palette;
    if app.logout.visible {
        return logout_prompt(app, palette);
    }
    if app.main.settings.is_some() {
        return settings_view(app, palette);
    }

    let panes = app.main.visible_panes();
    let mut body = Row::new()
        .spacing(palette.spacing[2] as f32)
        .height(Fill)
        .width(Fill);
    if panes.folder_rail {
        body = body.push(folder_rail(app, palette));
    }
    if panes.chat_list {
        body = body.push(chat_list(state, app, palette));
    }
    if panes.chat_pane {
        body = body.push(chat_pane(state, app, palette));
    }
    if panes.info_panel {
        body = body.push(
            container(text(app.label(MessageKey::MainInfoEmpty)))
                .padding(palette.spacing[3] as f32)
                .height(Fill)
                .style(move |_| style::pane(&palette)),
        );
    }

    let top = top_bar(app, palette);
    let mut root = Column::new()
        .spacing(palette.spacing[2] as f32)
        .width(Fill)
        .height(Fill)
        .push(top)
        .push(body);
    if let Some(status) = state.status_error() {
        root = root
            .push(text(error_text(app, status)).color(style::color(palette.colors.status_error)));
    }
    root.into()
}

fn top_bar<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let mut bar = Row::new()
        .spacing(palette.spacing[2] as f32)
        .align_y(Alignment::Center)
        .width(Fill);
    bar = bar.push(text(app.label(MessageKey::AppTitle)).size(20));
    if let Some(account) = &app.view_model().account_label {
        bar = bar.push(text(account.clone()));
    }
    if let Some(banner) = app.main.banner.message_key() {
        let banner_text = if let Some(seconds) = app.main.banner.flood_seconds() {
            key_text(app, banner, &[("seconds".to_string(), seconds.to_string())])
        } else {
            error_text(app, banner)
        };
        bar = bar.push(
            container(text(banner_text))
                .padding(palette.spacing[1] as f32)
                .style(move |_| style::banner(&palette)),
        );
    }
    bar = bar.push(space().width(Fill));
    bar = bar.push(
        button(text(app.label(MessageKey::MainMenuSettings)))
            .on_press(Message::OpenSettings(SettingsSection::Account))
            .style(move |_, status| style::secondary_button(&palette, status)),
    );
    bar = bar.push(
        button(text(app.label(MessageKey::MainMenuAbout)))
            .on_press(Message::OpenSettings(SettingsSection::About))
            .style(move |_, status| style::secondary_button(&palette, status)),
    );
    bar = bar.push(
        button(text(app.label(MessageKey::MainMenuLogout)))
            .on_press(Message::LogoutPrompt)
            .style(move |_, status| style::secondary_button(&palette, status)),
    );
    container(bar)
        .padding(palette.spacing[2] as f32)
        .width(Fill)
        .style(move |_| style::pane(&palette))
        .into()
}

fn folder_rail<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let mut col = Column::new().spacing(palette.spacing[1] as f32);
    for tab in app.main.chat_list.folder_tabs() {
        let label = folder_label(&tab);
        let active = tab.active;
        col = col.push(
            button(text(label))
                .on_press(Message::ChooseFolder(tab.folder_id))
                .width(Fill)
                .style(move |_, status| {
                    if active {
                        style::primary_button(&palette, status)
                    } else {
                        style::secondary_button(&palette, status)
                    }
                }),
        );
    }
    container(col)
        .padding(palette.spacing[2] as f32)
        .height(Fill)
        .width(Length::Fixed(150.0))
        .style(move |_| style::pane(&palette))
        .into()
}

fn folder_label(tab: &FolderTab) -> String {
    if tab.unread_count > 0 {
        format!("{} ({})", tab.title, tab.unread_count)
    } else {
        tab.title.clone()
    }
}

fn chat_list<'a>(state: &'a Desktop, app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let _ = state;
    let mut pane = Column::new()
        .spacing(palette.spacing[2] as f32)
        .height(Fill)
        .width(Length::Fixed(320.0));
    pane = pane.push(text(app.label(MessageKey::MainChatListTitle)).size(18));
    pane = pane.push(
        text_input(
            &app.label(MessageKey::MainSearchPlaceholder),
            app.main.chat_list.search().query(),
        )
        .on_input(Message::ChatSearch)
        .style(move |_, status| style::input(&palette, status)),
    );
    pane = pane.push(
        row![
            button(text(app.label(MessageKey::MainRefresh)))
                .on_press(Message::RefreshChats)
                .style(move |_, status| style::secondary_button(&palette, status)),
            space().width(Fill),
        ]
        .spacing(palette.spacing[2] as f32),
    );

    let (range, rows) = app.main.chat_list.visible_rows();
    if rows.is_empty() {
        let key = app
            .main
            .chat_list
            .status()
            .message_key()
            .unwrap_or(MessageKey::MainNoChats);
        pane = pane.push(container(text(app.label(key))).padding(palette.spacing[2] as f32));
    } else {
        let total = app.main.chat_list.row_count();
        let top = range.start as f32 * DEFAULT_ROW_HEIGHT;
        let bottom = total.saturating_sub(range.end) as f32 * DEFAULT_ROW_HEIGHT;
        let mut list = Column::new().spacing(palette.spacing[1] as f32);
        if top > 0.0 {
            list = list.push(space().height(Length::Fixed(top)));
        }
        for row in rows {
            list = list.push(chat_row(app, row, palette));
        }
        if bottom > 0.0 {
            list = list.push(space().height(Length::Fixed(bottom)));
        }
        pane = pane.push(
            scrollable(list)
                .width(Fill)
                .height(Fill)
                .on_scroll(|viewport| {
                    Message::ChatListScrolled(
                        viewport.absolute_offset().y,
                        viewport.bounds().height,
                    )
                }),
        );
    }

    container(pane)
        .padding(palette.spacing[2] as f32)
        .height(Fill)
        .width(Length::Fixed(320.0))
        .style(move |_| style::pane(&palette))
        .into()
}

fn chat_row<'a>(app: &'a App, row: ChatRow, palette: ThemePalette) -> Element<'a, Message> {
    let selected = app.main.chat_pane.peer_id == Some(row.peer_id);
    let avatar_color = style::color(row.avatar_color);
    let avatar = container(text(row.avatar_initials))
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| {
            container::Style::default()
                .background(avatar_color)
                .color(iced::Color::WHITE)
                .border(iced::Border::default().rounded(16.0))
        });
    let preview = if row.typing {
        app.label(MessageKey::MainTyping)
    } else {
        row.last_message.clone()
    };
    let mut details: Column<'_, Message> = Column::new().spacing(2.0).width(Fill);
    details = details.push(
        row![
            text(if selected {
                format!("● {}", row.title)
            } else {
                row.title.clone()
            })
            .size(14),
            space().width(Fill),
            text(row.last_message_time.clone().unwrap_or_default()).size(11),
        ]
        .align_y(Alignment::Center),
    );
    details = details.push(text(preview).size(12));
    let mut right: Column<'_, Message> = Column::new().spacing(2.0).align_x(Alignment::Center);
    if row.unread_count > 0 {
        right = right
            .push(text(row.unread_count.to_string()).color(style::color(palette.colors.accent)));
    }
    if row.pinned {
        right = right.push(text("📌").size(12));
    }
    let details: Element<'_, Message> = details.into();
    let right: Element<'_, Message> = right.into();
    button(
        row![avatar, details, right]
            .spacing(palette.spacing[2] as f32)
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .on_press(Message::OpenChat(row.peer_id))
    .width(Fill)
    .padding(6.0)
    .style(move |_, status| style::secondary_button(&palette, status))
    .into()
}

fn chat_pane<'a>(state: &'a Desktop, app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let Some(peer_id) = app.main.chat_pane.peer_id else {
        return container(text(app.label(MessageKey::MainChatEmpty)))
            .padding(palette.spacing[4] as f32)
            .height(Fill)
            .width(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| style::pane(&palette))
            .into();
    };

    let mut pane = Column::new()
        .spacing(palette.spacing[2] as f32)
        .height(Fill)
        .width(Fill);
    let mut header = Row::new()
        .spacing(palette.spacing[2] as f32)
        .align_y(Alignment::Center);
    if app.main.layout.mode == LayoutMode::Narrow {
        header = header.push(
            button(text(app.label(MessageKey::Back)))
                .on_press(Message::MainBack)
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    let title = app.main.header.title.clone();
    let title = if title.is_empty() {
        app.main
            .chat_list
            .peer(peer_id)
            .map(|peer| peer.display_name.clone())
            .unwrap_or_else(|| format!("Chat {}", peer_id.0))
    } else {
        title
    };
    header = header.push(text(title).size(18));
    if app.main.header.typing {
        header = header.push(text(app.label(MessageKey::MainTyping)).size(12));
    }
    header = header.push(space().width(Fill));
    if app.main.chat_pane.has_more_older {
        header = header.push(
            button(text(app.label(MessageKey::Retry)))
                .on_press(Message::LoadOlder)
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    pane = pane.push(header);

    let items = state.message_items();
    if items.is_empty() {
        pane = pane.push(
            container(text(app.label(MessageKey::MainChatEmpty)))
                .height(Fill)
                .width(Fill)
                .center_x(Fill)
                .center_y(Fill),
        );
    } else {
        let list = virtual_list::view(
            state.message_scroll(),
            |index| message_item(items, index, app, palette),
            Message::ScrollMessages,
        );
        pane = pane.push(container(list).height(Fill).width(Fill));
    }

    let online = app.main.chat_list.connection() == ConnectionState::Connected;
    if let Some(error) = app.main.composer.error {
        pane = pane
            .push(text(error_text(app, error)).color(style::color(palette.colors.status_error)));
    }
    let mut composer = Row::new()
        .spacing(palette.spacing[2] as f32)
        .align_y(Alignment::Center)
        .width(Fill);
    composer = composer.push(
        text_input(
            &app.label(MessageKey::ComposerPlaceholder),
            &app.main.composer.text,
        )
        .on_input(Message::ComposerInput)
        .on_submit(Message::SendComposer)
        .style(move |_, status| style::input(&palette, status))
        .width(Fill),
    );
    let send_state = app.main.composer.send_button_state(online);
    let send_enabled = send_state == SendButtonState::Enabled;
    composer = composer.push(
        button(text(app.label(MessageKey::ComposerSend)))
            .on_press_maybe(send_enabled.then_some(Message::SendComposer))
            .style(move |_, status| style::primary_button(&palette, status)),
    );
    if !online {
        composer = composer.push(text(app.label(MessageKey::ComposerOffline)).size(12));
    }
    pane = pane.push(composer);

    container(pane)
        .padding(palette.spacing[2] as f32)
        .height(Fill)
        .width(Fill)
        .style(move |_| style::pane(&palette))
        .into()
}

fn message_item<'a>(
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    match items.get(index) {
        Some(MessageListItem::DateSeparator { label, .. }) => {
            container(text(label.clone()).size(11))
                .width(Fill)
                .center_x(Fill)
                .padding(4.0)
                .into()
        }
        Some(MessageListItem::Service { text: value, .. }) => {
            container(text(value.clone()).size(12))
                .width(Fill)
                .center_x(Fill)
                .padding(4.0)
                .into()
        }
        Some(MessageListItem::Message(bubble)) => bubble_view(bubble, app, palette),
        Some(MessageListItem::Album { bubbles, .. }) => bubbles
            .iter()
            .fold(Column::new().spacing(4.0), |col, bubble| {
                col.push(bubble_view(bubble, app, palette))
            })
            .into(),
        None => space().into(),
    }
}

fn bubble_view<'a>(
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut col = Column::new().spacing(3.0);
    let mut meta = Row::new().spacing(6.0);
    if !bubble.header.outbound {
        meta = meta.push(text(bubble.header.sender_name.clone()).size(12));
    }
    meta = meta.push(text(bubble.header.time.clone()).size(10));
    if bubble.header.edited {
        meta = meta.push(text("✎").size(10));
    }
    match bubble.send_state {
        SendState::Pending => meta = meta.push(text("…").size(10)),
        SendState::Failed => {
            meta = meta.push(
                text(app.label(MessageKey::ComposerSendFailed))
                    .size(10)
                    .color(style::color(palette.colors.status_error)),
            )
        }
        SendState::Sent => {}
    }
    col = col.push(meta);
    if let Some(reply) = &bubble.reply {
        col = col.push(text(format!("↪ {}", reply.preview)).size(12));
    }
    if let Some(forward) = &bubble.forward {
        col = col.push(text(forward.from.clone()).size(11));
    }
    let body = bubble.rich_text.plain_text();
    if !body.is_empty() {
        col = col.push(text(body));
    }
    if let Some(media) = &bubble.media {
        let mut media_line = app.label(media.status_key());
        if let Some(name) = &media.file_name {
            media_line.push_str(&format!(" · {name}"));
        }
        media_line.push_str(&format!(" · {}", format_size(media.size)));
        col = col.push(text(media_line).size(12));
    }
    if let Some(error) = &bubble.send_error {
        col = col.push(
            text(error.clone())
                .size(11)
                .color(style::color(palette.colors.status_error)),
        );
    }
    container(col)
        .padding(8.0)
        .width(Fill)
        .style(move |_| style::bubble(&palette, bubble.header.outbound))
        .into()
}

fn settings_view<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let selected = app.main.settings.unwrap_or(SettingsSection::Account);
    let mut root = Column::new()
        .spacing(palette.spacing[2] as f32)
        .height(Fill)
        .width(Fill);
    let header = row![
        text(app.label(MessageKey::MainSettingsTitle)).size(20),
        space().width(Fill),
        button(text(app.label(MessageKey::SettingsBack)))
            .on_press(Message::SettingsBack)
            .style(move |_, status| style::secondary_button(&palette, status)),
    ]
    .align_y(Alignment::Center)
    .width(Fill);
    root = root.push(
        container(header)
            .padding(palette.spacing[2] as f32)
            .width(Fill)
            .style(move |_| style::pane(&palette)),
    );

    let mut body = Row::new()
        .spacing(palette.spacing[2] as f32)
        .height(Fill)
        .width(Fill);
    let mut nav = Column::new().spacing(palette.spacing[1] as f32);
    for section in SettingsSection::ALL {
        let active = *section == selected;
        nav = nav.push(
            button(text(app.label(section.title_key())))
                .on_press(Message::OpenSettings(*section))
                .width(Fill)
                .style(move |_, status| {
                    if active {
                        style::primary_button(&palette, status)
                    } else {
                        style::secondary_button(&palette, status)
                    }
                }),
        );
    }
    body = body.push(
        container(nav)
            .padding(palette.spacing[2] as f32)
            .width(Length::Fixed(220.0))
            .height(Fill)
            .style(move |_| style::pane(&palette)),
    );
    body = body.push(settings_section(app, selected, palette));
    root = root.push(body);
    root.into()
}

fn settings_section<'a>(
    app: &'a App,
    section: SettingsSection,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut col = Column::new()
        .spacing(palette.spacing[2] as f32)
        .padding(palette.spacing[2] as f32)
        .width(Fill);
    col = col.push(text(app.label(section.title_key())).size(18));
    match section {
        SettingsSection::Account => {
            if let Some(account) = &app.view_model().account_label {
                col = col.push(text(account.clone()));
            }
            if let Some(path) = &app.session_path {
                col = col.push(text(path.to_string_lossy().into_owned()).size(12));
            }
            let status = if app.runtime.is_some() {
                app.label(MessageKey::MainOnline)
            } else {
                app.label(MessageKey::MainOffline)
            };
            col = col.push(text(status));
        }
        SettingsSection::Appearance => {
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::IntroTheme),
                app.intro.theme
            )));
            col = col.push(
                button(text(app.label(MessageKey::IntroTheme)))
                    .on_press(Message::CycleTheme)
                    .style(move |_, status| style::primary_button(&palette, status)),
            );
        }
        SettingsSection::Notifications => {
            let settings = &app.notification_settings;
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::SettingsRowNotifications),
                settings.enabled
            )));
            col = col.push(text(format!("previews: {}", settings.previews)));
            col = col.push(text(format!("sound: {}", settings.sound)));
            col = col.push(text(format!("muted: {}", settings.muted)));
        }
        SettingsSection::PrivacySecurity => {
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::SettingsRowPasscode),
                app.passcode_configured()
            )));
            if let Some(error) = app.passcode.error {
                col = col.push(
                    text(error_text(app, error)).color(style::color(palette.colors.status_error)),
                );
            }
        }
        SettingsSection::DataStorage => {
            if let Some(root) = &app.cache_root {
                col = col.push(text(root.to_string_lossy().into_owned()).size(12));
            }
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::SettingsRowDownloadDir),
                app.storage.download_dir
            )));
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::SettingsRowRetention),
                app.storage.retention_days
            )));
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::SettingsRowCache),
                format_size(Some(app.storage.cache_limit_bytes))
            )));
        }
        SettingsSection::Language => {
            col = col.push(text(format!(
                "{}: {}",
                app.label(MessageKey::IntroLanguage),
                app.intro.language
            )));
            col = col.push(
                button(text(app.label(MessageKey::IntroLanguage)))
                    .on_press(Message::CycleLanguage)
                    .style(move |_, status| style::primary_button(&palette, status)),
            );
        }
        SettingsSection::Network => {
            col = col.push(text(app.label(MessageKey::SettingsRowNetworkDeferred)));
        }
        SettingsSection::About => {
            let info = app.about_info();
            col = col.push(text(info.build_label()));
            col = col.push(
                text(format!(
                    "{}: {}",
                    app.label(MessageKey::AboutLogLocation),
                    info.log_location
                ))
                .size(12),
            );
            col = col.push(text(info.licenses));
            for limitation in info.known_limitations {
                col = col.push(text(format!("• {limitation}")).size(12));
            }
        }
    }
    container(col)
        .height(Fill)
        .width(Fill)
        .style(move |_| style::pane(&palette))
        .into()
}

fn logout_prompt<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(420.0));
    form = form.push(text(app.label(MessageKey::LogoutConfirm)).size(20));
    form = form.push(
        button(text(format!(
            "[{}] {}",
            if app.logout.clear_local_data {
                "x"
            } else {
                " "
            },
            app.label(MessageKey::LogoutClearData)
        )))
        .on_press(Message::LogoutToggleClearData)
        .style(move |_, status| style::secondary_button(&palette, status)),
    );
    form = form.push(
        row![
            button(text(app.label(MessageKey::LogoutCancel)))
                .on_press(Message::LogoutCancel)
                .style(move |_, status| style::secondary_button(&palette, status)),
            button(text(app.label(MessageKey::LogoutConfirmAction)))
                .on_press(Message::LogoutConfirm)
                .style(move |_, status| style::primary_button(&palette, status)),
        ]
        .spacing(palette.spacing[2] as f32),
    );
    let card = container(form)
        .padding(palette.spacing[4] as f32)
        .style(move |_| style::card(&palette));
    container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .into()
}
