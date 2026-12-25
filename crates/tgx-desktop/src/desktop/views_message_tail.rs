//! Layout widget for message bubble body + inline/stacked footer row
//! (reaction chips left, metadata right) + trailing overlays.

use iced::advanced::layout;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Size, Theme};

/// Stacks bubble content, a footer row (reaction chips left, metadata right),
/// and optional trailing widgets (reaction picker, translations) while keeping
/// the bubble width equal to the widest section. Short single-line messages
/// place the footer inline to the right of the text like Telegram Desktop.
pub(super) struct MessageTail<'a, Message> {
    content: Element<'a, Message>,
    reactions: Element<'a, Message>,
    footer: Element<'a, Message>,
    trailing: Element<'a, Message>,
    spacing: f32,
}

impl<'a, Message: 'a> MessageTail<'a, Message> {
    pub(super) fn new(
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

        // Telegram Desktop puts timestamps inline to the right of short single-line
        // messages instead of pushing them onto an extra row underneath.
        const INLINE_GAP: f32 = 10.0;
        let inline_footer = !reactions_present
            && footer_present
            && content_size.height > 0.0
            && content_size.height <= 26.0
            && content_size.width + INLINE_GAP + footer_size.width <= limits.max().width;

        if inline_footer {
            let row_width = content_size.width + INLINE_GAP + footer_size.width;
            let width = row_width.max(trailing_size.width).min(limits.max().width);
            let row_height = content_size.height.max(footer_size.height);
            let meta_x = (width - footer_size.width).max(0.0);
            let meta_y = (row_height - footer_size.height).max(0.0);
            let trailing_gap = if trailing_size.height > 0.0 {
                self.spacing
            } else {
                0.0
            };
            let trailing_y = row_height + trailing_gap;
            let height = trailing_y + trailing_size.height;
            return layout::Node::with_children(
                Size::new(width, height),
                vec![
                    content,
                    reactions,
                    footer.move_to(Point::new(meta_x, meta_y)),
                    trailing.move_to(Point::new(0.0, trailing_y)),
                ],
            );
        }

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
