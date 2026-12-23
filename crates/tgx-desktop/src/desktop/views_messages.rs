//! Chat message row rendering: service/date separators, aligned bubbles,
//! reply quotes, media cards, inline keyboards, and compact footers.

use iced::widget::{button, column, container, image, mouse_area, row, space, text, Column, Row};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::model::{MediaKind, SendState};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{MessageBubble, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::views_bots::inline_keyboard_view;
use super::views_community;
use super::views_player::{album_row, bubble_media_card, media_bubble_width};
use super::views_rich_text::rich_message_body;
use super::views_tools;
use super::Desktop;
use super::Message;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageRowKey {
    Date(i64),
    Service(i32),
    Message(i32),
    Album(i64),
    Missing,
}

pub(super) fn message_row_key(item: Option<&MessageListItem>) -> MessageRowKey {
    match item {
        Some(MessageListItem::DateSeparator { date, .. }) => MessageRowKey::Date(*date),
        Some(MessageListItem::Service { message_id, .. }) => MessageRowKey::Service(message_id.0),
        Some(MessageListItem::Message(bubble)) => MessageRowKey::Message(bubble.message_id.0),
        Some(MessageListItem::Album { group_id, .. }) => MessageRowKey::Album(*group_id),
        None => MessageRowKey::Missing,
    }
}

pub(super) fn message_item<'a>(
    state: &'a Desktop,
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
) -> Element<'a, Message> {
    match items.get(index) {
        Some(MessageListItem::DateSeparator { label, .. }) => {
            let pill = container(
                text(label.clone())
                    .size(12)
                    .font(style::font_semibold())
                    .color(Color::WHITE),
            )
            .padding(Padding::from([3.0, 12.0]))
            .style(move |_| style::date_pill(&palette));

            container(pill)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([8.0, 16.0]))
                .into()
        }
        Some(MessageListItem::Service { text: value, .. }) => {
            let pill = container(
                text(value.clone())
                    .size(12)
                    .font(style::font_medium())
                    .color(Color::WHITE),
            )
            .padding(Padding::from([3.0, 12.0]))
            .style(move |_| style::date_pill(&palette));

            container(pill)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([6.0, 16.0]))
                .into()
        }
        Some(MessageListItem::Message(bubble)) => {
            bubble_row(state, bubble, app, palette, show_sender)
        }
        Some(MessageListItem::Album { bubbles, .. }) => {
            album_row(bubbles, app, palette, show_sender)
        }
        None => space().into(),
    }
}

