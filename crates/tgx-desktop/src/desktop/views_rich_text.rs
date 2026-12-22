//! Rich message entity rendering for chat bubbles (TD-411).

use iced::widget::{button, container, rich_text, row, span, text, Column};
use iced::{Border, Color, Element, Font, Length, Padding};

use tgx_core::model::{MessageEntity, MessageId};
use tgx_desktop::theme::ThemePalette;

use super::style;
use super::Message;

/// Render message body text with rich Telegram formatting entities:
/// bold, italic, underline, strikethrough, inline code / preformatted blocks,
/// links, click-to-reveal spoilers, and blockquotes.
pub fn rich_message_body<'a>(
    message_id: MessageId,
    raw_text: &'a str,
    entities: &'a [MessageEntity],
    spoiler_revealed: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    if entities.is_empty() {
        return text(raw_text).size(14).color(primary).into();
    }

    let has_blockquote = entities.iter().any(|e| e.kind == "blockquote");
    let has_spoiler = entities.iter().any(|e| e.kind == "spoiler");

    let utf16_len = raw_text.encode_utf16().count() as u32;
    let mut boundaries = vec![0u32, utf16_len];
    for entity in entities {
        let start = entity.offset.min(utf16_len);
        let end = entity.offset.saturating_add(entity.length).min(utf16_len);
        if start < end {
            boundaries.push(start);
            boundaries.push(end);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut spans: Vec<iced::widget::text::Span<'a, Message, Font>> = Vec::new();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let Some(slice) = utf16_slice(raw_text, start, end) else {
            continue;
        };
        let active: Vec<&MessageEntity> = entities
            .iter()
            .filter(|e| e.offset <= start && e.offset.saturating_add(e.length) >= end)
            .collect();

        let is_bold = active.iter().any(|e| e.kind == "bold");
        let is_italic = active.iter().any(|e| e.kind == "italic");
        let is_underline = active.iter().any(|e| e.kind == "underline");
        let is_strike = active
            .iter()
            .any(|e| e.kind == "strike" || e.kind == "strikethrough");
        let is_code = active.iter().any(|e| e.kind == "code" || e.kind == "pre");
        let is_link = active.iter().any(|e| {
            matches!(
                e.kind.as_str(),
                "url" | "text_url" | "mention" | "hashtag" | "bot_command"
            )
        });
        let is_spoiler = active.iter().any(|e| e.kind == "spoiler");

        let rendered_slice: std::borrow::Cow<'a, str> = if is_spoiler && !spoiler_revealed {
            std::borrow::Cow::Owned("█".repeat(slice.chars().count().max(1)))
        } else {
            std::borrow::Cow::Borrowed(slice)
        };

        let mut sp = span(rendered_slice);
        if is_code {
            sp = sp.font(Font::MONOSPACE);
        } else if is_bold {
            sp = sp.font(style::font_bold());
        } else if is_italic {
            sp = sp.font(Font {
                style: iced::font::Style::Italic,
                ..Font::DEFAULT
            });
        }

        if is_underline || is_link {
            sp = sp.underline(true);
        }
        if is_strike {
            sp = sp.strikethrough(true);
        }

        if is_spoiler && !spoiler_revealed {
            sp = sp.color(secondary);
        } else if is_link {
            sp = sp.color(accent);
        } else if is_code {
            sp = sp.color(primary).background(if style::is_dark(&palette) {
                Color::from_rgba(1.0, 1.0, 1.0, 0.10)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.06)
            });
        } else {
            sp = sp.color(primary);
        }

        spans.push(sp);
    }

    let body: Element<'a, Message> = if spans.is_empty() {
        text(raw_text).size(14).color(primary).into()
    } else {
        rich_text(spans).size(14).into()
    };

    let decorated: Element<'a, Message> = if has_blockquote {
        row![
            container(iced::widget::space().width(Length::Fixed(3.0)))
                .height(Length::Shrink)
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(accent)),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            container(body).padding(Padding::from([2.0, 6.0])),
        ]
        .spacing(4.0)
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

fn utf16_slice(text: &str, start_u16: u32, end_u16: u32) -> Option<&str> {
    let mut cur_u16 = 0u32;
    let mut byte_start = None;
    let mut byte_end = None;
    for (byte_idx, ch) in text.char_indices() {
        if cur_u16 == start_u16 {
            byte_start = Some(byte_idx);
        }
        if cur_u16 == end_u16 {
            byte_end = Some(byte_idx);
            break;
        }
        cur_u16 += ch.len_utf16() as u32;
    }
    if cur_u16 == end_u16 && byte_end.is_none() {
        byte_end = Some(text.len());
    }
    let s = byte_start?;
    let e = byte_end.unwrap_or(text.len());
    (s <= e && e <= text.len()).then(|| &text[s..e])
}
