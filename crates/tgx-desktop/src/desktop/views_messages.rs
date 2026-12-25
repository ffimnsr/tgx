//! Chat message row rendering: service/date separators, aligned bubbles,
//! reply quotes, media cards, inline keyboards, and compact footers.

use iced::advanced::layout;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::widget::{button, column, container, image, mouse_area, row, space, text, Column, Row};
use iced::{
    Alignment, Color, Element, Event, Fill, Length, Padding, Point, Rectangle, Size, Theme,
};

use tgx_core::model::{ChatMemberRole, MediaKind, PeerKind, SendState};
use tgx_desktop::comments::comments_label;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::{MessageBubble, MessageContextAction, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_bots::inline_keyboard_view;
use super::views_community;
use super::views_player::{album_row, bubble_media_card, media_bubble_width};
use super::views_rich_text::rich_message_body;
use super::views_tools;
use super::Desktop;
use super::Message;

/// Stacks bubble content, a footer row (reaction chips left, metadata right),
/// and optional trailing widgets (reaction picker, translations, inline
/// keyboards) while keeping the bubble width equal to the widest section.
struct MessageTail<'a, Message> {
    content: Element<'a, Message>,
    reactions: Element<'a, Message>,
    footer: Element<'a, Message>,
    trailing: Element<'a, Message>,
    spacing: f32,
}

impl<'a, Message: 'a> MessageTail<'a, Message> {
    fn new(
        content: impl Into<Element<'a, Message>>,
        reactions: impl Into<Element<'a, Message>>,
        footer: impl Into<Element<'a, Message>>,
        trailing: impl Into<Element<'a, Message>>,
        spacing: f32,
    ) -> Self {
        Self {
            content: content.into(),
            reactions: reactions.into(),
            footer: footer.into(),
            trailing: trailing.into(),
            spacing,
        }
    }
}

impl<'a, Message: 'a> From<MessageTail<'a, Message>> for Element<'a, Message> {
    fn from(tail: MessageTail<'a, Message>) -> Self {
        Element::new(tail)
    }
}

fn children_layouts<'b>(layout: Layout<'b>) -> [Layout<'b>; 4] {
    let mut children = layout.children();
    [
        children.next().expect("content layout"),
        children.next().expect("reactions layout"),
        children.next().expect("footer layout"),
        children.next().expect("trailing layout"),
    ]
}