fn bubble_row<'a>(
    state: &'a Desktop,
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
) -> Element<'a, Message> {
    let outbound = bubble.header.outbound;
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let mut col = Column::new().spacing(4.0);

    if !outbound && show_sender {
        col = col.push(
            text(bubble.header.sender_name.as_str())
                .size(13)
                .font(style::font_semibold())
                .color(style::color(bubble.header.avatar_color)),
        );
    }

    if let Some(forward) = &bubble.forward {
        col = col.push(
            text(format!("Forwarded from {}", forward.from))
                .size(12)
                .font(style::font_medium())
                .color(accent),
        );
    }

    if let Some(reply) = &bubble.reply {
        let reply_author = reply
            .sender_name
            .clone()
            .unwrap_or_else(|| "Reply".to_string());
        let bar = container(space())
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(30.0))
            .style(move |_| {
                container::Style::default()
                    .background(accent)
                    .border(iced::Border::default().rounded(2.0))
            });
        let quote = mouse_area(
            container(
                row![
                    bar,
                    column![
                        text(style::truncate_line(&reply_author, 28))
                            .size(12)
                            .font(style::font_semibold())
                            .color(accent),
                        text(style::truncate_line(&reply.preview, 42))
                            .size(12)
                            .color(secondary),
                    ]
                    .spacing(1.0),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4.0, 8.0]))
            .style(move |_| style::reply_quote(&palette, outbound)),
        )
        .on_press(Message::JumpTo(reply.message_id))
        .interaction(iced::mouse::Interaction::Pointer);
        col = col.push(quote);
    }

    let is_sticker = bubble
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Sticker);
    let mut sticker_image_rendered = false;
    if let Some(media) = &bubble.media {
        if is_sticker {
            if let Some(handle) = media.thumbnail_path().and_then(|path| {
                style::cached_image_handle_sized(path, super::image_cache::STICKER_MAX_DIM)
            }) {
                col = col.push(
                    container(
                        image(handle)
                            .width(Length::Fixed(190.0))
                            .height(Length::Fixed(190.0))
                            .content_fit(iced::ContentFit::Contain),
                    )
                    .padding(Padding::from([2.0, 0.0])),
                );
                sticker_image_rendered = true;
            }
        } else {
            col = col.push(bubble_media_card(
                state,
                bubble.message_id,
                media,
                app,
                palette,
            ));
        }
    }

    let body: std::borrow::Cow<'_, str> = match bubble.rich_text.single_plain_text() {
        Some(text) => std::borrow::Cow::Borrowed(text),
        None => std::borrow::Cow::Owned(bubble.rich_text.plain_text()),
    };
    let is_plain = bubble.rich_text.is_plain();
    let body_empty = body.is_empty();
    let spoiler_revealed = app.main.revealed_spoilers.contains(&bubble.message_id);
    let inline_compact = !body.is_empty()
        && is_plain
        && body.chars().count() <= 40
        && !body.contains('\n')
        && bubble.media.is_none()
        && bubble.send_error.is_none()
        && compact_row_fits(
            body.as_ref(),
            inline_footer_width(bubble),
            palette.font_body as f32,
        );

    if inline_compact {
        col = col.push(
            row![
                text(body).size(palette.font_body as f32),
                bubble_footer(bubble, app, palette),
            ]
            .spacing(10.0)
            .align_y(Alignment::End),
        );
    } else {
        if !body.is_empty() && !(is_sticker && sticker_image_rendered) {
            if is_sticker {
                col =
                    col.push(container(text(body).size(64.0)).padding(Padding::from([4.0, 10.0])));
            } else if is_plain {
                col = col.push(text(body).size(palette.font_body as f32));
            } else {
                col = col.push(rich_message_body(
                    bubble.message_id,
                    &bubble.rich_text,
                    spoiler_revealed,
                    palette,
                ));
            }
        }
        if is_sticker && !sticker_image_rendered && body_empty {
            col = col.push(text("Sticker").size(13).color(secondary));
        }
        if let Some(error) = &bubble.send_error {
            col = col.push(
                text(error.clone())
                    .size(11)
                    .color(style::color(palette.colors.status_error)),
            );
        }
        col = col.push(bubble_footer(bubble, app, palette));
    }

    col = col.push(views_community::reaction_bar(
        bubble.message_id,
        &bubble.reactions,
        app,
        palette,
    ));

    if let Some(entry) = app
        .main
        .tools
        .translation(bubble.peer_id, bubble.message_id)
    {
        col = col.push(views_tools::translation_view(
            bubble.message_id,
            entry,
            palette,
        ));
    }

    if let Some(rows) = app
        .main
        .bots
        .inline_markup(bubble.peer_id, bubble.message_id)
    {
        col = col.push(inline_keyboard_view(
            bubble.peer_id,
            bubble.message_id,
            rows,
            palette,
        ));
    }

    let is_selected = app.main.chat_pane.selection.is_selected(bubble.message_id);
    let selection_active = app.main.chat_pane.selection.active;
    let media_width = media_bubble_width(bubble);
    if media_width.is_some() {
        col = col.width(Fill);
    }

    let mut bubble_card = container(col)
        .padding(Padding::from([7.0, 11.0]))
        .max_width(style::MAX_BUBBLE_WIDTH)
        .style(move |_| {
            let mut st = style::bubble(&palette, outbound);
            if is_selected {
                st.border = st.border.color(accent).width(2.0);
            }
            st
        });
    if let Some(width) = media_width {
        bubble_card = bubble_card.width(width);
    }

    let mut interactive = mouse_area(bubble_card)
        .on_right_press(Message::OpenMessageContextMenu(bubble.message_id))
        .on_double_click(Message::OpenSelectText(bubble.message_id));
    if selection_active {
        interactive = interactive.on_press(Message::ToggleMessageSelection(bubble.message_id));
    }

    align_bubble(interactive.into(), bubble, outbound, show_sender)
}

pub(super) fn align_bubble<'a>(
    card: Element<'a, Message>,
    bubble: &'a MessageBubble,
    outbound: bool,
    show_sender: bool,
) -> Element<'a, Message> {
    let row_content = if outbound {
        row![space().width(Fill), card].align_y(Alignment::End)
    } else if show_sender {
        let avatar = style::avatar_widget(
            bubble.header.avatar_path.as_deref(),
            bubble.header.avatar_initials.clone(),
            bubble.header.avatar_color,
            32.0,
            12,
        );
        row![avatar, card, space().width(Fill)]
            .spacing(8.0)
            .align_y(Alignment::End)
    } else {
        row![card, space().width(Fill)].align_y(Alignment::End)
    };

    container(row_content)
        .width(Fill)
        .padding(Padding::from([3.0, 16.0]))
        .into()
}

