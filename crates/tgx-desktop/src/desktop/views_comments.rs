//! Channel post comments pane: original post preview, paginated discussion
//! replies, and loading/error states.

use iced::widget::{button, column, container, row, space, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::model::Message as CoreMessage;
use tgx_desktop::comments::comments_label;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::virtual_list;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::views_player::mini_player_bar;
use super::{views_messages, Desktop, Message};

pub fn comments_pane<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let Some(thread) = app.main.comments.as_ref() else {
        return space().into();
    };
    let wallpaper = app.theme.wallpaper().map(str::to_string);
    let primary = style::color(palette.colors.text_primary);

    let mut pane = Column::new().height(Fill).width(Fill);
    pane = pane.push(comments_header(app, thread.total_count, palette));
    pane = pane.push(style::divider_h(palette));

    if let Some(player_bar) = mini_player_bar(state.player.snapshot(), palette) {
        pane = pane.push(player_bar);
        pane = pane.push(style::divider_h(palette));
    }

    if let Some(origin) = app.main.chat_pane.message(thread.origin_message_id) {
        pane = pane.push(origin_preview(origin, app, palette));
        pane = pane.push(style::divider_h(palette));
    }

    if thread.loaded && (thread.has_more || thread.loading_older) {
        let label = if thread.loading_older {
            "Loading earlier comments…"
        } else {
            "Load earlier comments"
        };
        let button = button(
            text(label)
                .size(12)
                .font(style::font_medium())
                .color(primary),
        )
        .on_press(Message::LoadOlderComments)
        .padding(Padding::from([5.0, 12.0]))
        .style(move |_, status| style::secondary_button(&palette, status));
        pane = pane.push(
            container(button)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([8.0, 12.0]))
                .style(move |_| style::surface(&palette)),
        );
        pane = pane.push(style::divider_h(palette));
    }

    let items = state.comment_items();
    let body: Element<'_, Message> = if thread.failed {
        let retry = button(
            text("Retry")
                .size(12)
                .font(style::font_medium())
                .color(Color::WHITE),
        )
        .on_press(Message::RetryComments)
        .padding(Padding::from([5.0, 12.0]))
        .style(move |_, status| style::primary_button(&palette, status));
        let message = container(
            column![
                text("Could not load comments")
                    .size(13)
                    .font(style::font_medium())
                    .color(Color::WHITE),
                retry,
            ]
            .spacing(8.0)
            .align_x(Alignment::Center),
        )
        .padding(Padding::from([10.0, 16.0]))
        .style(move |_| style::date_pill(&palette));
        container(message)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .into()
    } else if thread.loading && items.is_empty() {
        let pill = container(
            text("Loading comments…")
                .size(13)
                .font(style::font_medium())
                .color(Color::WHITE),
        )
        .padding(Padding::from([6.0, 16.0]))
        .style(move |_| style::date_pill(&palette));
        container(pill)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .into()
    } else if items.is_empty() {
        let pill = container(
            text("No comments yet")
                .size(13)
                .font(style::font_medium())
                .color(Color::WHITE),
        )
        .padding(Padding::from([6.0, 16.0]))
        .style(move |_| style::date_pill(&palette));
        container(pill)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .into()
    } else {
        let revision = thread.list.render_revision();
        let comment_peer = thread.discussion_peer_id.unwrap_or(thread.origin_peer_id);
        let list = virtual_list::view(
            state.comment_scroll(),
            |index| views_messages::message_row_key(items.get(index)),
            |index| views_messages::comment_item(state, items, index, app, palette),
            Message::ScrollComments,
            move |index, height| Message::CommentRowHeightMeasured {
                peer_id: comment_peer,
                revision,
                index,
                height,
            },
            Message::CommentViewportHeightMeasured,
        );
        container(list).width(Fill).height(Fill).into()
    };

    let canvas = container(body)
        .width(Fill)
        .height(Fill)
        .style(move |_| style::chat_canvas(&palette, wallpaper.as_deref()));
    pane = pane.push(canvas);
    pane.into()
}

fn comments_header<'a>(app: &'a App, count: u32, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let thread = app.main.comments.as_ref();

    let subtitle = thread
        .and_then(|thread| app.main.chat_list.peer(thread.origin_peer_id))
        .map(|peer| peer.display_name.clone())
        .unwrap_or_else(|| "Channel".to_string());

    container(
        row![
            button(icon(Icon::Back, 20.0, secondary))
                .on_press(Message::CloseComments)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
            column![
                text("Comments")
                    .size(15)
                    .font(style::font_semibold())
                    .color(primary),
                text(style::truncate_line(&subtitle, 40))
                    .size(11)
                    .color(secondary),
            ]
            .spacing(1.0),
            space().width(Fill),
            text(comments_label(count))
                .size(12)
                .font(style::font_medium())
                .color(secondary),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([0.0, 12.0]))
    .center_y(Length::Fixed(style::HEADER_HEIGHT))
    .width(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}

fn origin_preview<'a>(
    origin: &'a CoreMessage,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let accent = style::color(palette.colors.accent);
    let author = app
        .main
        .chat_list
        .peer(origin.peer_id)
        .map(|peer| peer.display_name.clone())
        .unwrap_or_else(|| "Channel post".to_string());
    let body = if origin.text.trim().is_empty() {
        origin
            .media
            .as_ref()
            .map(|media| format!("{:?}", media.kind))
            .unwrap_or_default()
    } else {
        style::truncate_line(&origin.text.replace('\n', " "), 160)
    };

    container(
        column![
            row![
                icon(Icon::Comment, 13.0, accent),
                text(style::truncate_line(&author, 36))
                    .size(12)
                    .font(style::font_semibold())
                    .color(accent),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
            text(body).size(12).color(primary),
        ]
        .spacing(4.0)
        .width(Fill),
    )
    .padding(Padding::from([8.0, 14.0]))
    .width(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}
