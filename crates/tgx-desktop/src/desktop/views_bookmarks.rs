//! Local bookmark manager overlay: saved message list, jump-to-message,
//! copy/delete actions, clear-all, and JSON/Markdown export.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, Column, Row,
};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_desktop::bookmarks::{format_timestamp, BookmarkEntry, BookmarkExportFormat};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

const MODAL_MAX_WIDTH: f32 = 680.0;
const MODAL_MAX_HEIGHT: f32 = 660.0;

pub fn bookmarks_modal<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    if !app.bookmarks.open {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let entries = app.active_bookmarks();
    let count = entries.len();

    let header_badge = container(icon(Icon::Bookmark, 18.0, accent))
        .center_x(Length::Fixed(36.0))
        .center_y(Length::Fixed(36.0))
        .style(move |_| {
            container::Style::default()
                .background(style::color_alpha(palette.colors.accent, 0.14))
                .border(Border::default().rounded(10.0))
        });

    let subtitle = if count == 0 {
        "Local bookmarks on this device".to_string()
    } else {
        format!(
            "{count} saved message{} · stored locally",
            if count == 1 { "" } else { "s" }
        )
    };
    let header = container(
        row![
            header_badge,
            column![
                text("Bookmarks")
                    .size(17)
                    .font(style::font_semibold())
                    .color(primary),
                text(subtitle).size(12).color(secondary),
            ]
            .spacing(2.0),
            space().width(Fill),
            button(icon(Icon::Close, 18.0, secondary))
                .on_press(Message::CloseBookmarks)
                .padding(7.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([16.0, 20.0]))
    .width(Fill);

    let toolbar = bookmarks_toolbar(count, palette);
    let toolbar_section = container(toolbar)
        .padding(Padding {
            top: 12.0,
            right: 20.0,
            bottom: 12.0,
            left: 20.0,
        })
        .width(Fill);

    let mut content = Column::new().spacing(10.0).width(Fill);
    if let Some(notice) = app.bookmarks.notice.as_ref() {
        content = content.push(notice_banner(
            notice,
            app.bookmarks.last_export_path.is_some(),
            palette,
        ));
    }

    let body: Element<'_, Message> = if entries.is_empty() {
        empty_state(palette)
    } else {
        let mut list = Column::new().spacing(10.0).width(Fill);
        for entry in entries {
            list = list.push(bookmark_row(entry, palette));
        }
        let padded_list = container(list)
            .padding(Padding {
                top: 2.0,
                right: 20.0,
                bottom: 20.0,
                left: 20.0,
            })
            .width(Fill);
        scrollable(padded_list)
            .height(Length::Shrink)
            .width(Fill)
            .style(move |_, status| style::thin_scrollable(&palette, status))
            .into()
    };
    content = content.push(body);

    let modal =
        container(column![header, style::divider_h(palette), toolbar_section, content].width(Fill))
            .width(Fill)
            .max_width(MODAL_MAX_WIDTH)
            .max_height(MODAL_MAX_HEIGHT)
            .style(move |_| {
                let mut card = style::modal_card(&palette);
                card.border = Border::default()
                    .color(style::color_alpha(palette.colors.border, 0.9))
                    .width(1.0)
                    .rounded(14.0);
                card
            });

    Some(centered(modal.into(), Message::CloseBookmarks, palette))
}

fn bookmarks_toolbar<'a>(count: usize, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let mut actions = Row::new().spacing(6.0).align_y(Alignment::Center);
    if count > 0 {
        actions = actions.push(
            button(
                row![
                    icon(Icon::Trash, 13.0, secondary),
                    text("Clear all").size(11).color(secondary),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ClearBookmarks)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    let export_enabled = count > 0;
    actions = actions
        .push(
            button(
                row![
                    icon(Icon::Document, 13.0, accent),
                    text("Export JSON").size(11).color(accent),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press_maybe(
                export_enabled.then_some(Message::ExportBookmarks(BookmarkExportFormat::Json)),
            )
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::outline_button(&palette, status)),
        )
        .push(
            button(
                row![
                    icon(Icon::Document, 13.0, accent),
                    text("Export Markdown").size(11).color(accent),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press_maybe(
                export_enabled.then_some(Message::ExportBookmarks(BookmarkExportFormat::Markdown)),
            )
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::outline_button(&palette, status)),
        );

    row![
        text(format!(
            "{count} bookmark{}",
            if count == 1 { "" } else { "s" }
        ))
        .size(12)
        .font(style::font_semibold())
        .color(primary),
        space().width(Fill),
        actions,
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn notice_banner<'a>(
    notice: &'a tgx_desktop::bookmarks::BookmarkNotice,
    has_export_folder: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let tint = if notice.is_error {
        palette.colors.status_error
    } else {
        palette.colors.status_online
    };
    let fg = style::color(tint);
    let glyph = if notice.is_error {
        Icon::Info
    } else {
        Icon::Check
    };
    let mut row = row![
        icon(glyph, 14.0, fg),
        text(style::truncate_width(&notice.text, 440.0, 12.0))
            .size(12)
            .color(fg),
        space().width(Fill),
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .width(Fill);
    if has_export_folder {
        row = row.push(
            button(text("Open folder").size(11).color(accent))
                .on_press(Message::BookmarkOpenExportFolder)
                .padding(Padding::from([4.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    row = row.push(
        button(icon(Icon::Close, 14.0, secondary))
            .on_press(Message::DismissBookmarkNotice)
            .padding(4.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );
    container(row)
        .padding(Padding::from([8.0, 12.0]))
        .width(Fill)
        .style(move |_| {
            container::Style::default()
                .background(style::color_alpha(tint, 0.12))
                .border(
                    Border::default()
                        .color(style::color_alpha(tint, 0.35))
                        .width(1.0)
                        .rounded(8.0),
                )
        })
        .into()
}

fn bookmark_row<'a>(entry: &'a BookmarkEntry, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let badge = container(icon(Icon::Bookmark, 14.0, accent))
        .center_x(Length::Fixed(28.0))
        .center_y(Length::Fixed(28.0))
        .style(move |_| {
            container::Style::default()
                .background(style::color_alpha(palette.colors.accent, 0.12))
                .border(Border::default().rounded(8.0))
        });

    let snippet = if entry.preview.trim().is_empty() {
        "No text preview".to_string()
    } else {
        style::truncate_line(&entry.preview, 130)
    };
    let mut details = Column::new()
        .spacing(5.0)
        .width(Fill)
        .push(
            row![
                badge,
                text(style::truncate_line(&entry.chat_name, 48))
                    .size(13)
                    .font(style::font_semibold())
                    .color(primary),
                space().width(Fill),
                text(format_timestamp(entry.date)).size(10).color(secondary),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .push(text(snippet).size(12).color(primary));

    if let Some(link) = entry.link.as_deref().filter(|link| !link.trim().is_empty()) {
        details = details.push(
            row![
                icon(Icon::Link, 12.0, accent),
                text(style::truncate_line(link, 110)).size(11).color(accent),
            ]
            .spacing(5.0)
            .align_y(Alignment::Center),
        );
    }
    details = details.push(
        text(format!("Saved {}", format_timestamp(entry.saved_at)))
            .size(10)
            .color(secondary),
    );

    let mut actions = Row::new().spacing(6.0).align_y(Alignment::Center);
    actions = actions.push(
        button(
            row![
                icon(Icon::ChevronRight, 13.0, Color::WHITE),
                text("Open").size(11).color(Color::WHITE),
            ]
            .spacing(4.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::OpenBookmark(entry.peer_id, entry.message_id))
        .padding(Padding::from([6.0, 10.0]))
        .style(move |_, status| style::primary_button(&palette, status)),
    );
    if let Some(link) = entry.link.clone().filter(|link| !link.trim().is_empty()) {
        actions = actions.push(
            button(
                row![
                    icon(Icon::Link, 13.0, accent),
                    text("Copy link").size(11).color(accent),
                ]
                .spacing(4.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CopyText(link))
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    if !entry.text.trim().is_empty() {
        actions = actions.push(
            button(
                row![
                    icon(Icon::Copy, 13.0, secondary),
                    text("Copy text").size(11).color(secondary),
                ]
                .spacing(4.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::CopyText(entry.text.clone()))
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    actions = actions.push(space().width(Fill)).push(
        button(
            row![
                icon(Icon::Trash, 13.0, secondary),
                text("Delete").size(11).color(secondary),
            ]
            .spacing(4.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::RemoveBookmark(entry.peer_id, entry.message_id))
        .padding(Padding::from([5.0, 10.0]))
        .style(move |_, status| style::secondary_button(&palette, status)),
    );

    container(column![details, actions].spacing(10.0).width(Fill))
        .padding(Padding::from([12.0, 14.0]))
        .width(Fill)
        .style(move |_| {
            container::Style::default()
                .background(style::color(palette.colors.surface_alt))
                .border(
                    Border::default()
                        .color(style::color_alpha(palette.colors.border, 0.85))
                        .width(1.0)
                        .rounded(10.0),
                )
        })
        .into()
}

fn empty_state<'a>(palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let badge = container(icon(
        Icon::Bookmark,
        28.0,
        style::color_alpha(palette.colors.accent, 0.85),
    ))
    .center_x(Length::Fixed(58.0))
    .center_y(Length::Fixed(58.0))
    .style(move |_| {
        container::Style::default()
            .background(style::color_alpha(palette.colors.accent, 0.10))
            .border(Border::default().rounded(29.0))
    });

    container(
        column![
            badge,
            text("No bookmarks yet")
                .size(15)
                .font(style::font_semibold())
                .color(primary),
            text("Right-click any message and choose Bookmark to keep it here for quick access.")
                .size(12)
                .color(secondary)
                .align_x(iced::alignment::Horizontal::Center),
        ]
        .spacing(10.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([42.0, 32.0]))
    .width(Fill)
    .center_x(Fill)
    .into()
}

fn centered<'a>(
    modal: Element<'a, Message>,
    on_dismiss: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(on_dismiss);
    let modal_shield = mouse_area(modal).on_press(Message::Noop);
    stack![
        backdrop,
        container(modal_shield)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(24.0),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}
