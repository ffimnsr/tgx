//! Chat message row rendering: service/date separators, aligned bubbles,
//! reply quotes, media cards, inline keyboards, and compact footers.

use iced::widget::{
    button, column, container, image, mouse_area, row, space, stack, text, Column, Row,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::model::{ChatMemberRole, MediaKind, MessageId, PeerKind, SendState};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{MessageBubble, MessageContextAction, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_bots::inline_keyboard_view;
use super::views_bubble_ui;
use super::views_community;
use super::views_media_grid::album_row;
use super::views_message_tail::MessageTail;
use super::views_player::{bubble_media_card, media_bubble_width};
use super::views_rich_text::rich_message_body;
use super::views_selectable_text;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BubbleView {
    Chat,
    Comments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BubbleRowOptions {
    show_sender: bool,
    view: BubbleView,
}

pub(super) fn message_item<'a>(
    state: &'a Desktop,
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
) -> Element<'a, Message> {
    message_item_with_view(
        state,
        items,
        index,
        app,
        palette,
        show_sender,
        BubbleView::Chat,
    )
}

pub(super) fn origin_post_bubble<'a>(
    state: &'a Desktop,
    app: &'a App,
    origin_message_id: MessageId,
    total_count: u32,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let shimmer_phase = state.shimmer_phase();
    let post: Element<'a, Message> = state.message_items().iter().find_map(|item| match item {
        MessageListItem::Message(bubble) if bubble.message_id == origin_message_id => {
            Some(bubble_row(
                state,
                bubble,
                app,
                palette,
                shimmer_phase,
                0,
                BubbleRowOptions {
                    show_sender: false,
                    view: BubbleView::Comments,
                },
            ))
        }
        MessageListItem::Album { bubbles, .. }
            if bubbles.iter().any(|b| b.message_id == origin_message_id) =>
        {
            Some(album_row(
                state,
                bubbles,
                app,
                palette,
                super::views_media_grid::AlbumRowOptions {
                    show_sender: false,
                    shimmer_phase,
                    decode_priority: 0,
                    show_actions: false,
                },
            ))
        }
        _ => None,
    })?;

    let divider_label = if total_count == 0 {
        "Discussion".to_string()
    } else {
        tgx_desktop::comments::comments_label(total_count)
    };
    let pill = container(
        text(divider_label)
            .size(12)
            .font(style::font_semibold())
            .color(Color::WHITE),
    )
    .padding(Padding::from([3.0, 12.0]))
    .style(move |_| style::date_pill(&palette));

    Some(
        column![
            container(post).padding(Padding {
                top: 8.0,
                right: 0.0,
                bottom: 2.0,
                left: 0.0,
            }),
            container(pill)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([4.0, 16.0])),
        ]
        .width(Fill)
        .into(),
    )
}

pub(super) fn comment_item<'a>(
    state: &'a Desktop,
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    message_item_with_view(
        state,
        items,
        index,
        app,
        palette,
        true,
        BubbleView::Comments,
    )
}

pub(super) fn message_item_with_view<'a>(
    state: &'a Desktop,
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
    view: BubbleView,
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
            let shimmer_phase = state.shimmer_phase();
            let decode_priority = state.media_decode_priority(index);
            bubble_row(
                state,
                bubble,
                app,
                palette,
                shimmer_phase,
                decode_priority,
                BubbleRowOptions { show_sender, view },
            )
        }
        Some(MessageListItem::Album { bubbles, .. }) => album_row(
            state,
            bubbles,
            app,
            palette,
            super::views_media_grid::AlbumRowOptions {
                show_sender,
                shimmer_phase: state.shimmer_phase(),
                decode_priority: state.media_decode_priority(index),
                show_actions: view == BubbleView::Chat,
            },
        ),
        None => space().into(),
    }
}

