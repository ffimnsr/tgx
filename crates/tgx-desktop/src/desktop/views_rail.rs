//! Telegram Desktop vertical folder rail (Wide) and compact horizontal folder
//! tabs (Medium / Narrow).

use iced::widget::{button, column, container, row, scrollable, space, stack, text, Column, Row};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::chat_list::FolderTab;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

/// Wide-mode 72px vertical folder rail with top hamburger menu and folder icons.
pub fn folder_rail<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let icon_tint = style::color(palette.colors.rail_icon);
    let menu_btn = button(
        container(icon(Icon::Menu, 22.0, icon_tint))
            .center_x(Fill)
            .center_y(Length::Fixed(style::HEADER_HEIGHT)),
    )
    .on_press(Message::ToggleDrawer)
    .width(Fill)
    .padding(0)
    .style(move |_, status| style::rail_button(&palette, false, status));

    let mut folders = Column::new().spacing(2.0).width(Fill);
    for tab in app.main.chat_list.folder_tabs_cached() {
        folders = folders.push(rail_folder_item(app, tab, palette));
    }
    folders = folders.push(rail_manage_folders_item(app, palette));

    let scrollable_folders = scrollable(folders)
        .height(Fill)
        .width(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ))
        .style(move |_, status| style::thin_scrollable(&palette, status));

    let bookmarks_active = app.bookmarks.open;
    let bookmarks_tint = if bookmarks_active {
        style::color(palette.colors.rail_active)
    } else {
        icon_tint
    };
    let bookmarks_btn = button(
        column![
            icon(Icon::Bookmark, 20.0, bookmarks_tint),
            text("Bookmarks".to_string()).size(10).color(bookmarks_tint),
        ]
        .spacing(4.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::OpenBookmarks)
    .width(Fill)
    .padding(Padding::from([10.0, 4.0]))
    .style(move |_, status| style::rail_button(&palette, bookmarks_active, status));

    let downloads_active = app.main.downloads.open;
    let downloads_tint = if downloads_active {
        style::color(palette.colors.rail_active)
    } else {
        icon_tint
    };
    let pending_downloads =
        app.main.downloads.manager.active_count() + app.main.downloads.manager.queued_count();
    let downloads_icon: Element<'_, Message> = if pending_downloads > 0 {
        let count_text = if pending_downloads > 99 {
            "99+".to_string()
        } else {
            pending_downloads.to_string()
        };
        let badge_bg = style::color(palette.colors.accent);
        let badge = container(
            text(count_text)
                .size(10)
                .font(style::font_bold())
                .color(Color::WHITE),
        )
        .padding(Padding::from([1.0, 5.0]))
        .style(move |_| style::pill_badge(badge_bg, Color::WHITE));

        stack![
            container(icon(Icon::Download, 20.0, downloads_tint))
                .center_x(Length::Fixed(48.0))
                .center_y(Length::Fixed(24.0)),
            container(badge)
                .align_right(Length::Fixed(48.0))
                .align_top(Length::Fixed(24.0)),
        ]
        .into()
    } else {
        container(icon(Icon::Download, 20.0, downloads_tint))
            .center_x(Length::Fixed(48.0))
            .center_y(Length::Fixed(24.0))
            .into()
    };

    let downloads_btn = button(
        column![
            downloads_icon,
            text("Downloads".to_string()).size(10).color(downloads_tint),
        ]
        .spacing(4.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::OpenDownloads)
    .width(Fill)
    .padding(Padding::from([10.0, 4.0]))
    .style(move |_, status| style::rail_button(&palette, downloads_active, status));

    let settings_btn = button(
        column![
            icon(Icon::Settings, 20.0, icon_tint),
            text(style::truncate_line(
                &app.label(MessageKey::MainMenuSettings),
                9,
            ))
            .size(10)
            .color(icon_tint),
        ]
        .spacing(4.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::OpenSettingsHome)
    .width(Fill)
    .padding(Padding::from([10.0, 4.0]))
    .style(move |_, status| style::rail_button(&palette, false, status));

    let rail_col = column![
        menu_btn,
        scrollable_folders,
        bookmarks_btn,
        downloads_btn,
        settings_btn
    ]
    .height(Fill)
    .width(Fill);

    container(rail_col)
        .width(Length::Fixed(style::RAIL_WIDTH))
        .height(Fill)
        .style(move |_| style::rail(&palette))
        .into()
}

fn rail_folder_item<'a>(
    app: &'a App,
    tab: &'a FolderTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let active = tab.active;
    let tint = if active {
        style::color(palette.colors.rail_active)
    } else {
        style::color(palette.colors.rail_icon)
    };
    let folder_icon = if tab.is_all() {
        Icon::FolderAll
    } else if tab.is_local() {
        Icon::FolderOpen
    } else {
        Icon::Folder
    };
    let title = tab
        .title_key()
        .map(|key| app.label(key))
        .unwrap_or_else(|| tab.title.clone());
    let short_title = style::truncate_line(&title, 9);

    let icon_with_badge: Element<'_, Message> = if tab.unread_count > 0 {
        let count_text = if tab.unread_count > 99 {
            "99+".to_string()
        } else {
            tab.unread_count.to_string()
        };
        let badge_bg = if active {
            style::color(palette.colors.rail_active)
        } else {
            style::color(palette.colors.accent)
        };
        let badge = container(
            text(count_text)
                .size(10)
                .font(style::font_bold())
                .color(Color::WHITE),
        )
        .padding(Padding::from([1.0, 5.0]))
        .style(move |_| style::pill_badge(badge_bg, Color::WHITE));

        stack![
            container(icon(folder_icon, 24.0, tint))
                .center_x(Length::Fixed(48.0))
                .center_y(Length::Fixed(28.0)),
            container(badge)
                .align_right(Length::Fixed(48.0))
                .align_top(Length::Fixed(28.0)),
        ]
        .into()
    } else {
        container(icon(folder_icon, 24.0, tint))
            .center_x(Length::Fixed(48.0))
            .center_y(Length::Fixed(28.0))
            .into()
    };

    let mut content = column![
        icon_with_badge,
        text(short_title)
            .size(11)
            .font(if active {
                style::font_semibold()
            } else {
                style::font_regular()
            })
            .color(tint),
    ]
    .spacing(2.0)
    .align_x(Alignment::Center)
    .width(Fill);
    if tab.is_local() {
        content = content.push(
            text("Local".to_string())
                .size(8)
                .font(style::font_semibold())
                .color(if active {
                    style::color(palette.colors.rail_active)
                } else {
                    style::color(palette.colors.accent)
                }),
        );
    }

    let indicator = container(space())
        .width(Length::Fixed(3.0))
        .height(Length::Fixed(if active { 28.0 } else { 0.0 }))
        .style(move |_| {
            container::Style::default()
                .background(style::color(palette.colors.rail_active))
                .border(iced::Border::default().rounded(2.0))
        });

    let on_press = match tab.local_folder_id {
        Some(local_id) => Message::ChooseLocalFolder(local_id),
        None => Message::ChooseFolder(tab.folder_id),
    };

    button(
        row![indicator, content]
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .on_press(on_press)
    .width(Fill)
    .padding(Padding::from([10.0, 2.0]))
    .style(move |_, status| style::rail_button(&palette, active, status))
    .into()
}

