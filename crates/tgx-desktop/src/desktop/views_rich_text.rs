//! Rich message entity rendering for chat bubbles (TD-411).

use std::borrow::Cow;

use iced::widget::{button, container, rich_text, row, span, text, Column};
use iced::{Border, Color, Element, Font, Length, Padding};

use tgx_core::model::{MessageId, PeerId};
use tgx_desktop::message_list::{LinkTarget, RichText};
use tgx_desktop::theme::ThemePalette;

use super::style;
use super::views_selectable_text;
use super::Message;

/// Render a precomputed rich message body with click-to-reveal spoilers and
/// blockquotes. Using the cached spans avoids rescanning entities and avoids
/// O(n) message lookups while scrolling long histories.
pub fn rich_message_body<'a>(
    message_id: MessageId,
    peer_id: PeerId,
    rich: &'a RichText,
    spoiler_revealed: bool,
    selectable: Option<&'a iced::widget::text_editor::Content>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let has_blockquote = rich.spans.iter().any(|span| span.style.quote);
    let has_spoiler = rich.spans.iter().any(|span| span.style.spoiler);

    let mut spans: Vec<iced::widget::text::Span<'a, LinkTarget, Font>> =
        Vec::with_capacity(rich.spans.len());
    for rich_span in &rich.spans {
        let rendered: Cow<'a, str> = if rich_span.style.spoiler && !spoiler_revealed {
            Cow::Owned("█".repeat(rich_span.text.chars().count().max(1)))
        } else {
            Cow::Borrowed(rich_span.text.as_str())
        };
        let mut sp = span(rendered);
        if rich_span.style.pre || rich_span.style.code {
            sp = sp.font(Font::MONOSPACE);
        } else if rich_span.style.bold {
            sp = sp.font(style::font_bold());
        } else if rich_span.style.italic {
            sp = sp.font(Font {
                style: iced::font::Style::Italic,
                ..tgx_desktop::fonts::ui_font()
            });
        }
        if rich_span.style.underline {
            sp = sp.underline(true);
        }
        if rich_span.style.strikethrough {
            sp = sp.strikethrough(true);
        }
        if rich_span.style.spoiler && !spoiler_revealed {
            sp = sp.color(secondary);
        } else if rich_span.style.custom_emoji
            || rich_span.style.link
            || rich_span.style.mention
            || rich_span.style.hashtag
            || rich_span.style.command
        {
            sp = sp.color(accent);
        } else if rich_span.style.pre || rich_span.style.code {
            sp = sp.color(primary).background(if style::is_dark(&palette) {
                Color::from_rgba(1.0, 1.0, 1.0, 0.10)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.06)
            });
        } else {
            sp = sp.color(primary);
        }
        let hidden_spoiler = rich_span.style.spoiler && !spoiler_revealed;
        if let Some(target) = rich_span.target.clone() {
            if !hidden_spoiler {
                sp = sp.link(target);
            }
        }
        spans.push(sp);
    }

    let body: Element<'a, Message> = if spans.is_empty() {
        text("").size(14).color(primary).into()
    } else {
        rich_text(spans)
            .size(14)
            .on_link_click(Message::OpenLinkTarget)
            .into()
    };
    let body = views_selectable_text::overlay(
        body,
        peer_id,
        message_id,
        selectable,
        Some(rich),
        14.0,
        palette,
    );

    let decorated: Element<'a, Message> = if has_blockquote {
        let quote_bg = style::color_alpha(
            palette.colors.accent,
            if style::is_dark(&palette) { 0.14 } else { 0.09 },
        );
        container(
            row![
                container(iced::widget::space().width(Length::Fixed(3.0)))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(iced::Background::Color(accent)),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                container(body)
                    .padding(Padding::from([4.0, 8.0]))
                    .width(Length::Fill),
                container(text("❞").size(12).color(accent)).padding(Padding::from([2.0, 6.0])),
            ]
            .spacing(2.0),
        )
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(quote_bg)),
            border: Border::default().rounded(6.0),
            ..Default::default()
        })
        .into()
    } else {
        body
    };

    if has_spoiler {
        let mut col = Column::new().spacing(4.0).push(decorated);
        let toggle_label = if spoiler_revealed {
            "Hide spoiler"
        } else {
            "Reveal spoiler"
        };
        col = col.push(
            button(text(toggle_label).size(11).color(accent))
                .on_press(Message::ToggleSpoiler(message_id))
                .padding(Padding::from([2.0, 6.0]))
                .style(move |_, status| style::icon_button(&palette, status)),
        );
        col.into()
    } else {
        decorated
    }
}
