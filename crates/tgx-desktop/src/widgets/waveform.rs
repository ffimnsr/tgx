//! Custom waveform bar renderer shared by voice bubbles and the live recording
//! strip (TD-403).

use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{renderer, Clipboard, Layout, Renderer as _, Shell};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Theme, Vector};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveformBar {
    pub x: f32,
    pub width: f32,
    pub height: f32,
    pub played: bool,
}

/// Deterministic bar geometry for a `width` x `height` box.  `bars` values are
/// normalized 0.0..=1.0 and `progress` is 0.0..=1.0.
pub fn waveform_bar_layout(
    bars: &[f32],
    progress: f32,
    width: f32,
    height: f32,
) -> Vec<WaveformBar> {
    if bars.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let count = bars.len() as f32;
    let slot = width / count;
    let bar_width = (slot * 0.56).max(1.0);
    let gap = slot - bar_width;
    let progress = progress.clamp(0.0, 1.0);
    bars.iter()
        .enumerate()
        .map(|(index, value)| {
            let normalized = value.clamp(0.06, 1.0);
            let bar_height = (height * normalized).max(2.0);
            let x = index as f32 * (bar_width + gap) + gap * 0.5;
            let center = (x + bar_width * 0.5) / width;
            WaveformBar {
                x,
                width: bar_width,
                height: bar_height,
                played: center <= progress,
            }
        })
        .collect()
}

pub struct WaveformBars {
    bars: Vec<f32>,
    progress: f32,
    played: Color,
    unplayed: Color,
    width: f32,
    height: f32,
}

impl WaveformBars {
    pub fn new(
        bars: Vec<f32>,
        progress: f32,
        played: Color,
        unplayed: Color,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            bars,
            progress,
            played,
            unplayed,
            width,
            height,
        }
    }
}

pub fn waveform<'a, Message: Clone + 'a>(
    bars: Vec<f32>,
    progress: f32,
    played: Color,
    unplayed: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    Element::new(WaveformBars::new(
        bars, progress, played, unplayed, width, height,
    ))
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for WaveformBars {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        Vec::new()
    }

    fn diff(&self, _tree: &mut Tree) {}

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(self.width),
            Length::Fixed(self.height),
            Size::new(self.width, self.height),
        ))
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
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let bars = waveform_bar_layout(&self.bars, self.progress, bounds.width, bounds.height);
        let radius = bars
            .first()
            .map(|bar| (bar.width * 0.5).min(bounds.width * 0.25))
            .unwrap_or(1.0);
        for bar in bars {
            let y = bounds.y + (bounds.height - bar.height) * 0.5;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x + bar.x,
                        y,
                        width: bar.width,
                        height: bar.height,
                    },
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: radius.into(),
                    },
                    ..renderer::Quad::default()
                },
                if bar.played {
                    self.played
                } else {
                    self.unplayed
                },
            );
        }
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

impl<Message: Clone> From<WaveformBars> for Element<'_, Message> {
    fn from(widget: WaveformBars) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_layout_respects_progress_and_height() {
        let bars = [0.5, 1.0, 0.25, 0.75];
        let layout = waveform_bar_layout(&bars, 0.5, 100.0, 40.0);
        assert_eq!(layout.len(), 4);
        assert!(layout[0].played);
        assert!(layout[1].played);
        assert!(!layout[2].played);
        assert!(!layout[3].played);
        assert_eq!(layout[1].height, 40.0);
        assert_eq!(layout[2].height, 10.0);
        assert!(layout.windows(2).all(|pair| pair[0].x < pair[1].x));
        for bar in &layout {
            assert!(bar.x >= 0.0 && bar.x + bar.width <= 100.01);
        }
    }

    #[test]
    fn empty_or_degenerate_layout_is_empty() {
        assert!(waveform_bar_layout(&[], 0.5, 10.0, 10.0).is_empty());
        assert!(waveform_bar_layout(&[0.5], 0.5, 0.0, 10.0).is_empty());
    }
}