const BUBBLE_CARD_HORIZONTAL_PADDING: f32 = 22.0;
const COMPACT_BODY_GAP: f32 = 10.0;
const COMPACT_ACTION_WIDTH: f32 = 21.0;
const COMPACT_FOOTER_SPACING: f32 = 4.0;
const COMPACT_SAFETY_MARGIN: f32 = 8.0;

fn inline_footer_width(bubble: &MessageBubble) -> f32 {
    let mut items = 0usize;
    let mut width = 0.0;
    if bubble.header.edited {
        width += style::estimate_text_width("edited", 10.0);
        items += 1;
    }
    width += style::estimate_text_width(bubble.header.time.as_str(), 11.0);
    items += 1;
    if bubble.header.outbound {
        width += match bubble.send_state {
            SendState::Pending => 12.0,
            SendState::Sent => 14.0,
            SendState::Failed => style::estimate_text_width("failed", 10.0),
        };
        items += 1;
    }
    width += COMPACT_ACTION_WIDTH * 2.0;
    items += 2;
    width + COMPACT_FOOTER_SPACING * items.saturating_sub(1) as f32
}

fn compact_row_fits(body: &str, footer_width: f32, font_size: f32) -> bool {
    let content_width = style::MAX_BUBBLE_WIDTH - BUBBLE_CARD_HORIZONTAL_PADDING;
    let body_width = style::estimate_text_width(body, font_size);
    body_width + COMPACT_BODY_GAP + footer_width <= content_width - COMPACT_SAFETY_MARGIN
}

pub(super) fn bubble_footer<'a>(
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let outbound = bubble.header.outbound;
    let meta_color = if outbound && style::is_dark(&palette) {
        Color::from_rgba(1.0, 1.0, 1.0, 0.68)
    } else if outbound {
        style::color(0x5B8C5A)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let reply_tint = Color {
        a: 0.85,
        ..meta_color
    };

    let mut meta = Row::new().spacing(4.0).align_y(Alignment::Center);

    if bubble.header.edited {
        meta = meta.push(text("edited").size(10).color(meta_color));
    }
    meta = meta.push(text(bubble.header.time.as_str()).size(11).color(meta_color));

    if outbound {
        match bubble.send_state {
            SendState::Pending => {
                meta = meta.push(icon(Icon::Clock, 12.0, meta_color));
            }
            SendState::Sent => {
                meta = meta.push(icon(Icon::DoubleCheck, 14.0, meta_color));
            }
            SendState::Failed => {
                meta = meta.push(
                    text(app.label(MessageKey::ComposerSendFailed))
                        .size(10)
                        .color(style::color(palette.colors.status_error)),
                );
            }
        }
    }

    meta.push(
        button(icon(Icon::Reply, 11.0, reply_tint))
            .on_press(Message::ReplyTo(bubble.message_id))
            .padding(Padding::from([2.0, 5.0]))
            .style(move |_, status| style::bubble_action_button(&palette, status)),
    )
    .push(
        button(text("⋯").size(11).color(reply_tint))
            .on_press(Message::OpenMessageContextMenu(bubble.message_id))
            .padding(Padding::from([2.0, 5.0]))
            .style(move |_, status| style::bubble_action_button(&palette, status)),
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_row_fits_short_plain_text() {
        assert!(compact_row_fits("新宿决战要开始了", 81.0, 14.0));
        assert!(compact_row_fits("How to watch the video", 81.0, 14.0));
    }

    #[test]
    fn compact_row_rejects_long_cjk_body_with_footer() {
        let body = "就当是来时路了，希望以后能百花齐放，毕竟同样的东西看多了也腻";
        assert!(!compact_row_fits(body, 81.0, 14.0));
        assert!(!compact_row_fits(body, 114.0, 14.0));
    }

    #[test]
    fn edited_footer_reduces_compact_budget() {
        let body = "极搜跑路后可以使用这个搜索片子或者其他内容哈";
        assert!(compact_row_fits(body, 81.0, 14.0));
        assert!(!compact_row_fits(body, 114.0, 14.0));
    }
}
