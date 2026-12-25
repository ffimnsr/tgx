//! Inline selectable bubble text: a transparent read-only `text_editor`
//! overlays the normal rendered text so users can drag-select, double-click
//! words, and press Ctrl+C directly in a message bubble without a modal.

use std::ops::Range;

use iced::advanced::layout;
use iced::advanced::text::highlighter::{self, Highlighter};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Layout, Shell};
use iced::widget::text_editor;
use iced::{
    Background, Border, Color, Element, Event, Font, Length, Padding, Rectangle, Size, Theme,
};

use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::fonts;
use tgx_desktop::message_list::{RichText, TextStyle};
use tgx_desktop::theme::ThemePalette;

use super::style;
use super::Message;

/// Build the inline selectable text layer over an already styled visual
/// element. `rich` supplies font metrics for styled spans so the transparent
/// editor wraps and hit-tests identically to the visible text.
pub fn overlay<'a>(
    visual: Element<'a, Message>,
    peer_id: PeerId,
    message_id: MessageId,
    content: Option<&'a text_editor::Content>,
    rich: Option<&RichText>,
    size: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let Some(content) = content else {
        return visual;
    };
    let selection = style::color_alpha(palette.colors.accent, 0.35);
    let editor = text_editor(content)
        .on_action(move |action| Message::SelectableTextAction {
            peer_id,
            message_id,
            action,
        })
        .font(style::font_regular())
        .size(size)
        .padding(Padding::from(0.0))
        .height(Length::Fill)
        .highlight_with::<SelectableTextHighlighter>(highlight_settings(rich), |font, _| {
            highlighter::Format {
                color: Some(Color::TRANSPARENT),
                font: Some(*font),
            }
        })
        .style(move |_, _| text_editor::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            placeholder: Color::TRANSPARENT,
            value: Color::TRANSPARENT,
            selection,
        });

    Element::new(SelectableTextOverlay {
        editor: editor.into(),
        visual,
    })
}

#[derive(Debug, Clone, PartialEq)]
struct FontRange {
    range: Range<usize>,
    font: Font,
}

#[derive(Debug, Clone, PartialEq, Default)]
struct HighlightSettings {
    lines: Vec<Vec<FontRange>>,
}

struct SelectableTextHighlighter {
    lines: Vec<Vec<FontRange>>,
    current_line: usize,
}

impl Highlighter for SelectableTextHighlighter {
    type Settings = HighlightSettings;
    type Highlight = Font;
    type Iterator<'a>
        = std::vec::IntoIter<(Range<usize>, Font)>
    where
        Self: 'a;

    fn new(settings: &Self::Settings) -> Self {
        Self {
            lines: settings.lines.clone(),
            current_line: 0,
        }
    }

    fn update(&mut self, new_settings: &Self::Settings) {
        self.lines = new_settings.lines.clone();
        self.current_line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn highlight_line(&mut self, _line: &str) -> Self::Iterator<'_> {
        let ranges = self
            .lines
            .get(self.current_line)
            .cloned()
            .unwrap_or_default();
        self.current_line = self.current_line.saturating_add(1);
        let highlighted: Vec<(Range<usize>, Font)> = ranges
            .into_iter()
            .map(|span| (span.range, span.font))
            .collect();
        highlighted.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

fn highlight_settings(rich: Option<&RichText>) -> HighlightSettings {
    let Some(rich) = rich else {
        return HighlightSettings::default();
    };
    let mut lines: Vec<Vec<FontRange>> = vec![Vec::new()];
    let mut line_len = 0usize;
    for span in &rich.spans {
        let font = font_for_style(&span.style);
        let mut first = true;
        for segment in span.text.split('\n') {
            if !first {
                lines.push(Vec::new());
                line_len = 0;
            }
            if !segment.is_empty() {
                let end = line_len + segment.len();
                if font != style::font_regular() {
                    let line = lines.last_mut().expect("current line exists");
                    match line.last_mut() {
                        Some(last) if last.font == font && last.range.end == line_len => {
                            last.range.end = end;
                        }
                        _ => line.push(FontRange {
                            range: line_len..end,
                            font,
                        }),
                    }
                }
                line_len = end;
            }
            first = false;
        }
    }
    HighlightSettings { lines }
}

fn font_for_style(text_style: &TextStyle) -> Font {
    if text_style.pre || text_style.code {
        Font::MONOSPACE
    } else if text_style.bold {
        style::font_bold()
    } else if text_style.italic {
        Font {
            style: iced::font::Style::Italic,
            ..fonts::ui_font()
        }
    } else {
        style::font_regular()
    }
}

struct SelectableTextOverlay<'a> {
    editor: Element<'a, Message>,
    visual: Element<'a, Message>,
}

impl Widget<Message, Theme, iced::Renderer> for SelectableTextOverlay<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.editor), Tree::new(&self.visual)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.editor, &self.visual]);
    }

    fn size(&self) -> Size<Length> {
        self.visual.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let visual = self
            .visual
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, limits);
        let size = visual.size();
        let editor_limits = layout::Limits::new(Size::ZERO, size);
        let editor =
            self.editor
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &editor_limits);
        layout::Node::with_children(size, vec![editor, visual])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(editor_layout) = layout.children().next() {
            self.editor.as_widget_mut().operate(
                &mut tree.children[0],
                editor_layout,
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
        if matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
            return;
        }
        let mut layouts = layout.children();
        let editor_layout = layouts.next();
        let visual_layout = layouts.next();
        if let Some(visual_layout) = visual_layout {
            self.visual.as_widget_mut().update(
                &mut tree.children[1],
                event,
                visual_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
        }
        if let Some(editor_layout) = editor_layout {
            self.editor.as_widget_mut().update(
                &mut tree.children[0],
                event,
                editor_layout,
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
        let mut layouts = layout.children();
        let editor_layout = layouts.next();
        let visual_layout = layouts.next();
        if let Some(visual_layout) = visual_layout {
            let interaction = self.visual.as_widget().mouse_interaction(
                &tree.children[1],
                visual_layout,
                cursor,
                viewport,
                renderer,
            );
            if interaction != mouse::Interaction::None {
                return interaction;
            }
        }
        editor_layout
            .map(|editor_layout| {
                self.editor.as_widget().mouse_interaction(
                    &tree.children[0],
                    editor_layout,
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
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut layouts = layout.children();
        let editor_layout = layouts.next();
        let visual_layout = layouts.next();
        if let Some(editor_layout) = editor_layout {
            self.editor.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                defaults,
                editor_layout,
                cursor,
                viewport,
            );
        }
        if let Some(visual_layout) = visual_layout {
            self.visual.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                defaults,
                visual_layout,
                cursor,
                viewport,
            );
        }
    }
}
