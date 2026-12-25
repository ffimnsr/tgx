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
    pub custom_emoji: bool,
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

    /// Shared-link rows as `(display_text, url)` pairs, including plain-text
    /// URLs that may not have entity metadata.
    pub fn url_links(&self) -> Vec<(String, String)> {
        let mut links: Vec<(String, String)> = Vec::new();
        let mut push = |text: &str, url: &str| {
            let url = url.trim();
            if url.is_empty() {
                return;
            }
            if links.iter().any(|(_, existing)| existing == url) {
                return;
            }
            let text = text.trim();
            let display = if text.is_empty() { url } else { text };
            links.push((display.to_string(), url.to_string()));
        };
        for link in &self.links {
            if let LinkTarget::Url(url) = &link.target {
                push(&link.text, url);
            }
        }
        for token in self.plain_text().split_whitespace() {
            let trimmed = token.trim_matches(|ch: char| {
                matches!(
                    ch,
                    '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';' | '!'
                )
            });
            let trimmed = trimmed.trim_end_matches('.');
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                push(trimmed, trimmed);
            } else if trimmed.starts_with("t.me/") || trimmed.starts_with("www.") {
                let url = format!("https://{trimmed}");
                push(trimmed, &url);
            }
        }
        links
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Borrow the full text without allocating when no formatting is present.
    pub fn single_plain_text(&self) -> Option<&str> {
        if self.spans.len() != 1 {
            return None;
        }
        let span = &self.spans[0];
        (span.style == TextStyle::default() && span.target.is_none()).then_some(span.text.as_str())
    }

    pub fn is_plain(&self) -> bool {
        self.spans
            .iter()
            .all(|span| span.style == TextStyle::default() && span.target.is_none())
    }

    pub fn char_count(&self) -> usize {
        self.spans
            .iter()
            .map(|span| span.text.chars().count())
            .sum()
    }

    pub fn has_newline(&self) -> bool {
        self.spans.iter().any(|span| span.text.contains('\n'))
    }

    /// Estimate wrapped line count without allocating plain text. ASCII counts
    /// as one unit and wider characters as two units.
    pub fn estimated_lines(&self, max_units: usize) -> usize {
        let max_units = max_units.max(1);
        let mut lines = 1usize;
        let mut units = 0usize;
        for span in &self.spans {
            for ch in span.text.chars() {
                if ch == '\n' {
                    lines += 1;
                    units = 0;
                    continue;
                }
                let width = if ch.is_ascii() { 1 } else { 2 };
                if units + width > max_units {
                    lines += 1;
                    units = width;
                } else {
                    units += width;
                }
            }
        }
        lines
    }
}

