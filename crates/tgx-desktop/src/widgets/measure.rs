//! Layout measurement wrapper for virtualized content.
//!
//! iced exposes layout sizes only during `Widget::layout`, while messages can
//! only be published from `Widget::update`. This wrapper keeps the widget tree
//! intact and compares the laid-out height with the height expected by the
//! virtual list, publishing a correction when they diverge.

use iced::advanced::layout;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

const HEIGHT_EPSILON: f32 = 1.0;

#[derive(Default)]
struct State {
    last_expected: f32,
    last_reported: Option<f32>,
}

pub fn measure_height<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    expected_height: f32,
    on_measured: impl Fn(f32) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(MeasureHeight {
        content: content.into(),
        expected_height,
        on_measured: Box::new(on_measured),
    })
}

struct MeasureHeight<'a, Message> {
    content: Element<'a, Message>,
    expected_height: f32,
    on_measured: Box<dyn Fn(f32) -> Message + 'a>,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for MeasureHeight<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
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

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let measured = layout.bounds().height;
        let state = tree.state.downcast_mut::<State>();
        if (state.last_expected - self.expected_height).abs() > HEIGHT_EPSILON {
            state.last_expected = self.expected_height;
            state.last_reported = None;
        }
        if measured.is_finite() && measured > 0.0 {
            if (measured - self.expected_height).abs() <= HEIGHT_EPSILON {
                state.last_reported = None;
            } else if state
                .last_reported
                .is_none_or(|prev| (measured - prev).abs() > HEIGHT_EPSILON)
            {
                state.last_reported = Some(measured);
                shell.publish((self.on_measured)(measured));
            }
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<MeasureHeight<'a, Message>> for Element<'a, Message> {
    fn from(measure: MeasureHeight<'a, Message>) -> Self {
        Element::new(measure)
    }
}