fn rail_manage_folders_item<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let active = app.local_folders.open;
    let tint = if active {
        style::color(palette.colors.rail_active)
    } else {
        style::color(palette.colors.text_secondary)
    };
    button(
        column![
            container(icon(Icon::FolderOpen, 20.0, tint))
                .center_x(Length::Fixed(48.0))
                .center_y(Length::Fixed(24.0)),
            text("Manage".to_string())
                .size(10)
                .font(style::font_medium())
                .color(tint),
        ]
        .spacing(3.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::OpenLocalFolders)
    .width(Fill)
    .padding(Padding::from([10.0, 2.0]))
    .style(move |_, status| style::rail_button(&palette, active, status))
    .into()
}

/// Compact horizontal folder strip shown above chat list in Medium / Narrow modes.
pub fn compact_folder_strip<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let tabs = app.main.chat_list.folder_tabs_cached();
    if tabs.len() <= 1 {
        return space().height(0.0).into();
    }
    let mut strip = Row::new().spacing(4.0).padding(Padding::from([0.0, 10.0]));
    for tab in tabs {
        let active = tab.active;
        let title = tab
            .title_key()
            .map(|key| app.label(key))
            .unwrap_or_else(|| tab.title.clone());
        let label_color = if active {
            style::color(palette.colors.accent)
        } else {
            style::color(palette.colors.text_secondary)
        };
        let mut tab_row = row![text(style::truncate_line(&title, 14))
            .size(13)
            .font(if active {
                style::font_semibold()
            } else {
                style::font_regular()
            })
            .color(label_color)]
        .spacing(5.0)
        .align_y(Alignment::Center);

        if tab.is_local() {
            tab_row = tab_row.push(text("Local").size(9).font(style::font_semibold()).color(
                if active {
                    label_color
                } else {
                    style::color(palette.colors.accent)
                },
            ));
        }

        if tab.unread_count > 0 {
            let bg = if active {
                style::color(palette.colors.accent)
            } else {
                style::color(palette.colors.badge_muted)
            };
            tab_row = tab_row.push(
                container(
                    text(tab.unread_count.to_string())
                        .size(10)
                        .font(style::font_bold())
                        .color(Color::WHITE),
                )
                .padding(Padding::from([1.0, 5.0]))
                .style(move |_| style::pill_badge(bg, Color::WHITE)),
            );
        }

        let underline = container(space())
            .width(Fill)
            .height(Length::Fixed(2.5))
            .style(move |_| {
                container::Style::default().background(if active {
                    style::color(palette.colors.accent)
                } else {
                    Color::TRANSPARENT
                })
            });

        let on_press = match tab.local_folder_id {
            Some(local_id) => Message::ChooseLocalFolder(local_id),
            None => Message::ChooseFolder(tab.folder_id),
        };
        let tab_btn = button(
            column![
                container(tab_row).padding(Padding::from([8.0, 8.0])),
                underline,
            ]
            .align_x(Alignment::Center),
        )
        .on_press(on_press)
        .padding(0)
        .style(move |_, status| style::list_item_button(&palette, false, status));

        strip = strip.push(tab_btn);
    }
    let manage_active = app.local_folders.open;
    let accent = style::color(palette.colors.accent);
    strip = strip.push(
        button(
            row![
                icon(Icon::FolderOpen, 15.0, accent),
                text("Folders".to_string())
                    .size(12)
                    .font(style::font_medium())
                    .color(accent),
            ]
            .spacing(5.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::OpenLocalFolders)
        .padding(Padding::from([8.0, 10.0]))
        .style(move |_, status| style::list_item_button(&palette, manage_active, status)),
    );

    column![
        scrollable(strip)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .width(Fill),
        style::divider_h(palette),
    ]
    .width(Fill)
    .into()
}
