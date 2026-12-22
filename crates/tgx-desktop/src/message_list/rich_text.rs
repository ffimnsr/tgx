//! Rich-text entity rendering and link hit routing for message bubbles.

use tgx_core::model::MessageEntity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub pre: bool,
    pub quote: bool,
    pub spoiler: bool,
    pub mention: bool,
    pub hashtag: bool,
    pub command: bool,
    pub link: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    Url(String),
    Mention(String),
    Hashtag(String),
    Command(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichSpan {
    pub text: String,
    pub style: TextStyle,
    pub target: Option<LinkTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichLink {
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub target: LinkTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichText {
    pub spans: Vec<RichSpan>,
    pub links: Vec<RichLink>,
}

impl RichText {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            out.push_str(&span.text);
        }
        out
    }

    /// Resolve a link/mention/hashtag/command at a UTF-16 offset.
    pub fn hit_test(&self, utf16_offset: u32) -> Option<&RichLink> {
        self.links
            .iter()
            .find(|link| utf16_offset >= link.start && utf16_offset < link.end)
    }

    pub fn link_at(&self, utf16_offset: u32) -> Option<&LinkTarget> {
        self.hit_test(utf16_offset).map(|link| &link.target)
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// Render text plus Telegram-style entities into styled spans. Offsets and
/// lengths are interpreted as UTF-16 code units (matching Telegram entities),
/// so emoji and other surrogate pairs are sliced safely.
pub fn render(text: &str, entities: &[MessageEntity]) -> RichText {
    if text.is_empty() {
        return RichText::default();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut starts = Vec::with_capacity(chars.len());
    let mut cursor = 0_u32;
    for ch in &chars {
        starts.push(cursor);
        cursor += ch.len_utf16() as u32;
    }
    let total_utf16 = cursor;

    let mut per_char: Vec<(TextStyle, Option<LinkTarget>)> =
        vec![(TextStyle::default(), None); chars.len()];
    for entity in entities {
        let start = entity.offset.min(total_utf16);
        let end = entity.offset.saturating_add(entity.length).min(total_utf16);
        if start >= end {
            continue;
        }
        let kind = entity.kind.to_ascii_lowercase();
        let slice = slice_utf16(text, start, end);
        let mut style = TextStyle::default();
        let mut target = None;
        match kind.as_str() {
            "bold" | "strong" => style.bold = true,
            "italic" | "em" => style.italic = true,
            "underline" => style.underline = true,
            "strike" | "strikethrough" | "del" => style.strikethrough = true,
            "code" | "monospace" => style.code = true,
            "pre" => {
                style.code = true;
                style.pre = true;
            }
            "blockquote" | "quote" => style.quote = true,
            "spoiler" => style.spoiler = true,
            "mention" | "text_mention" => {
                style.mention = true;
                target = Some(LinkTarget::Mention(slice.clone()));
            }
            "hashtag" => {
                style.hashtag = true;
                target = Some(LinkTarget::Hashtag(slice.clone()));
            }
            "bot_command" | "command" => {
                style.command = true;
                target = Some(LinkTarget::Command(slice.clone()));
            }
            "url" | "text_url" | "text_link" | "link" => {
                style.link = true;
                let url = entity
                    .url
                    .clone()
                    .filter(|url| !url.trim().is_empty())
                    .unwrap_or(slice);
                target = Some(LinkTarget::Url(url));
            }
            _ => continue,
        }
        for (index, ch_start) in starts.iter().enumerate() {
            let ch_end = *ch_start + chars[index].len_utf16() as u32;
            if *ch_start < end && ch_end > start {
                per_char[index].0.merge(style);
                if target.is_some() {
                    per_char[index].1 = target.clone();
                }
            }
        }
    }

    let mut spans: Vec<RichSpan> = Vec::new();
    let mut links: Vec<RichLink> = Vec::new();
    let mut span_start = 0_u32;
    for (index, ch) in chars.iter().enumerate() {
        let (style, target) = &per_char[index];
        let text_value = ch.to_string();
        if let Some(last) = spans.last_mut() {
            if last.style == *style && last.target == *target {
                last.text.push(*ch);
                continue;
            }
        }
        // Close any previous span's link range before starting a new span.
        if let Some(previous) = spans.last() {
            if let Some(target) = &previous.target {
                links.push(RichLink {
                    start: span_start,
                    end: starts[index],
                    text: previous.text.clone(),
                    target: target.clone(),
                });
            }
        }
        span_start = starts[index];
        spans.push(RichSpan {
            text: text_value,
            style: *style,
            target: target.clone(),
        });
    }
    if let Some(last) = spans.last() {
        if let Some(target) = &last.target {
            links.push(RichLink {
                start: span_start,
                end: total_utf16,
                text: last.text.clone(),
                target: target.clone(),
            });
        }
    }
    RichText { spans, links }
}

impl TextStyle {
    fn merge(&mut self, other: TextStyle) {
        self.bold |= other.bold;
        self.italic |= other.italic;
        self.underline |= other.underline;
        self.strikethrough |= other.strikethrough;
        self.code |= other.code;
        self.pre |= other.pre;
        self.quote |= other.quote;
        self.spoiler |= other.spoiler;
        self.mention |= other.mention;
        self.hashtag |= other.hashtag;
        self.command |= other.command;
        self.link |= other.link;
    }
}

fn slice_utf16(text: &str, start: u32, end: u32) -> String {
    let mut result = String::new();
    let mut cursor = 0_u32;
    for ch in text.chars() {
        let len = ch.len_utf16() as u32;
        let ch_end = cursor + len;
        if ch_end > start && cursor < end {
            result.push(ch);
        }
        cursor = ch_end;
        if cursor >= end {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(kind: &str, offset: u32, length: u32, url: Option<&str>) -> MessageEntity {
        MessageEntity {
            kind: kind.to_string(),
            offset,
            length,
            url: url.map(str::to_string),
        }
    }

    #[test]
    fn renders_entities_and_preserves_plain_text() {
        let text = "bold italic `code` > quote @ada #tag /cmd";
        let entities = vec![
            entity("bold", 0, 4, None),
            entity("italic", 5, 6, None),
            entity("code", 12, 6, None),
            entity("blockquote", 19, 7, None),
            entity("mention", 27, 4, None),
            entity("hashtag", 32, 4, None),
            entity("bot_command", 37, 4, None),
        ];
        let rich = render(text, &entities);
        assert_eq!(rich.plain_text(), text);
        assert!(rich.spans.iter().any(|span| span.style.bold));
        assert!(rich.spans.iter().any(|span| span.style.italic));
        assert!(rich.spans.iter().any(|span| span.style.code));
        assert!(rich.spans.iter().any(|span| span.style.quote));
        assert!(rich.spans.iter().any(|span| span.style.mention));
        assert!(rich.spans.iter().any(|span| span.style.hashtag));
        assert!(rich.spans.iter().any(|span| span.style.command));
    }

    #[test]
    fn link_hit_routing_uses_utf16_offsets() {
        let text = "see [docs](https://example.com) now";
        let entities = vec![entity("text_url", 4, 27, Some("https://example.com"))];
        let rich = render(text, &entities);
        assert_eq!(
            rich.link_at(4),
            Some(&LinkTarget::Url("https://example.com".to_string()))
        );
        assert_eq!(
            rich.link_at(10),
            Some(&LinkTarget::Url("https://example.com".to_string()))
        );
        assert_eq!(rich.link_at(0), None);
        assert_eq!(rich.link_at(31), None);
        assert_eq!(rich.links.len(), 1);
        assert_eq!(rich.links[0].text, "[docs](https://example.com)");
    }

    #[test]
    fn utf16_offsets_handle_emoji_without_panicking() {
        let text = "😀 hi @ada";
        // "😀" is 2 UTF-16 units; mention starts at 6.
        let entities = vec![entity("mention", 6, 4, None)];
        let rich = render(text, &entities);
        assert_eq!(rich.plain_text(), text);
        assert!(rich.spans.iter().any(|span| span.style.mention));
        assert_eq!(rich.links.len(), 1);
        assert_eq!(rich.links[0].text, "@ada");
    }

    #[test]
    fn empty_and_invalid_entities_are_safe() {
        assert!(render("", &[]).is_empty());
        let rich = render(
            "hello",
            &[entity("bold", 10, 5, None), entity("unknown", 0, 2, None)],
        );
        assert_eq!(rich.plain_text(), "hello");
        assert_eq!(rich.spans.len(), 1);
        assert!(!rich.spans[0].style.bold);
    }
}
