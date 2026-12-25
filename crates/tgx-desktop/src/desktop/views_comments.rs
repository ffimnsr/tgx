//! Channel post comments pane: Telegram Desktop Discussion view with full
//! original post bubble on the chat canvas, discussion divider pill, floating
//! load-earlier pill, and paginated comment replies.

use iced::widget::{button, column, container, row, space, stack, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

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

    let mut pane = Column::new().height(Fill).width(Fill);
    pane = pane.push(comments_header(app, thread.total_count, palette));
    pane = pane.push(style::divider_h(palette));

    if let Some(player_bar) = mini_player_bar(state.player.snapshot(), palette) {
        pane = pane.push(player_bar);
        pane = pane.push(style::divider_h(palette));
    }

    let origin_bubble = views_messages::origin_post_bubble(
        state,
        app,
        thread.origin_message_id,
        thread.total_count,
        palette,
    );

    let items = state.comment_items();
    let comments_area: Element<'_, Message> = if thread.failed {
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
        let mut layers: Vec<Element<'_, Message>> =
            vec![container(list).width(Fill).height(Fill).into()];

        if thread.loaded && (thread.has_more || thread.loading_older) {
            let label = if thread.loading_older {
                "Loading earlier comments…"
            } else {
                "Load earlier comments"
            };
            let load_pill = button(
                container(
                    text(label)
                        .size(12)
                        .font(style::font_medium())
                        .color(Color::WHITE),
                )
                .padding(Padding::from([5.0, 12.0]))
                .style(move |_| style::date_pill(&palette)),
            )
            .on_press(Message::LoadOlderComments)
            .padding(0)
            .style(|_, _| button::Style::default());

            if state.comment_scroll().scroll_offset() <= 24.0 || thread.loading_older {
                layers.push(
                    container(load_pill)
                        .width(Fill)
                        .height(Fill)
                        .align_top(Fill)
                        .center_x(Fill)
                        .padding(Padding::from([8.0, 0.0]))
                        .into(),
                );
            }
        }
        stack(layers).width(Fill).height(Fill).into()
    };

    let mut canvas_col = Column::new().width(Fill).height(Fill);
    if let Some(origin_card) = origin_bubble {
        canvas_col = canvas_col.push(origin_card);
    }
    canvas_col = canvas_col.push(comments_area);

    let canvas = container(canvas_col)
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

    let channel_name = thread
        .and_then(|thread| app.main.chat_list.peer(thread.origin_peer_id))
        .map(|peer| peer.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Discussion".to_string());

    let subtitle = if count == 0 {
        "Comments".to_string()
    } else {
        comments_label(count)
    };

    container(
        row![
            button(icon(Icon::Back, 20.0, secondary))
                .on_press(Message::CloseComments)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
            column![
                text(style::truncate_width(&channel_name, 320.0, 15.0))
                    .size(15)
                    .font(style::font_semibold())
                    .color(primary),
                text(subtitle).size(12).color(secondary),
            ]
            .spacing(1.0),
            space().width(Fill),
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
