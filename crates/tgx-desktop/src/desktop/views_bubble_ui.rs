//! Telegram Desktop bubble & context-menu UI primitives:
//! - Zero-overhead right-click cursor capture (`right_click_anchor`)
//! - Viewport-clamped anchored popup positioning (`anchored_popup`)
//! - Channel docked comment footer bar & inline group reply-count chip
//! - Captionless photo/album floating timestamp pill

use iced::advanced::layout;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::widget::{button, column, container, row, space, text, Row};
use iced::{
    Alignment, Color, Element, Event, Fill, Length, Padding, Point, Rectangle, Size, Theme,
};

use tgx_core::model::{MessageId, SendState};
use tgx_desktop::comments::comments_label;
use tgx_desktop::message_list::MessageBubble;
use tgx_desktop::theme::ThemePalette;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::Message;

/// Wraps a widget and captures the exact cursor coordinates on a right-button
/// press without emitting any messages on mouse move.
pub fn right_click_anchor<'a>(
    content: impl Into<Element<'a, Message>>,
    message_id: MessageId,
) -> Element<'a, Message> {
    right_click_anchor_at(content, move |position| match position {
        Some((x, y)) => Message::OpenMessageContextMenuAt(message_id, x, y),
        None => Message::OpenMessageContextMenu(message_id),
    })
}

/// Wraps a widget and reports the cursor coordinates on a right-button press.
pub fn right_click_anchor_at<'a>(
    content: impl Into<Element<'a, Message>>,
    on_right: impl Fn(Option<(i32, i32)>) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(RightClickAnchor {
        content: content.into(),
        on_right: Box::new(on_right),
    })
}

type RightClickHandler<'a> = Box<dyn Fn(Option<(i32, i32)>) -> Message + 'a>;

struct RightClickAnchor<'a> {
    content: Element<'a, Message>,
    on_right: RightClickHandler<'a>,
}

impl<'a> Widget<Message, Theme, iced::Renderer> for RightClickAnchor<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                child_layout,
                renderer,
                operation,
            );
        }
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
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            if cursor.is_over(layout.bounds()) {
                let position = cursor
                    .position()
                    .map(|pos| (pos.x.round() as i32, pos.y.round() as i32));
                shell.publish((self.on_right)(position));
                shell.capture_event();
                return;
            }
        }
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                child_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        layout
            .children()
            .next()
            .map(|child_layout| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    child_layout,
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .unwrap_or_default()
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
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                renderer_style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }
}

/// Positions a popup card at `anchor` (in window coordinates), shifting upward
/// by `y_offset` (e.g. so the floating reaction pill hovers above the cursor)
/// and clamping cleanly inside the viewport. Falls back to centered when
/// `anchor` is `None`.
pub fn anchored_popup<'a>(
    anchor: Option<(i32, i32)>,
    y_offset: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(AnchoredPopup {
        anchor,
        y_offset,
        content: content.into(),
    })
}

struct AnchoredPopup<'a> {
    anchor: Option<(i32, i32)>,
    y_offset: f32,
    content: Element<'a, Message>,
}

/// Pure clamping helper so anchored menus never clip outside viewport bounds.
pub fn clamp_popup_origin(
    anchor: Option<(i32, i32)>,
    y_offset: f32,
    popup_size: Size,
    viewport: Size,
) -> Point {
    const MARGIN: f32 = 12.0;
    let Some((ax, ay)) = anchor else {
        let x = ((viewport.width - popup_size.width) * 0.5).max(MARGIN);
        let y = ((viewport.height - popup_size.height) * 0.5).max(MARGIN);
        return Point::new(x, y);
    };
    let max_x = (viewport.width - popup_size.width - MARGIN).max(MARGIN);
    let max_y = (viewport.height - popup_size.height - MARGIN).max(MARGIN);
    let x = (ax as f32).clamp(MARGIN, max_x);
    let y = (ay as f32 - y_offset).clamp(MARGIN, max_y);
    Point::new(x, y)
}

