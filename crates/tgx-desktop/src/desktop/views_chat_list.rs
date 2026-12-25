//! Telegram Desktop chat list column: docked search header, compact folder strip
//! (in Medium/Narrow modes), connection banner, and virtualized 64px chat rows.

use iced::widget::text::Wrapping;
use iced::widget::{
    button, column, container, row, scrollable, space, text, text_input, Column, Row,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::chat_list::{format_unread_count, ChatRow, ChatSearchTab, DEFAULT_ROW_HEIGHT};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::{FolderRailPlacement, LayoutMode};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::keyed_column::KeyedColumn;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::view::{error_text, key_text};
use super::views_bubble_ui;
use super::views_rail;
use super::Message;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChatListKey {
    Top,
    Row(i64),
    Bottom,
}

pub(super) const CHAT_LIST_SCROLL_ID: &str = "tgx-chat-list";

pub(super) fn scroll_to_top() -> iced::Task<Message> {
    iced::widget::operation::scroll_to(
        iced::widget::Id::new(CHAT_LIST_SCROLL_ID),
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

pub fn chat_list_pane<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let show_hamburger = app.main.layout.folder_rail != FolderRailPlacement::Side;
    let secondary = style::color(palette.colors.text_secondary);

    let mut top_row = row![].spacing(8.0).align_y(Alignment::Center).width(Fill);
    if show_hamburger {
        top_row = top_row.push(
            button(icon(Icon::Menu, 20.0, secondary))
                .on_press(Message::ToggleDrawer)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    let query = app.main.chat_list.search().query();
    let mut pill_row = row![
        icon(Icon::Search, 15.0, secondary),
        text_input(&app.label(MessageKey::MainSearchPlaceholder), query)
            .on_input(Message::ChatSearch)
            .on_submit(Message::ChatSearchSubmit)
            .padding(Padding::from([6.0, 4.0]))
            .size(13)
            .style(move |_, status| style::composer_input(&palette, status))
            .width(Fill),
    ]
    .spacing(6.0)
    .align_y(Alignment::Center)
    .width(Fill);

    if !query.is_empty() {
        pill_row = pill_row.push(
            button(icon(Icon::Close, 14.0, secondary))
                .on_press(Message::ClearChatSearch)
                .padding(4.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    let search_pill = container(pill_row)
        .padding(Padding::from([0.0, 12.0]))
        .center_y(Length::Fixed(34.0))
        .width(Fill)
        .style(move |_| style::search_pill(&palette));

    top_row = top_row.push(search_pill);

    if query.is_empty() {
        top_row = top_row.push(
            button(icon(Icon::Refresh, 16.0, secondary))
                .on_press(Message::RefreshChats)
                .padding(7.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    let header = container(top_row)
        .padding(Padding::from([0.0, 10.0]))
        .center_y(Length::Fixed(style::HEADER_HEIGHT))
        .width(Fill);

    let mut pane = Column::new().height(Fill).width(Fill);
    pane = pane.push(header);

    if !query.is_empty() {
        pane = pane.push(search_tabs_bar(app, palette));
    } else if app.main.layout.folder_rail != FolderRailPlacement::Side {
        pane = pane.push(views_rail::compact_folder_strip(app, palette));
    }

    if let Some(banner_key) = app.main.banner.message_key() {
        let banner_text = if let Some(seconds) = app.main.banner.flood_seconds() {
            key_text(
                app,
                banner_key,
                &[("seconds".to_string(), seconds.to_string())],
            )
        } else {
            error_text(app, banner_key)
        };
        let mut banner_row = row![
            text(banner_text)
                .size(12)
                .font(style::font_medium())
                .color(style::color(palette.colors.text_primary)),
            space().width(Fill),
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill);
        if banner_key == MessageKey::Offline {
            banner_row = banner_row.push(
                button(
                    text(app.label(MessageKey::Retry))
                        .size(11)
                        .font(style::font_semibold())
                        .color(style::color(palette.colors.accent)),
                )
                .on_press(Message::ReconnectRuntime)
                .padding(Padding::from([3.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
            );
        }
        pane = pane.push(
            container(banner_row)
                .padding(Padding::from([6.0, 12.0]))
                .width(Fill)
                .style(move |_| style::banner(&palette)),
        );
    }

    let (range, rows) = app.main.chat_list.visible_rows();
    if rows.is_empty() {
        let searching = app.main.chat_list.search().is_active();
        let key = if searching {
            MessageKey::MainSearchNoResultsTitle
        } else {
            app.main
                .chat_list
                .status()
                .message_key()
                .unwrap_or(MessageKey::MainNoChats)
        };
        let icon_kind = if searching {
            Icon::Search
        } else {
            Icon::FolderAll
        };
        let mut empty = column![
            icon(icon_kind, 32.0, secondary),
            text(app.label(key)).size(14).color(secondary),
        ]
        .spacing(10.0)
        .align_x(Alignment::Center);
        if searching {
            empty = empty.push(
                text(key_text(
                    app,
                    MessageKey::MainSearchNoResultsQuery,
                    &[(
                        "query".to_string(),
                        app.main.chat_list.search().query().to_string(),
                    )],
                ))
                .size(12)
                .color(secondary),
            );
        }
        pane = pane.push(
            container(empty)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .center_y(Fill)
                .padding(20.0),
        );
    } else {
        let total = app.main.chat_list.row_count();
        let top = range.start as f32 * DEFAULT_ROW_HEIGHT;
        let bottom = total.saturating_sub(range.end) as f32 * DEFAULT_ROW_HEIGHT;
        let mut children = Vec::with_capacity(rows.len() + 2);
        children.push((
            ChatListKey::Top,
            Element::from(space().height(Length::Fixed(top))),
        ));
        for row_item in rows {
            let key = ChatListKey::Row(row_item.peer_id.0);
            children.push((key, chat_row(app, row_item, palette)));
        }
        children.push((
            ChatListKey::Bottom,
            Element::from(space().height(Length::Fixed(bottom))),
        ));
        let list = KeyedColumn::new(children).spacing(0.0).width(Fill);
        pane = pane.push(
            scrollable(list)
                .id(iced::widget::Id::new(CHAT_LIST_SCROLL_ID))
                .width(Fill)
                .height(Fill)
                .style(move |_, status| style::thin_scrollable(&palette, status))
                .on_scroll(|viewport| {
                    Message::ChatListScrolled(
                        viewport.absolute_offset().y,
                        viewport.bounds().height,
                    )
                }),
        );
    }

    let width = match app.main.layout.mode {
        LayoutMode::Wide => Length::Fixed(style::CHAT_LIST_WIDTH_WIDE),
        LayoutMode::Medium => Length::Fixed(style::CHAT_LIST_WIDTH_MEDIUM),
        LayoutMode::Narrow => Fill,
    };

    container(pane)
        .width(width)
        .height(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn chat_list_width(app: &App) -> f32 {
    match app.main.layout.mode {
        LayoutMode::Wide => style::CHAT_LIST_WIDTH_WIDE,
        LayoutMode::Medium => style::CHAT_LIST_WIDTH_MEDIUM,
        LayoutMode::Narrow => app.main.width as f32,
    }
}

fn search_tabs_bar<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let active_tab = app.main.chat_list.search_tab();
    let mut strip = Row::new().spacing(2.0).padding(Padding::from([0.0, 8.0]));
    for tab in ChatSearchTab::ALL {
        let active = *tab == active_tab;
        let label_color = if active {
            style::color(palette.colors.text_primary)
        } else {
            style::color(palette.colors.text_secondary)
        };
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
        let tab_btn = button(
            column![
                container(
                    text(app.label(tab.label_key()))
                        .size(13)
                        .font(if active {
                            style::font_semibold()
                        } else {
                            style::font_regular()
                        })
                        .color(label_color),
                )
                .padding(Padding::from([8.0, 8.0])),
                underline,
            ]
            .align_x(Alignment::Center),
        )
        .on_press(Message::ChatSearchTab(*tab))
        .padding(0)
        .style(move |_, status| style::list_item_button(&palette, false, status));
        strip = strip.push(tab_btn);
    }
    column![
        scrollable(strip)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .style(move |_, status| style::thin_scrollable(&palette, status))
            .width(Fill),
        style::divider_h(palette),
    ]
    .width(Fill)
    .into()
}

fn chat_details_width(app: &App) -> f32 {
    (chat_list_width(app) - 20.0 - 46.0 - 10.0).max(80.0)
}

fn chat_row<'a>(app: &'a App, row_data: ChatRow, palette: ThemePalette) -> Element<'a, Message> {
    let selected = app.main.chat_pane.peer_id == Some(row_data.peer_id);
    let title_color = if selected {
        Color::WHITE
    } else {
        style::color(palette.colors.text_primary)
    };
    let meta_color = if selected {
        Color::from_rgba(1.0, 1.0, 1.0, 0.82)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let preview_color = if row_data.typing {
        if selected {
            Color::WHITE
        } else {
            style::color(palette.colors.accent)
        }
    } else {
        meta_color
    };

    let avatar = style::avatar_widget(
        row_data.avatar_path.as_deref(),
        row_data.avatar_initials,
        row_data.avatar_color,
        46.0,
        16,
    );

    let details_width = chat_details_width(app);
    let time_reserve = row_data
        .last_message_time
        .as_ref()
        .map_or(0.0, |time| style::estimate_text_width(time, 11.0) + 5.0);
    let mute_reserve = if row_data.muted { 13.0 + 5.0 } else { 0.0 };
    let title_width = (details_width - time_reserve - mute_reserve - 2.0).max(40.0);
    let title_text = style::truncate_width(&row_data.title, title_width, 14.0);
    let mut top_line = row![container(
        text(title_text)
            .size(14)
            .font(style::font_semibold())
            .color(title_color)
            .wrapping(Wrapping::None),
    )
    .width(Fill)
    .clip(true)]
    .spacing(5.0)
    .align_y(Alignment::Center)
    .width(Fill);

    if row_data.muted {
        top_line = top_line.push(icon(Icon::Mute, 13.0, meta_color));
    }
    if let Some(time) = &row_data.last_message_time {
        top_line = top_line.push(text(time.clone()).size(11).color(meta_color));
    }

    let trailing_reserve = if row_data.unread_count > 0 {
        let count_str = format_unread_count(row_data.unread_count);
        style::estimate_text_width(&count_str, 11.0) + 12.0 + 6.0
    } else if row_data.pinned {
        13.0 + 6.0
    } else {
        0.0
    };
    let preview_width = (details_width - trailing_reserve - 2.0).max(40.0);
    let preview_source = if row_data.typing {
        app.label(MessageKey::MainTyping)
    } else {
        row_data.last_message.clone()
    };
    let preview_text = style::truncate_width(&preview_source, preview_width, 13.0);
    let preview = container(
        text(preview_text)
            .size(13)
            .color(preview_color)
            .width(Fill)
            .wrapping(Wrapping::None),
    )
    .width(Fill)
    .clip(true);

    let mut bottom_line = row![preview]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill);

    if row_data.unread_count > 0 {
        let count_str = format_unread_count(row_data.unread_count);
        let (badge_bg, badge_fg) = if selected {
            (Color::WHITE, style::color(palette.colors.chat_active))
        } else if row_data.muted {
            (style::color(palette.colors.badge_muted), Color::WHITE)
        } else {
            (style::color(palette.colors.accent), Color::WHITE)
        };
        bottom_line = bottom_line.push(
            container(
                text(count_str)
                    .size(11)
                    .font(style::font_bold())
                    .color(badge_fg),
            )
            .padding(Padding::from([2.0, 6.0]))
            .style(move |_| style::pill_badge(badge_bg, badge_fg)),
        );
    } else if row_data.pinned {
        bottom_line = bottom_line.push(icon(Icon::Pin, 13.0, meta_color));
    }

    let details = column![top_line, bottom_line].spacing(4.0).width(Fill);

    let open_action = match row_data.message_id {
        Some(message_id) => Message::OpenChatAt(row_data.peer_id, message_id),
        None => match app
            .main
            .chat_list
            .search_deep_link_message(row_data.peer_id)
        {
            Some(message_id) => Message::OpenChatAt(row_data.peer_id, message_id),
            None => Message::OpenChat(row_data.peer_id),
        },
    };

    let peer_id = row_data.peer_id;
    let row_button: Element<'a, Message> = button(
        row![avatar, details]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .on_press(open_action)
    .width(Fill)
    .height(Length::Fixed(DEFAULT_ROW_HEIGHT))
    .padding(Padding::from([8.0, 10.0]))
    .style(move |_, status| style::chat_row_button(&palette, selected, status))
    .into();
    views_bubble_ui::right_click_anchor_at(row_button, move |position| {
        Message::OpenChatListContextMenu(peer_id, position)
    })
}