fn bubble_row<'a>(
    state: &'a Desktop,
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
    shimmer_phase: f32,
    decode_priority: u64,
    options: BubbleRowOptions,
) -> Element<'a, Message> {
    let BubbleRowOptions { show_sender, view } = options;
    let chat_mode = view == BubbleView::Chat;
    let outbound = bubble.header.outbound;
    let accent = style::color(palette.colors.accent);
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let is_channel = app
        .main
        .chat_list
        .peer(bubble.peer_id)
        .is_some_and(|peer| peer.kind == PeerKind::Channel);
    let is_visual_media = bubble.media.as_ref().is_some_and(|m| {
        matches!(
            m.kind,
            MediaKind::Photo | MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
        )
    });

    let mut header_col = Column::new().spacing(4.0);
    let mut has_header = false;

    if !outbound && (show_sender || is_channel) {
        has_header = true;
        let role_tag = if show_sender {
            app.main
                .community
                .admin
                .as_ref()
                .filter(|info| info.peer_id == bubble.peer_id)
                .and_then(|info| {
                    info.members
                        .iter()
                        .find(|m| m.user.id == bubble.header.sender_id)
                })
                .and_then(|m| match m.role {
                    ChatMemberRole::Owner => Some("owner"),
                    ChatMemberRole::Administrator => Some("admin"),
                    _ => None,
                })
        } else {
            None
        };
        let sender_color = if is_channel {
            accent
        } else {
            style::color(bubble.header.avatar_color)
        };
        if let Some(role) = role_tag {
            header_col = header_col.push(
                row![
                    text(bubble.header.sender_name.as_str())
                        .size(13)
                        .font(style::font_semibold())
                        .color(sender_color),
                    space().width(Fill),
                    text(role).size(11).color(secondary),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center)
                .width(Fill),
            );
        } else {
            header_col = header_col.push(
                text(bubble.header.sender_name.as_str())
                    .size(13)
                    .font(style::font_semibold())
                    .color(sender_color),
            );
        }
    }

    if let Some(forward) = &bubble.forward {
        has_header = true;
        header_col = header_col.push(
            text(format!("Forwarded from {}", forward.from))
                .size(12)
                .font(style::font_medium())
                .color(accent),
        );
    }

    if let Some(reply) = &bubble.reply {
        has_header = true;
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
                            .color(Color { a: 0.86, ..primary }),
                    ]
                    .spacing(1.0),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5.0, 9.0]))
            .style(move |_| style::reply_quote(&palette, outbound)),
        )
        .on_press(Message::JumpTo(reply.message_id))
        .interaction(iced::mouse::Interaction::Pointer);
        header_col = header_col.push(quote);
    }

    let is_sticker = bubble
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Sticker);
    let mut sticker_image_rendered = false;
    let mut media_element: Option<Element<'a, Message>> = None;
    if let Some(media) = &bubble.media {
        if is_sticker {
            if let Some(handle) = media.thumbnail_path().and_then(|path| {
                style::cached_image_handle_sized_prioritized(
                    path,
                    super::image_cache::STICKER_MAX_DIM,
                    decode_priority,
                )
            }) {
                media_element = Some(
                    container(
                        image(handle)
                            .width(Length::Fixed(190.0))
                            .height(Length::Fixed(190.0))
                            .content_fit(iced::ContentFit::Contain),
                    )
                    .padding(Padding::from([2.0, 0.0]))
                    .into(),
                );
                sticker_image_rendered = true;
            } else if super::shimmer::preview_loading(media) {
                media_element = Some(
                    container(super::shimmer::media_skeleton(
                        Length::Fixed(190.0),
                        Length::Fixed(190.0),
                        palette,
                        shimmer_phase,
                        true,
                        8.0,
                    ))
                    .padding(Padding::from([2.0, 0.0]))
                    .into(),
                );
                sticker_image_rendered = true;
            }
        } else {
            media_element = Some(bubble_media_card(
                state,
                bubble,
                app,
                palette,
                shimmer_phase,
                decode_priority,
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
    let selection_active = chat_mode && app.main.chat_pane.selection.active;
    let selectable_content = if selection_active {
        None
    } else {
        state.selectable_text_content(bubble.peer_id, bubble.message_id)
    };

    let mut body_col = Column::new().spacing(4.0);
    if !body.is_empty() && !(is_sticker && sticker_image_rendered) {
        if is_sticker {
            body_col =
                body_col.push(container(text(body).size(64.0)).padding(Padding::from([4.0, 10.0])));
        } else if is_plain {
            let visual: Element<'a, Message> = text(body).size(palette.font_body as f32).into();
            body_col = body_col.push(views_selectable_text::overlay(
                visual,
                bubble.peer_id,
                bubble.message_id,
                selectable_content,
                None,
                palette.font_body as f32,
                palette,
            ));
        } else {
            body_col = body_col.push(rich_message_body(
                bubble.message_id,
                bubble.peer_id,
                &bubble.rich_text,
                spoiler_revealed,
                selectable_content,
                palette,
            ));
        }
    }
    if is_sticker && !sticker_image_rendered && body_empty {
        body_col = body_col.push(text("Sticker").size(13).color(secondary));
    }
    if let Some(error) = &bubble.send_error {
        body_col = body_col.push(
            text(error.clone())
                .size(11)
                .color(style::color(palette.colors.status_error)),
        );
    }

    let picker_open = chat_mode
        && app
            .main
            .community
            .is_reaction_picker_open(bubble.message_id);
    let has_reactions = chat_mode && (!bubble.reactions.is_empty() || picker_open);
    let reactions = if chat_mode {
        views_community::reaction_chips(bubble.message_id, &bubble.reactions, app, palette)
    } else {
        space().into()
    };
    let mut trailing = Column::new().spacing(4.0);
    let mut has_trailing = false;
    if chat_mode {
        if let Some(picker) = views_community::reaction_picker(bubble.message_id, app, palette) {
            trailing = trailing.push(picker);
            has_trailing = true;
        }
        if let Some(entry) = app
            .main
            .tools
            .translation(bubble.peer_id, bubble.message_id)
        {
            trailing = trailing.push(views_tools::translation_view(
                bubble.message_id,
                entry,
                palette,
            ));
            has_trailing = true;
        }
    }

    let footer = bubble_footer(bubble, app, palette, chat_mode, is_channel);
    let channel_comment_count = (chat_mode && is_channel)
        .then_some(bubble.comment_count)
        .flatten();
    let media_width = media_bubble_width(bubble);

    let bubble_inner: Element<'a, Message> = if is_visual_media {
        let mut outer = Column::new().width(Fill);
        if has_header {
            outer = outer.push(
                container(header_col)
                    .padding(Padding {
                        top: 7.0,
                        right: 12.0,
                        bottom: 5.0,
                        left: 12.0,
                    })
                    .width(Fill),
            );
        }
        let captionless =
            body_empty && bubble.send_error.is_none() && !has_reactions && !has_trailing;
        if let Some(media_el) = media_element {
            if captionless {
                let ts_pill = views_bubble_ui::floating_media_timestamp(bubble);
                let overlaid = stack![
                    media_el,
                    container(ts_pill)
                        .width(Fill)
                        .height(Fill)
                        .align_right(Fill)
                        .align_bottom(Fill)
                        .padding(8.0),
                ];
                outer = outer.push(overlaid);
            } else {
                outer = outer.push(media_el);
                outer = outer.push(
                    container(MessageTail::new(body_col, reactions, footer, trailing, 4.0))
                        .padding(Padding {
                            top: 6.0,
                            right: 12.0,
                            bottom: 7.0,
                            left: 12.0,
                        })
                        .width(Fill),
                );
            }
        }
        if let Some(count) = channel_comment_count {
            outer = outer.push(views_bubble_ui::channel_comments_footer(
                bubble.message_id,
                count,
                palette,
            ));
        }
        outer.into()
    } else {
        let mut content = Column::new().spacing(4.0);
        if has_header {
            content = content.push(header_col);
        }
        if let Some(media_el) = media_element {
            content = content.push(media_el);
        }
        content = content.push(body_col);

        let mut tail_col = Column::new().spacing(4.0);
        tail_col = tail_col.push(MessageTail::new(content, reactions, footer, trailing, 4.0));
        if media_width.is_some() {
            tail_col = tail_col.width(Fill);
        }

        if let Some(count) = channel_comment_count {
            column![
                container(tail_col).padding(Padding::from([7.0, 12.0])),
                views_bubble_ui::channel_comments_footer(bubble.message_id, count, palette),
            ]
            .into()
        } else {
            container(tail_col)
                .padding(Padding::from([7.0, 12.0]))
                .into()
        }
    };

    let is_selected = chat_mode && app.main.chat_pane.selection.is_selected(bubble.message_id);

    let mut bubble_card = container(bubble_inner)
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

    let card = bubble_card.into();
    let interactive: Element<'a, Message> = if chat_mode {
        let double_click =
            if app.main.active_send_permissions().can_send_text && bubble.message_id.0 > 0 {
                Message::ReplyTo(bubble.message_id)
            } else {
                Message::Noop
            };
        let mut area = mouse_area(card).on_double_click(double_click);
        if selection_active {
            area = area.on_press(Message::ToggleMessageSelection(bubble.message_id));
        }
        views_bubble_ui::right_click_anchor(area, bubble.message_id)
    } else {
        card
    };

    let inline_kb = chat_mode
        .then(|| {
            app.main
                .bots
                .inline_markup(bubble.peer_id, bubble.message_id)
        })
        .flatten();

    let bubble_stack: Element<'a, Message> = if let Some(rows) = inline_kb {
        let kb = container(inline_keyboard_view(
            bubble.peer_id,
            bubble.message_id,
            rows,
            palette,
        ))
        .max_width(style::MAX_BUBBLE_WIDTH);
        let kb = if let Some(width) = media_width {
            kb.width(width)
        } else {
            kb
        };
        column![interactive, kb].spacing(4.0).into()
    } else {
        interactive
    };

    let show_share =
        chat_mode && !outbound && bubble.message_id.0 > 0 && (is_channel || bubble.media.is_some());
    let wrapped = if show_share {
        with_floating_share(bubble_stack, bubble.message_id, palette)
    } else {
        bubble_stack
    };

    align_bubble(wrapped, bubble, outbound, show_sender)
}

