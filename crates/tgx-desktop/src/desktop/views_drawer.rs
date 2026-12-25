//! Left 280px slide-over navigation drawer (`≡`) with profile header,
//! collapsible multi-account switcher, navigation actions, and live Night Mode toggle.

use iced::widget::{button, column, container, mouse_area, row, scrollable, space, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::chat_list::avatar_initials;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::{Desktop, Message};

pub fn drawer_overlay<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let dark = style::is_dark(&palette);
    let account_label = app
        .self_peer
        .as_ref()
        .map(|p| p.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| app.view_model().account_label)
        .unwrap_or_else(|| app.label(MessageKey::AppTitle));
    let self_avatar = app.self_peer.as_ref().and_then(|p| p.avatar_ref.as_deref());
    let initials = avatar_initials(&account_label);
    let avatar_bg = palette.colors.accent;
    let secondary = style::color(palette.colors.text_secondary);
    let primary = style::color(palette.colors.text_primary);

    let active_phone = app
        .self_peer
        .as_ref()
        .and_then(|p| p.username.as_deref().map(|u| format!("@{u}")))
        .or_else(|| {
            app.account_rows()
                .into_iter()
                .find(|row| row.active)
                .and_then(|row| row.phone_masked)
        })
        .unwrap_or_else(|| {
            if app.runtime.is_some() {
                app.label(MessageKey::MainOnline)
            } else {
                app.label(MessageKey::MainOffline)
            }
        });

    let avatar = style::avatar_widget(self_avatar, initials, avatar_bg, 52.0, 18);

    let chevron = if state.drawer_accounts_open() {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    };

    let header = container(
        column![
            row![
                avatar,
                space().width(Fill),
                button(icon(Icon::Close, 18.0, secondary))
                    .on_press(Message::CloseDrawer)
                    .padding(6.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            ]
            .align_y(Alignment::Start)
            .width(Fill),
            space().height(Length::Fixed(10.0)),
            button(
                row![
                    column![
                        text(style::truncate_line(&account_label, 24))
                            .size(15)
                            .font(style::font_semibold())
                            .color(primary),
                        text(active_phone).size(12).color(secondary),
                    ]
                    .spacing(2.0)
                    .width(Fill),
                    icon(chevron, 18.0, secondary),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::ToggleDrawerAccounts)
            .padding(Padding::from([4.0, 0.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        ]
        .width(Fill),
    )
    .padding(Padding::from([16.0, 16.0]))
    .width(Fill);

    let mut menu_items = Column::new().spacing(2.0).width(Fill);

    if state.drawer_accounts_open() {
        let accounts = app.account_rows();
        let mut acc_col = Column::new()
            .spacing(2.0)
            .padding(Padding::from([4.0, 0.0]));
        for acc in accounts {
            let acc_initials = avatar_initials(&acc.label);
            let badge_bg = if acc.active {
                palette.colors.accent
            } else {
                palette.colors.badge_muted
            };
            let mini_avatar = container(
                text(acc_initials)
                    .size(11)
                    .font(style::font_bold())
                    .color(Color::WHITE),
            )
            .center_x(Length::Fixed(28.0))
            .center_y(Length::Fixed(28.0))
            .style(move |_| style::avatar_circle(badge_bg, 28.0));

            let mut acc_row = row![
                mini_avatar,
                text(style::truncate_line(&acc.label, 20))
                    .size(13)
                    .font(if acc.active {
                        style::font_semibold()
                    } else {
                        style::font_regular()
                    })
                    .color(primary),
                space().width(Fill),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill);

            if acc.active {
                acc_row =
                    acc_row.push(icon(Icon::Check, 16.0, style::color(palette.colors.accent)));
            }
            let acc_id = acc.account_id.clone();
            let acc_id_window = acc.account_id.clone();
            let acc_active = acc.active;
            let select_button = button(acc_row)
                .on_press(Message::SelectAccount(acc_id))
                .padding(Padding::from([8.0, 16.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, acc_active, status));
            let window_button = button(icon(Icon::Window, 15.0, secondary))
                .on_press(Message::OpenAccountInNewWindow(acc_id_window))
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status));
            acc_col = acc_col.push(
                row![select_button, window_button]
                    .spacing(4.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
            );
        }
        menu_items = menu_items.push(acc_col).push(style::divider_h(palette));
    }

    let bookmark_count = app.active_bookmark_count();
    let bookmarks_badge = (bookmark_count > 0).then(|| {
        if bookmark_count > 99 {
            "99+".to_string()
        } else {
            bookmark_count.to_string()
        }
    });
    let local_folder_count = app.active_local_folders().len();
    let local_folders_badge = (local_folder_count > 0).then(|| local_folder_count.to_string());
    let pending_downloads =
        app.main.downloads.manager.active_count() + app.main.downloads.manager.queued_count();
    let downloads_badge = (pending_downloads > 0).then(|| {
        if pending_downloads > 99 {
            "99+".to_string()
        } else {
            pending_downloads.to_string()
        }
    });

    menu_items = menu_items
        .push(drawer_row(
            Icon::Globe,
            app.label(MessageKey::MainMenuNews),
            Message::OpenNews,
            palette,
            None,
        ))
        .push(drawer_row_with_badge(
            Icon::FolderOpen,
            "Local folders".to_string(),
            local_folders_badge,
            Message::OpenLocalFolders,
            palette,
            None,
        ))
        .push(drawer_row_with_badge(
            Icon::Bookmark,
            "Bookmarks".to_string(),
            bookmarks_badge,
            Message::OpenBookmarks,
            palette,
            None,
        ))
        .push(drawer_row_with_badge(
            Icon::Download,
            "Downloads".to_string(),
            downloads_badge,
            Message::OpenDownloads,
            palette,
            None,
        ))
        .push(drawer_row(
            Icon::User,
            app.label(MessageKey::MainMenuProfile),
            Message::OpenSettings(SettingsSection::Account),
            palette,
            None,
        ))
        .push(drawer_row(
            Icon::Settings,
            app.label(MessageKey::MainMenuSettings),
            Message::OpenSettingsHome,
            palette,
            None,
        ))
        .push(night_mode_row(dark, palette))
        .push(style::divider_h(palette))
        .push(drawer_row(
            Icon::Trash,
            app.label(MessageKey::MainMenuClearCache),
            Message::RequestClearCache,
            palette,
            None,
        ))
        .push(drawer_row(
            Icon::Info,
            app.label(MessageKey::MainMenuAbout),
            Message::OpenSettings(SettingsSection::About),
            palette,
            None,
        ))
        .push(drawer_row(
            Icon::Logout,
            app.label(MessageKey::MainMenuLogout),
            Message::LogoutPrompt,
            palette,
            Some(style::color(palette.colors.status_error)),
        ));

    let about = app.about_info();
    let footer = container(
        column![
            text(app.label(MessageKey::AppTitle))
                .size(12)
                .font(style::font_semibold())
                .color(secondary),
            text(about.build_label()).size(11).color(secondary),
        ]
        .spacing(2.0),
    )
    .padding(Padding::from([12.0, 16.0]))
    .width(Fill);

    let drawer = container(
        column![
            header,
            style::divider_h(palette),
            scrollable(menu_items)
                .height(Fill)
                .width(Fill)
                .style(move |_, status| style::thin_scrollable(&palette, status)),
            footer,
        ]
        .height(Fill)
        .width(Fill),
    )
    .width(Length::Fixed(style::DRAWER_WIDTH))
    .height(Fill)
    .style(move |_| style::drawer_panel(&palette));

    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(Message::CloseDrawer);

    row![drawer, backdrop].width(Fill).height(Fill).into()
}

fn drawer_row<'a>(
    glyph: Icon,
    label: String,
    on_press: Message,
    palette: ThemePalette,
    tint_override: Option<Color>,
) -> Element<'a, Message> {
    drawer_row_with_badge(glyph, label, None, on_press, palette, tint_override)
}

fn drawer_row_with_badge<'a>(
    glyph: Icon,
    label: String,
    badge: Option<String>,
    on_press: Message,
    palette: ThemePalette,
    tint_override: Option<Color>,
) -> Element<'a, Message> {
    let icon_color = tint_override.unwrap_or_else(|| style::color(palette.colors.text_secondary));
    let label_color = tint_override.unwrap_or_else(|| style::color(palette.colors.text_primary));
    let mut content = row![
        icon(glyph, 20.0, icon_color),
        text(label)
            .size(14)
            .font(style::font_medium())
            .color(label_color),
    ]
    .spacing(16.0)
    .align_y(Alignment::Center)
    .width(Fill);
    if let Some(count) = badge {
        let bg = style::color(palette.colors.accent);
        content = content.push(space().width(Fill)).push(
            container(
                text(count)
                    .size(11)
                    .font(style::font_semibold())
                    .color(Color::WHITE),
            )
            .padding(Padding::from([2.0, 7.0]))
            .style(move |_| style::pill_badge(bg, Color::WHITE)),
        );
    }
    button(content)
        .on_press(on_press)
        .padding(Padding::from([11.0, 18.0]))
        .width(Fill)
        .style(move |_, status| style::list_item_button(&palette, false, status))
        .into()
}

fn night_mode_row<'a>(dark: bool, palette: ThemePalette) -> Element<'a, Message> {
    let icon_color = style::color(palette.colors.text_secondary);
    let label_color = style::color(palette.colors.text_primary);
    let track_bg = if dark {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.badge_muted)
    };
    let knob = container(space())
        .width(Length::Fixed(14.0))
        .height(Length::Fixed(14.0))
        .style(|_| {
            container::Style::default()
                .background(Color::WHITE)
                .border(iced::Border::default().rounded(7.0))
        });

    let switch = container(
        row![
            if dark {
                Element::from(space().width(Fill))
            } else {
                Element::from(space().width(Length::Fixed(0.0)))
            },
            knob,
            if dark {
                Element::from(space().width(Length::Fixed(0.0)))
            } else {
                Element::from(space().width(Fill))
            },
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .width(Length::Fixed(34.0))
    .height(Length::Fixed(18.0))
    .padding(2.0)
    .style(move |_| style::pill_badge(track_bg, Color::WHITE));

    let glyph = if dark { Icon::Sun } else { Icon::Moon };

    button(
        row![
            icon(glyph, 20.0, icon_color),
            text("Night Mode")
                .size(14)
                .font(style::font_medium())
                .color(label_color),
            space().width(Fill),
            switch,
        ]
        .spacing(16.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::ToggleNightMode)
    .padding(Padding::from([11.0, 18.0]))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}