impl<'a> Widget<Message, Theme, iced::Renderer> for AnchoredPopup<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let viewport = limits.max();
        let child =
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &limits.loose());
        let origin = clamp_popup_origin(self.anchor, self.y_offset, child.size(), viewport);
        layout::Node::with_children(viewport, vec![child.move_to(origin)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                child_layout,
                renderer,
                operation,
            );
        }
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
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                child_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        layout
            .children()
            .next()
            .map(|child_layout| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    child_layout,
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .unwrap_or_default()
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
        if let Some(child_layout) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                renderer_style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }
}

/// Full-bleed Telegram Desktop channel comment bar docked at the very bottom
/// of a post bubble below the timestamp row (`Leave a comment >` / `3 comments >`).
pub fn channel_comments_footer<'a>(
    message_id: MessageId,
    count: u32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let label = if count == 0 {
        "Leave a comment".to_string()
    } else {
        comments_label(count)
    };
    column![
        style::divider_h(palette),
        button(
            row![
                icon(Icon::Comment, 16.0, accent),
                text(label)
                    .size(13)
                    .font(style::font_medium())
                    .color(accent),
                space().width(Fill),
                icon(Icon::ChevronRight, 16.0, accent),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .on_press(Message::OpenComments(message_id))
        .padding(Padding::from([9.0, 12.0]))
        .width(Fill)
        .style(move |_, status| style_ui::comment_strip_button(&palette, status)),
    ]
    .width(Fill)
    .into()
}

/// Compact inline group-thread reply indicator (`↩ 1`, `↩ 2`) sitting directly
/// beside the timestamp inside a group bubble footer.
pub fn group_reply_count_chip<'a>(
    message_id: MessageId,
    count: u32,
    tint: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    button(
        row![
            icon(Icon::Reply, 11.0, tint),
            text(count.to_string()).size(11).color(tint),
        ]
        .spacing(3.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::OpenComments(message_id))
    .padding(Padding::from([1.0, 4.0]))
    .style(move |_, status| style::bubble_action_button(&palette, status))
    .into()
}

/// Dark translucent timestamp pill overlaid in the bottom-right corner of
/// captionless photo, video, and album bubbles.
pub fn floating_media_timestamp<'a>(bubble: &'a MessageBubble) -> Element<'a, Message> {
    let mut meta = Row::new().spacing(4.0).align_y(Alignment::Center);
    if bubble.header.edited {
        meta = meta.push(
            text("edited")
                .size(10)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
        );
    }
    meta = meta.push(
        text(bubble.header.time.as_str())
            .size(11)
            .color(Color::WHITE),
    );
    if bubble.header.outbound {
        match bubble.send_state {
            SendState::Pending => {
                meta = meta.push(icon(Icon::Clock, 11.0, Color::WHITE));
            }
            SendState::Sent => {
                meta = meta.push(icon(Icon::DoubleCheck, 13.0, Color::WHITE));
            }
            SendState::Failed => {}
        }
    }
    container(meta)
        .padding(Padding::from([2.0, 7.0]))
        .style(|_| style_ui::media_overlay_badge())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_popup_origin_keeps_menu_within_viewport() {
        let vp = Size::new(1280.0, 800.0);
        let popup = Size::new(220.0, 320.0);
        // Normal interior right-click shifts up by y_offset for reactions pill.
        let p = clamp_popup_origin(Some((500, 400)), 52.0, popup, vp);
        assert_eq!(p, Point::new(500.0, 348.0));
        // Near bottom-right corner clamps cleanly inside margins.
        let edge = clamp_popup_origin(Some((1250, 790)), 52.0, popup, vp);
        assert_eq!(edge, Point::new(1048.0, 468.0));
        // Near top-left clamps to margin.
        let top = clamp_popup_origin(Some((4, 20)), 52.0, popup, vp);
        assert_eq!(top, Point::new(12.0, 12.0));
        // Missing anchor centers in viewport.
        let centered = clamp_popup_origin(None, 52.0, popup, vp);
        assert_eq!(centered, Point::new(530.0, 240.0));
    }
}