pub(super) fn with_floating_share<'a>(
    card: Element<'a, Message>,
    message_id: tgx_core::model::MessageId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let share_btn = button(
        container(icon(Icon::Share, 14.0, Color::WHITE))
            .center_x(Length::Fixed(30.0))
            .center_y(Length::Fixed(30.0)),
    )
    .on_press(Message::RunMessageContextAction(
        message_id,
        MessageContextAction::Forward,
    ))
    .padding(0)
    .style(move |_, status| style_ui::floating_share_button(&palette, status));

    row![card, share_btn]
        .spacing(8.0)
        .align_y(Alignment::End)
        .into()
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

pub(super) fn bubble_footer<'a>(
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
    show_actions: bool,
    is_channel: bool,
) -> Element<'a, Message> {
    let outbound = bubble.header.outbound;
    let meta_color = if outbound && style::is_dark(&palette) {
        Color::from_rgba(1.0, 1.0, 1.0, 0.68)
    } else if outbound {
        style::color(0x5B8C5A)
    } else {
        style::color(palette.colors.text_secondary)
    };

    let mut meta = Row::new().spacing(5.0).align_y(Alignment::Center);

    // In groups/supergroups, thread reply counts sit inline beside the timestamp
    // (`↩ 1  2:39 PM`) instead of occupying a full-width comment bar.
    if show_actions && !is_channel {
        if let Some(count) = bubble.comment_count.filter(|c| *c > 0) {
            meta = meta.push(views_bubble_ui::group_reply_count_chip(
                bubble.message_id,
                count,
                meta_color,
                palette,
            ));
        }
    }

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

    meta.into()
}