impl<'a, Message: 'a> Widget<Message, Theme, iced::Renderer> for MessageTail<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![
            Tree::new(&self.content),
            Tree::new(&self.reactions),
            Tree::new(&self.footer),
            Tree::new(&self.trailing),
        ]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content, &self.reactions, &self.footer, &self.trailing]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let content = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let reactions =
            self.reactions
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, limits);
        let footer = self
            .footer
            .as_widget_mut()
            .layout(&mut tree.children[2], renderer, limits);
        let trailing =
            self.trailing
                .as_widget_mut()
                .layout(&mut tree.children[3], renderer, limits);

        let content_size = content.size();
        let reactions_size = reactions.size();
        let footer_size = footer.size();
        let trailing_size = trailing.size();
        let reactions_present = reactions_size.width > 0.0 && reactions_size.height > 0.0;
        let footer_present = footer_size.width > 0.0 && footer_size.height > 0.0;
        let bottom_row_width = if reactions_present && footer_present {
            reactions_size.width + self.spacing + footer_size.width
        } else {
            reactions_size.width.max(footer_size.width)
        };
        let width = content_size
            .width
            .max(bottom_row_width)
            .max(trailing_size.width)
            .min(limits.max().width);

        let bottom_row_height = reactions_size.height.max(footer_size.height);
        let content_gap = if content_size.height > 0.0 && bottom_row_height > 0.0 {
            self.spacing
        } else {
            0.0
        };
        let trailing_gap = if bottom_row_height > 0.0 && trailing_size.height > 0.0 {
            self.spacing
        } else {
            0.0
        };
        let footer_y = content_size.height + content_gap;
        let reactions_y = footer_y + ((bottom_row_height - reactions_size.height).max(0.0) / 2.0);
        let meta_x = (width - footer_size.width).max(0.0);
        let meta_y = footer_y + ((bottom_row_height - footer_size.height).max(0.0) / 2.0);
        let trailing_y = footer_y + bottom_row_height + trailing_gap;
        let height = trailing_y + trailing_size.height;

        layout::Node::with_children(
            Size::new(width, height),
            vec![
                content,
                reactions.move_to(Point::new(0.0, reactions_y)),
                footer.move_to(Point::new(meta_x, meta_y)),
                trailing.move_to(Point::new(0.0, trailing_y)),
            ],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let layouts = children_layouts(layout);
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layouts[0],
                renderer,
                operation,
            );
            self.reactions.as_widget_mut().operate(
                &mut tree.children[1],
                layouts[1],
                renderer,
                operation,
            );
            self.footer.as_widget_mut().operate(
                &mut tree.children[2],
                layouts[2],
                renderer,
                operation,
            );
            self.trailing.as_widget_mut().operate(
                &mut tree.children[3],
                layouts[3],
                renderer,
                operation,
            );
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let layouts = children_layouts(layout);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layouts[0],
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        self.reactions.as_widget_mut().update(
            &mut tree.children[1],
            event,
            layouts[1],
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        self.footer.as_widget_mut().update(
            &mut tree.children[2],
            event,
            layouts[2],
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        self.trailing.as_widget_mut().update(
            &mut tree.children[3],
            event,
            layouts[3],
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let layouts = children_layouts(layout);
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layouts[0], cursor, viewport, renderer)
            .max(self.reactions.as_widget().mouse_interaction(
                &tree.children[1],
                layouts[1],
                cursor,
                viewport,
                renderer,
            ))
            .max(self.footer.as_widget().mouse_interaction(
                &tree.children[2],
                layouts[2],
                cursor,
                viewport,
                renderer,
            ))
            .max(self.trailing.as_widget().mouse_interaction(
                &tree.children[3],
                layouts[3],
                cursor,
                viewport,
                renderer,
            ))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        renderer_style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let layouts = children_layouts(layout);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layouts[0],
            cursor,
            viewport,
        );
        self.reactions.as_widget().draw(
            &tree.children[1],
            renderer,
            theme,
            renderer_style,
            layouts[1],
            cursor,
            viewport,
        );
        self.footer.as_widget().draw(
            &tree.children[2],
            renderer,
            theme,
            renderer_style,
            layouts[2],
            cursor,
            viewport,
        );
        self.trailing.as_widget().draw(
            &tree.children[3],
            renderer,
            theme,
            renderer_style,
            layouts[3],
            cursor,
            viewport,
        );
    }
}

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
            bubbles,
            app,
            palette,
            show_sender,
            state.shimmer_phase(),
            state.media_decode_priority(index),
            view == BubbleView::Chat,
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

    let mut content = Column::new().spacing(4.0);

    if !outbound && (show_sender || is_channel) {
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
            content = content.push(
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
            content = content.push(
                text(bubble.header.sender_name.as_str())
                    .size(13)
                    .font(style::font_semibold())
                    .color(sender_color),
            );
        }
    }

    if let Some(forward) = &bubble.forward {
        content = content.push(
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
        content = content.push(quote);
    }

    let is_sticker = bubble
        .media
        .as_ref()
        .is_some_and(|media| media.kind == MediaKind::Sticker);
    let mut sticker_image_rendered = false;
    if let Some(media) = &bubble.media {
        if is_sticker {
            if let Some(handle) = media.thumbnail_path().and_then(|path| {
                style::cached_image_handle_sized_prioritized(
                    path,
                    super::image_cache::STICKER_MAX_DIM,
                    decode_priority,
                )
            }) {
                content = content.push(
                    container(
                        image(handle)
                            .width(Length::Fixed(190.0))
                            .height(Length::Fixed(190.0))
                            .content_fit(iced::ContentFit::Contain),
                    )
                    .padding(Padding::from([2.0, 0.0])),
                );
                sticker_image_rendered = true;
            } else if super::shimmer::preview_loading(media) {
                content = content.push(
                    container(super::shimmer::media_skeleton(
                        Length::Fixed(190.0),
                        Length::Fixed(190.0),
                        palette,
                        shimmer_phase,
                        true,
                        8.0,
                    ))
                    .padding(Padding::from([2.0, 0.0])),
                );
                sticker_image_rendered = true;
            }
        } else {
            content = content.push(bubble_media_card(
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

    if !body.is_empty() && !(is_sticker && sticker_image_rendered) {
        if is_sticker {
            content =
                content.push(container(text(body).size(64.0)).padding(Padding::from([4.0, 10.0])));
        } else if is_plain {
            content = content.push(text(body).size(palette.font_body as f32));
        } else {
            content = content.push(rich_message_body(
                bubble.message_id,
                &bubble.rich_text,
                spoiler_revealed,
                palette,
            ));
        }
    }
    if is_sticker && !sticker_image_rendered && body_empty {
        content = content.push(text("Sticker").size(13).color(secondary));
    }
    if let Some(error) = &bubble.send_error {
        content = content.push(
            text(error.clone())
                .size(11)
                .color(style::color(palette.colors.status_error)),
        );
    }
    if chat_mode {
        if let Some(count) = bubble.comment_count {
            let accent = style::color(palette.colors.accent);
            content = content.push(style::divider_h(palette));
            content = content.push(
                button(
                    row![
                        icon(Icon::Comment, 14.0, accent),
                        text(comments_label(count))
                            .size(12)
                            .font(style::font_medium())
                            .color(accent),
                        space().width(Fill),
                        icon(Icon::ChevronRight, 14.0, accent),
                    ]
                    .spacing(8.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::OpenComments(bubble.message_id))
                .padding(Padding::from([6.0, 2.0]))
                .width(Fill)
                .style(move |_, status| style_ui::comment_strip_button(&palette, status)),
            );
        }
    }

    let reactions = if chat_mode {
        views_community::reaction_chips(bubble.message_id, &bubble.reactions, app, palette)
    } else {
        space().into()
    };
    let mut trailing = Column::new().spacing(4.0);
    if chat_mode {
        if let Some(picker) = views_community::reaction_picker(bubble.message_id, app, palette) {
            trailing = trailing.push(picker);
        }
    }
    if chat_mode {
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
        }
        if let Some(rows) = app
            .main
            .bots
            .inline_markup(bubble.peer_id, bubble.message_id)
        {
            trailing = trailing.push(inline_keyboard_view(
                bubble.peer_id,
                bubble.message_id,
                rows,
                palette,
            ));
        }
    }

    let footer = bubble_footer(bubble, app, palette, chat_mode);
    let mut col = Column::new().spacing(4.0);
    col = col.push(MessageTail::new(content, reactions, footer, trailing, 4.0));

    let is_selected = chat_mode && app.main.chat_pane.selection.is_selected(bubble.message_id);
    let selection_active = chat_mode && app.main.chat_pane.selection.active;
    let media_width = media_bubble_width(bubble);
    if media_width.is_some() {
        col = col.width(Fill);
    }

    let mut bubble_card = container(col)
        .padding(Padding::from([8.0, 12.0]))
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
        let mut interactive = mouse_area(card)
            .on_right_press(Message::OpenMessageContextMenu(bubble.message_id))
            .on_double_click(Message::OpenSelectText(bubble.message_id));
        if selection_active {
            interactive = interactive.on_press(Message::ToggleMessageSelection(bubble.message_id));
        }
        interactive.into()
    } else {
        card
    };

    let show_share =
        chat_mode && !outbound && bubble.message_id.0 > 0 && (is_channel || bubble.media.is_some());
    let wrapped = if show_share {
        with_floating_share(interactive, bubble.message_id, palette)
    } else {
        interactive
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
        a: 0.48,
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

    if show_actions {
        meta = meta
            .push(
                button(icon(Icon::Reply, 11.0, reply_tint))
                    .on_press(Message::ReplyTo(bubble.message_id))
                    .padding(Padding::from([2.0, 3.0]))
                    .style(move |_, status| style::bubble_action_button(&palette, status)),
            )
            .push(
                button(text("⋯").size(11).color(reply_tint))
                    .on_press(Message::OpenMessageContextMenu(bubble.message_id))
                    .padding(Padding::from([1.0, 4.0]))
                    .style(move |_, status| style::bubble_action_button(&palette, status)),
            );
    }

    meta.into()
}
