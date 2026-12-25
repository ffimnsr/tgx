//! Telegram News section: For You / Added feeds, search, read frontier, and
//! post cards presented in the main shell.

use iced::widget::{button, column, container, row, scrollable, space, text, text_input, Column};
use iced::{Alignment, Border, Color, Element, Fill, Padding};

use tgx_core::model::{MediaKind, NewsFeedType};
use tgx_desktop::chat_list::{avatar_color, avatar_initials, format_time};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;
use tgx_desktop::NewsPostEntry;

use super::icons::{icon, Icon};
use super::style;
use super::views_rich_text::rich_message_body;
use super::{Desktop, Message};

pub fn news_view<'a>(
    _state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let news = &app.main.news;

    let header = row![
        button(icon(Icon::Menu, 20.0, secondary))
            .on_press(Message::ToggleDrawer)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        button(icon(Icon::Back, 20.0, secondary))
            .on_press(Message::CloseNews)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        icon(Icon::Globe, 20.0, accent),
        text(app.label(MessageKey::NewsTitle))
            .size(17)
            .font(style::font_semibold())
            .color(primary),
        space().width(Fill),
        button(icon(Icon::Refresh, 18.0, secondary))
            .on_press(Message::NewsReload)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(6.0)
    .align_y(Alignment::Center)
    .width(Fill);

    let header = container(header)
        .padding(Padding::from([8.0, 14.0]))
        .width(Fill)
        .style(move |_| style::surface(&palette));

    let tabs = row![
        news_tab_button(
            app.label(MessageKey::NewsForYou),
            news.active_tab == NewsFeedType::ForYou,
            NewsFeedType::ForYou,
            palette,
        ),
        news_tab_button(
            app.label(MessageKey::NewsAdded),
            news.active_tab == NewsFeedType::Added,
            NewsFeedType::Added,
            palette,
        ),
    ]
    .spacing(8.0)
    .padding(Padding::from([10.0, 16.0]))
    .width(Fill);

    let mut content = Column::new()
        .spacing(10.0)
        .padding(Padding::from([0.0, 16.0]));

    if news.active_tab == NewsFeedType::ForYou {
        let search = row![
            text_input(&app.label(MessageKey::NewsSearchPlaceholder), &news.query)
                .on_input(Message::NewsSearchInput)
                .on_submit(Message::NewsSearchSubmit)
                .padding(Padding::from([6.0, 10.0]))
                .size(13)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(icon(Icon::Search, 16.0, secondary))
                .on_press(Message::NewsSearchSubmit)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill);
        content = content.push(
            container(search)
                .padding(Padding::from([4.0, 10.0]))
                .width(Fill)
                .style(move |_| style::search_pill(&palette)),
        );
    }

    let pane = news.active_pane();
    if news.unavailable {
        content = content.push(
            text(app.label(MessageKey::NewsUnavailable))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    } else if pane.loading && !pane.loaded {
        content = content.push(
            text(app.label(MessageKey::BootLoading))
                .size(13)
                .color(secondary),
        );
    } else if pane.posts.is_empty() && news.load_failed {
        content = content.push(
            text(app.label(MessageKey::MainErrorTitle))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    } else if pane.posts.is_empty() {
        content = content.push(
            text(app.label(MessageKey::NewsEmpty))
                .size(13)
                .color(secondary),
        );
    } else {
        for entry in &pane.posts {
            content = content.push(news_post_card(entry, palette));
        }
    }

    if pane.has_more && !news.unavailable {
        content = content.push(
            button(
                text(app.label(MessageKey::NewsLoadMore))
                    .size(13)
                    .font(style::font_medium())
                    .color(accent),
            )
            .on_press_maybe((!pane.loading_more).then_some(Message::NewsLoadMore))
            .padding(Padding::from([7.0, 14.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }

    let body = scrollable(content)
        .height(Fill)
        .width(Fill)
        .style(move |_, status| style::thin_scrollable(&palette, status));

    container(column![header, tabs, body].height(Fill).width(Fill))
        .width(Fill)
        .height(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn news_tab_button<'a>(
    label: String,
    active: bool,
    tab: NewsFeedType,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let color = if active {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.text_secondary)
    };
    button(
        text(label)
            .size(14)
            .font(if active {
                style::font_semibold()
            } else {
                style::font_regular()
            })
            .color(color),
    )
    .on_press(Message::NewsTab(tab))
    .padding(Padding::from([8.0, 16.0]))
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(iced::Background::Color(if active || hovered {
                style::color(palette.colors.surface_alt)
            } else {
                Color::TRANSPARENT
            })),
            border: Border::default().rounded(8.0),
            ..Default::default()
        }
    })
    .into()
}

fn news_post_card<'a>(entry: &'a NewsPostEntry, palette: ThemePalette) -> Element<'a, Message> {
    let post = &entry.post;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let initials = avatar_initials(&post.peer.display_name);
    let avatar_bg = avatar_color(post.peer.id);

    let channel_header = button(
        row![
            style::avatar_widget(
                post.peer.avatar_ref.as_deref(),
                initials,
                avatar_bg,
                36.0,
                13
            ),
            column![
                text(style::truncate_line(&post.peer.display_name, 32))
                    .size(14)
                    .font(style::font_semibold())
                    .color(primary),
                row![
                    text(format_time(post.message.date))
                        .size(11)
                        .color(secondary),
                    media_badge(post),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            ]
            .spacing(2.0)
            .width(Fill),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::OpenChat(post.peer.id))
    .padding(0)
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status));

    let body: Element<'a, Message> = if post.message.text.is_empty() {
        space().height(0.0).into()
    } else {
        rich_message_body(
            post.message.id,
            post.peer.id,
            &entry.rich,
            false,
            None,
            palette,
        )
    };

    container(
        column![
            channel_header,
            container(body).padding(Padding::from([0.0, 46.0]))
        ]
        .spacing(6.0)
        .width(Fill),
    )
    .padding(Padding::from([12.0, 14.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(Border::default().rounded(10.0))
    })
    .into()
}

fn media_badge<'a>(post: &'a tgx_core::model::NewsPost) -> Element<'a, Message> {
    let Some(media) = &post.message.media else {
        return space().height(0.0).into();
    };
    let label = match media.kind {
        MediaKind::Photo => "Photo",
        MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote => "Video",
        MediaKind::Audio | MediaKind::Voice => "Audio",
        MediaKind::Sticker => "Sticker",
        _ => "Media",
    };
    text(label)
        .size(11)
        .font(style::font_medium())
        .color(style::color(0x5B8C5A))
        .into()
}
