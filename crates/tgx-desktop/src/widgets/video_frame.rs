//! Video frame widget that pre-allocates each RGBA handle before drawing.
//!
//! `iced` uploads large `Handle::from_rgba` images asynchronously by default,
//! which makes animated video frames flicker blank while uploads complete.
//! Holding an explicit [`image::Allocation`] in widget state forces a
//! synchronous upload and guarantees the frame is visible in the same render.

use iced::advanced::image;
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{renderer, Clipboard, Layout, Shell};
use iced::widget::image::Handle;
use iced::{ContentFit, Element, Event, Length, Rectangle, Size, Theme, Vector};

#[derive(Default)]
struct State {
    handle_id: Option<image::Id>,
    allocation: Option<image::Allocation>,
    size: Size<u32>,
}

pub fn video_frame<'a, Message: Clone + 'a>(handle: Handle) -> Element<'a, Message> {
    Element::new(VideoSurface { handle })
}

struct VideoSurface {
    handle: Handle,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for VideoSurface {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        Vec::new()
    }

    fn diff(&self, _tree: &mut Tree) {}

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fill,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        if state.handle_id != Some(self.handle.id()) || state.allocation.is_none() {
            match <iced::Renderer as image::Renderer>::load_image(renderer, &self.handle) {
                Ok(allocation) => {
                    state.size = allocation.size();
                    state.allocation = Some(allocation);
                }
                Err(_) => {
                    state.size = Size::new(1, 1);
                    state.allocation = None;
                }
            }
            state.handle_id = Some(self.handle.id());
        }
        let intrinsic = Size::new(state.size.width as f32, state.size.height as f32);
        layout::Node::new(limits.resolve(Length::Fill, Length::Fill, intrinsic))
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        _layout: Layout<'_>,
        _renderer: &iced::Renderer,
        _operation: &mut dyn Operation,
    ) {
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        _event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        mouse::Interaction::None
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let Some(allocation) = state.allocation.as_ref() else {
            return;
        };
        let bounds = layout.bounds();
        let intrinsic = Size::new(state.size.width as f32, state.size.height as f32);
        let full = ContentFit::Contain.fit(intrinsic, Size::new(bounds.width, bounds.height));
        let drawing_bounds = Rectangle {
            x: bounds.x + (bounds.width - full.width) / 2.0,
            y: bounds.y + (bounds.height - full.height) / 2.0,
            width: full.width,
            height: full.height,
        };
        let mut frame = image::Image::new(allocation.handle().clone());
        frame.snap = true;
        <iced::Renderer as image::Renderer>::draw_image(renderer, frame, drawing_bounds, bounds);
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut Tree,
        _layout: Layout<'b>,
        _renderer: &iced::Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, iced::Renderer>> {
        None
    }
}

impl<'a, Message: Clone + 'a> From<VideoSurface> for Element<'a, Message> {
    fn from(surface: VideoSurface) -> Self {
        Element::new(surface)
    }
}