/// Render text plus Telegram-style entities into styled spans. Offsets and
/// lengths are interpreted as UTF-16 code units (matching Telegram entities),
/// so emoji and other surrogate pairs are sliced safely.
pub fn render(text: &str, entities: &[MessageEntity]) -> RichText {
    if text.is_empty() {
        return RichText::default();
    }
    if entities.is_empty() {
        return RichText {
            spans: vec![RichSpan {
                text: text.to_string(),
                style: TextStyle::default(),
                target: None,
            }],
            links: Vec::new(),
        };
    }
    let chars: Vec<char> = text.chars().collect();
    let mut starts = Vec::with_capacity(chars.len());
    let mut byte_offsets = Vec::with_capacity(chars.len() + 1);
    let mut cursor = 0_u32;
    for (byte_index, ch) in text.char_indices() {
        starts.push(cursor);
        byte_offsets.push(byte_index);
        cursor += ch.len_utf16() as u32;
    }
    byte_offsets.push(text.len());
    let total_utf16 = cursor;

    let mut per_char: Vec<(TextStyle, Option<usize>)> =
        vec![(TextStyle::default(), None); chars.len()];
    let mut targets: Vec<LinkTarget> = Vec::new();
    for entity in entities {
        let start = entity.offset.min(total_utf16);
        let end = entity.offset.saturating_add(entity.length).min(total_utf16);
        if start >= end {
            continue;
        }
        let kind = entity.kind.to_ascii_lowercase();
        let mut style = TextStyle::default();
        // Exact UTF-16 range -> char index range via binary search so long
        // messages with many entities do not scan every character per entity.
        let mut first = starts.partition_point(|ch_start| *ch_start < start);
        if first > 0 {
            let previous_end = starts[first - 1] + chars[first - 1].len_utf16() as u32;
            if previous_end > start {
                first -= 1;
            }
        }
        let last = starts.partition_point(|ch_start| *ch_start < end);
        if first >= last {
            continue;
        }
        let slice = &text[byte_offsets[first]..byte_offsets[last]];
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
                target = Some(LinkTarget::Mention(slice.to_string()));
            }
            "hashtag" => {
                style.hashtag = true;
                target = Some(LinkTarget::Hashtag(slice.to_string()));
            }
            "bot_command" | "command" => {
                style.command = true;
                target = Some(LinkTarget::Command(slice.to_string()));
            }
            "custom_emoji" => style.custom_emoji = true,
            "url" | "text_url" | "text_link" | "link" => {
                style.link = true;
                let url = entity
                    .url
                    .clone()
                    .filter(|url| !url.trim().is_empty())
                    .unwrap_or_else(|| slice.to_string());
                target = Some(LinkTarget::Url(url));
            }
            _ => continue,
        }
        let target_index = target.map(|target| {
            targets.push(target);
            targets.len() - 1
        });
        for slot in &mut per_char[first..last] {
            slot.0.merge(style);
            if let Some(index) = target_index {
                slot.1 = Some(index);
            }
        }
    }

    let mut spans: Vec<RichSpan> = Vec::new();
    let mut span_targets: Vec<Option<usize>> = Vec::new();
    let mut links: Vec<RichLink> = Vec::new();
    let mut span_start = 0_u32;
    for (index, ch) in chars.iter().enumerate() {
        let (style, target) = per_char[index];
        if let Some(last_index) = spans.len().checked_sub(1) {
            if spans[last_index].style == style && span_targets[last_index] == target {
                spans[last_index].text.push(*ch);
                continue;
            }
            if let Some(target) = &spans[last_index].target {
                links.push(RichLink {
                    start: span_start,
                    end: starts[index],
                    text: spans[last_index].text.clone(),
                    target: target.clone(),
                });
            }
        }
        span_start = starts[index];
        spans.push(RichSpan {
            text: String::new(),
            style,
            target: target.map(|index| targets[index].clone()),
        });
        span_targets.push(target);
        spans.last_mut().expect("just pushed span").text.push(*ch);
    }
    if let Some(last_index) = spans.len().checked_sub(1) {
        if let Some(target) = &spans[last_index].target {
            links.push(RichLink {
                start: span_start,
                end: total_utf16,
                text: spans[last_index].text.clone(),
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
        self.custom_emoji |= other.custom_emoji;
    }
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
            document_id: None,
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
    fn shared_url_links_use_entity_target_and_plain_fallback() {
        let text = "click here or visit https://example.com/docs.";
        let entities = vec![entity(
            "text_url",
            0,
            10,
            Some("https://example.com/target"),
        )];
        let rich = render(text, &entities);
        assert_eq!(
            rich.url_links(),
            vec![
                (
                    "click here".to_string(),
                    "https://example.com/target".to_string()
                ),
                (
                    "https://example.com/docs".to_string(),
                    "https://example.com/docs".to_string()
                ),
            ]
        );

        let plain = render("join t.me/example and www.example.com", &[]);
        assert_eq!(
            plain.url_links(),
            vec![
                (
                    "t.me/example".to_string(),
                    "https://t.me/example".to_string()
                ),
                (
                    "www.example.com".to_string(),
                    "https://www.example.com".to_string()
                ),
            ]
        );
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
    fn custom_emoji_entities_mark_span_without_losing_text() {
        let text = "hi 😀";
        let mut entity = entity("custom_emoji", 3, 2, None);
        entity.document_id = Some(777);
        let rich = render(text, &[entity]);
        assert_eq!(rich.plain_text(), text);
        assert!(rich.spans.iter().any(|span| span.style.custom_emoji));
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

    #[test]
    fn overlapping_bold_hashtag_entities_keep_hashtag_targets() {
        let text = "标签：#直播录屏 #stripchat";
        let entities = vec![
            entity("bold", 0, 3, None),
            entity("hashtag", 3, 5, None),
            entity("bold", 3, 5, None),
            entity("bold", 8, 1, None),
            entity("hashtag", 9, 10, None),
            entity("bold", 9, 10, None),
        ];
        let rich = render(text, &entities);
        assert_eq!(rich.plain_text(), text);
        let hashtags: Vec<&RichSpan> = rich
            .spans
            .iter()
            .filter(|span| span.style.hashtag)
            .collect();
        assert_eq!(hashtags.len(), 2);
        assert!(matches!(&hashtags[0].target, Some(LinkTarget::Hashtag(v)) if v == "#直播录屏"));
        assert!(matches!(&hashtags[1].target, Some(LinkTarget::Hashtag(v)) if v == "#stripchat"));
        assert_eq!(rich.links.len(), 2);
        assert_eq!(rich.links[0].text, "#直播录屏");
        assert_eq!(rich.links[1].text, "#stripchat");
    }
}
