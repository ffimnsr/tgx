//! Telegram Desktop chat list column: docked search header, compact folder strip
//! (in Medium/Narrow modes), connection banner, and virtualized 64px chat rows.

use iced::widget::text::Wrapping;
use iced::widget::{
    button, column, container, row, scrollable, space, text, text_input, Column, Row,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::chat_list::{
    format_unread_count, ChatRow, ChatSearchTab, SearchPhase, DEFAULT_OVERSCAN, DEFAULT_ROW_HEIGHT,
};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ChatListKey {
    Top,
    Row(usize),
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

    let search_active = app.main.chat_list.search().is_active();
    let active_tab = app.main.chat_list.search_tab();
    let posts_intro_active = search_active
        && active_tab == ChatSearchTab::Posts
        && !app.main.chat_list.posts_search_started();

    if posts_intro_active {
        pane = pane.push(posts_search_intro(app, palette));
    } else if search_active {
        if app.main.chat_list.row_count() == 0 {
            pane = pane.push(search_empty_state(app, palette));
        } else {
            pane = pane.push(search_results_list(app, palette));
        }
    } else {
        let (range, rows) = app.main.chat_list.visible_rows();
        if rows.is_empty() {
            let key = app
                .main
                .chat_list
                .status()
                .message_key()
                .unwrap_or(MessageKey::MainNoChats);
            pane = pane.push(
                container(
                    column![
                        icon(Icon::FolderAll, 32.0, secondary),
                        text(app.label(key)).size(14).color(secondary),
                    ]
                    .spacing(10.0)
                    .align_x(Alignment::Center),
                )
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
            for (index, row_item) in rows.into_iter().enumerate() {
                let key = ChatListKey::Row(index);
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

const SEARCH_SECTION_HEIGHT: f32 = 28.0;

enum SearchDisplayItem {
    Header {
        title: String,
        right: Option<String>,
    },
    Row(ChatRow),
}

fn search_empty_state<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let tab = app.main.chat_list.search_tab();
    let phase = app.main.chat_list.search_phase();
    let loading_search = matches!(phase, SearchPhase::Debouncing | SearchPhase::Searching);
    let (key, show_query) = if loading_search {
        (MessageKey::MainSearching, false)
    } else {
        search_empty_key(tab)
    };
    let mut empty = column![
        icon(Icon::Search, 32.0, secondary),
        text(app.label(key)).size(14).color(secondary),
    ]
    .spacing(10.0)
    .align_x(Alignment::Center);
    if !loading_search && show_query {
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
    container(empty)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(20.0)
        .into()
}

fn search_results_list<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let tab = app.main.chat_list.search_tab();
    let rows = app.main.chat_list.rows();
    let dialog_count = app.main.chat_list.search_dialog_row_count();
    let global_count = app.main.chat_list.global_peer_result_count();
    let message_count = app.main.chat_list.search_message_hit_count();
    let mut iter = rows.into_iter();
    let mut items = Vec::new();
    for _ in 0..dialog_count {
        if let Some(row) = iter.next() {
            items.push(SearchDisplayItem::Row(row));
        }
    }
    if global_count > 0
        && matches!(
            tab,
            ChatSearchTab::Chats | ChatSearchTab::Channels | ChatSearchTab::Apps
        )
    {
        items.push(SearchDisplayItem::Header {
            title: app.label(MessageKey::MainSearchGlobalResults).to_string(),
            right: None,
        });
        for _ in 0..global_count {
            if let Some(row) = iter.next() {
                items.push(SearchDisplayItem::Row(row));
            }
        }
    }
    if message_count > 0
        && matches!(
            tab,
            ChatSearchTab::Chats | ChatSearchTab::Channels | ChatSearchTab::Posts
        )
    {
        let (title, right) = if tab == ChatSearchTab::Posts {
            (
                app.label(MessageKey::MainPostsSearchPublicPosts)
                    .to_string(),
                None,
            )
        } else {
            let key = if message_count == 1 {
                MessageKey::MainSearchFoundOne
            } else {
                MessageKey::MainSearchFoundOther
            };
            (
                key_text(
                    app,
                    key,
                    &[("count".to_string(), message_count.to_string())],
                ),
                (tab == ChatSearchTab::Chats)
                    .then(|| app.label(MessageKey::MainFoldersAll).to_string()),
            )
        };
        items.push(SearchDisplayItem::Header { title, right });
        for _ in 0..message_count {
            if let Some(row) = iter.next() {
                items.push(SearchDisplayItem::Row(row));
            }
        }
    }
    for row in iter {
        items.push(SearchDisplayItem::Row(row));
    }

    let heights: Vec<f32> = items
        .iter()
        .map(|item| match item {
            SearchDisplayItem::Header { .. } => SEARCH_SECTION_HEIGHT,
            SearchDisplayItem::Row(_) => DEFAULT_ROW_HEIGHT,
        })
        .collect();
    let scroll = app.main.chat_list.scroll_offset();
    let viewport = app.main.chat_list.viewport_height();
    let overscan = DEFAULT_OVERSCAN as f32 * DEFAULT_ROW_HEIGHT;
    let start_y = (scroll - overscan).max(0.0);
    let end_y = scroll + viewport + overscan;
    let mut first = None;
    let mut last = 0;
    let mut cursor = 0.0;
    for (index, height) in heights.iter().enumerate() {
        let next = cursor + height;
        if next > start_y && cursor < end_y {
            if first.is_none() {
                first = Some(index);
            }
            last = index;
        }
        cursor = next;
    }
    let Some(first) = first else {
        return container(space()).width(Fill).height(Fill).into();
    };
    let top: f32 = heights[..first].iter().sum();
    let bottom: f32 = heights[last + 1..].iter().sum();
    let mut children = Vec::with_capacity(last - first + 3);
    if top > 0.0 {
        children.push((
            ChatListKey::Top,
            Element::from(space().height(Length::Fixed(top))),
        ));
    }
    for (index, item) in items
        .into_iter()
        .enumerate()
        .skip(first)
        .take(last - first + 1)
    {
        let key = ChatListKey::Row(index);
        let element = match item {
            SearchDisplayItem::Header { title, right } => {
                search_section_header(palette, title, right)
            }
            SearchDisplayItem::Row(row) => chat_row(app, row, palette),
        };
        children.push((key, element));
    }
    if bottom > 0.0 {
        children.push((
            ChatListKey::Bottom,
            Element::from(space().height(Length::Fixed(bottom))),
        ));
    }
    let list = KeyedColumn::new(children).spacing(0.0).width(Fill);
    scrollable(list)
        .id(iced::widget::Id::new(CHAT_LIST_SCROLL_ID))
        .width(Fill)
        .height(Fill)
        .style(move |_, status| style::thin_scrollable(&palette, status))
        .on_scroll(|viewport| {
            Message::ChatListScrolled(viewport.absolute_offset().y, viewport.bounds().height)
        })
        .into()
}

fn search_section_header(
    palette: ThemePalette,
    title: String,
    right: Option<String>,
) -> Element<'static, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let mut bar = Row::new()
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill);
    bar = bar.push(
        text(title)
            .size(11)
            .font(style::font_semibold())
            .color(secondary),
    );
    if let Some(right) = right {
        bar = bar
            .push(space().width(Fill))
            .push(text(right).size(11).color(secondary));
    }
    container(bar)
        .height(Length::Fixed(SEARCH_SECTION_HEIGHT))
        .center_y(Length::Fill)
        .padding(Padding::from([0.0, 12.0]))
        .width(Fill)
        .style(move |_| {
            container::Style::default().background(style::color(palette.colors.surface_alt))
        })
        .into()
}

fn search_empty_key(tab: ChatSearchTab) -> (MessageKey, bool) {
    match tab {
        ChatSearchTab::Downloads | ChatSearchTab::Files => (MessageKey::MainSearchNoFiles, false),
        ChatSearchTab::Links => (MessageKey::MainSearchNoLinks, false),
        ChatSearchTab::Music => (MessageKey::MainSearchNoMusic, false),
        ChatSearchTab::Voice => (MessageKey::MainSearchNoVoice, false),
        _ => (MessageKey::MainSearchNoResultsTitle, true),
    }
}

fn posts_search_intro<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let query = app.main.chat_list.search().query().trim().to_string();
    let flood = app.main.chat_list.posts_flood();
    let limit_reached = flood.is_some_and(|state| state.remains == 0);
    let title_key = if limit_reached {
        MessageKey::MainPostsSearchLimitTitle
    } else {
        MessageKey::MainPostsSearchTitle
    };
    let subtitle = if limit_reached {
        let count = flood.map(|state| state.total_daily).unwrap_or(0);
        let key = if count == 1 {
            MessageKey::MainPostsSearchLimitAboutOne
        } else {
            MessageKey::MainPostsSearchLimitAboutOther
        };
        key_text(app, key, &[("count".to_string(), count.to_string())])
    } else {
        app.label(MessageKey::MainPostsSearchStart).to_string()
    };
    let button_label = key_text(
        app,
        MessageKey::MainPostsSearchButton,
        &[("query".to_string(), query)],
    );
    let button = button(
        text(format!("{button_label}  ›"))
            .size(13)
            .font(style::font_semibold()),
    )
    .on_press_maybe((!limit_reached).then_some(Message::ChatSearchPostsSearch))
    .padding(Padding::from([9.0, 24.0]))
    .style(move |_, status| style::primary_button(&palette, status));

    let footer = flood.and_then(|state| {
        if state.remains > 0 {
            let key = if state.remains == 1 {
                MessageKey::MainPostsSearchRemainingOne
            } else {
                MessageKey::MainPostsSearchRemainingOther
            };
            Some(key_text(
                app,
                key,
                &[("count".to_string(), state.remains.to_string())],
            ))
        } else {
            state.wait_till.map(|until| {
                key_text(
                    app,
                    MessageKey::MainPostsSearchUnlock,
                    &[("duration".to_string(), format_countdown(until))],
                )
            })
        }
    });

    let mut intro = column![
        text(app.label(title_key))
            .size(16)
            .font(style::font_semibold())
            .color(style::color(palette.colors.text_primary)),
        text(subtitle).size(12).color(secondary),
    ]
    .spacing(8.0)
    .align_x(Alignment::Center);
    intro = intro.push(button);
    if let Some(footer) = footer {
        intro = intro.push(text(footer).size(11).color(secondary));
    }
    container(intro)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(20.0)
        .into()
}

fn format_countdown(until_unix: i64) -> String {
    let now = tgx_core::session::unix_timestamp() as i64;
    let delta = (until_unix - now).max(0);
    let hours = delta / 3600;
    let minutes = (delta % 3600) / 60;
    let seconds = delta % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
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
