//! Outgoing text validation, sanitization, and lightweight entity extraction
//! at the send boundary.

use tgx_core::model::MessageEntity;

use crate::i18n::MessageKey;

pub const MAX_MESSAGE_UTF16: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreparedText {
    pub text: String,
    pub entities: Vec<MessageEntity>,
}

pub fn prepare_outgoing_text(raw: &str) -> Result<PreparedText, MessageKey> {
    if raw.contains('\0') {
        return Err(MessageKey::ComposerUnsafeText);
    }
    let mut normalized = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                normalized.push('\n');
            }
            '\n' | '\t' => normalized.push(ch),
            ch if ch.is_control() => return Err(MessageKey::ComposerUnsafeText),
            ch => normalized.push(ch),
        }
    }
    if normalized.trim().is_empty() {
        return Err(MessageKey::ComposerEmpty);
    }
    if normalized.encode_utf16().count() > MAX_MESSAGE_UTF16 {
        return Err(MessageKey::ComposerTooLong);
    }
    let (text, entities) = extract_entities(&normalized);
    Ok(PreparedText { text, entities })
}

fn extract_entities(input: &str) -> (String, Vec<MessageEntity>) {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut entities = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let at_line_start = index == 0 || chars[index - 1] == '\n';
        if at_line_start && chars[index] == '>' && chars.get(index + 1) == Some(&' ') {
            let line_end = find_char(&chars, index + 2, '\n').unwrap_or(chars.len());
            let inner: String = chars[index + 2..line_end].iter().collect();
            push_entity(&mut out, &mut entities, &inner, "blockquote", None);
            if line_end < chars.len() {
                out.push('\n');
                index = line_end + 1;
            } else {
                index = line_end;
            }
            continue;
        }
        if chars[index] == '`'
            && chars.get(index + 1) == Some(&'`')
            && chars.get(index + 2) == Some(&'`')
        {
            if let Some(end) = find_triple(&chars, index + 3, '`') {
                let raw_inner: String = chars[index + 3..end].iter().collect();
                let trimmed = raw_inner.trim_matches('\n');
                push_entity(&mut out, &mut entities, trimmed, "pre", None);
                index = end + 3;
                continue;
            }
        }
        if let Some((kind, delim)) = match (chars[index], chars.get(index + 1).copied()) {
            ('*', Some('*')) => Some(("bold", '*')),
            ('_', Some('_')) => Some(("italic", '_')),
            ('+', Some('+')) => Some(("underline", '+')),
            ('~', Some('~')) => Some(("strike", '~')),
            ('|', Some('|')) => Some(("spoiler", '|')),
            _ => None,
        } {
            if let Some(end) = find_pair(&chars, index + 2, delim, delim) {
                let inner: String = chars[index + 2..end].iter().collect();
                push_entity(&mut out, &mut entities, &inner, kind, None);
                index = end + 2;
                continue;
            }
        }
        if chars[index] == '`' {
            if let Some(end) = find_char(&chars, index + 1, '`') {
                let inner: String = chars[index + 1..end].iter().collect();
                push_entity(&mut out, &mut entities, &inner, "code", None);
                index = end + 1;
                continue;
            }
        }
        if chars[index] == '[' {
            if let Some((mid, close)) = find_link(&chars, index + 1) {
                let label: String = chars[index + 1..mid].iter().collect();
                let url: String = chars[mid + 2..close].iter().collect();
                if !url.is_empty() {
                    push_entity(&mut out, &mut entities, &label, "text_url", Some(url));
                    index = close + 1;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    add_auto_entities(&out, &mut entities);
    entities.sort_by_key(|entity| entity.offset);
    (out, entities)
}

fn find_triple(chars: &[char], from: usize, needle: char) -> Option<usize> {
    let mut index = from;
    while index + 2 < chars.len() {
        if chars[index] == needle && chars[index + 1] == needle && chars[index + 2] == needle {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn push_entity(
    out: &mut String,
    entities: &mut Vec<MessageEntity>,
    text: &str,
    kind: &str,
    url: Option<String>,
) {
    let offset = out.encode_utf16().count() as u32;
    let length = text.encode_utf16().count() as u32;
    out.push_str(text);
    if length > 0 {
        entities.push(MessageEntity {
            kind: kind.to_string(),
            offset,
            length,
            url,
            document_id: None,
        });
    }
}

fn find_pair(chars: &[char], from: usize, first: char, second: char) -> Option<usize> {
    let mut index = from;
    while index + 1 < chars.len() {
        if chars[index] == first && chars[index + 1] == second {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn find_char(chars: &[char], from: usize, needle: char) -> Option<usize> {
    chars
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, ch)| **ch == needle)
        .map(|(index, _)| index)
}

fn find_link(chars: &[char], from: usize) -> Option<(usize, usize)> {
    let mut index = from;
    while index + 1 < chars.len() {
        if chars[index] == ']' && chars[index + 1] == '(' {
            let close = find_char(chars, index + 2, ')')?;
            return Some((index, close));
        }
        index += 1;
    }
    None
}

fn add_auto_entities(out: &str, entities: &mut Vec<MessageEntity>) {
    let mut byte_start = 0;
    let mut utf16_start = 0_u32;
    let mut cursor_utf16 = 0_u32;
    for (index, ch) in out.char_indices() {
        if ch.is_whitespace() {
            if index > byte_start {
                consider_token(&out[byte_start..index], utf16_start, entities);
            }
            byte_start = index + ch.len_utf8();
            utf16_start = cursor_utf16 + ch.len_utf16() as u32;
        }
        cursor_utf16 += ch.len_utf16() as u32;
    }
    if byte_start < out.len() {
        consider_token(&out[byte_start..], utf16_start, entities);
    }
}

fn consider_token(token: &str, start: u32, entities: &mut Vec<MessageEntity>) {
    let length = token.encode_utf16().count() as u32;
    if length == 0 || overlaps(entities, start, length) {
        return;
    }
    let kind = if token.starts_with('@') && token.len() > 1 {
        Some("mention")
    } else if token.starts_with('#') && token.len() > 1 {
        Some("hashtag")
    } else if token.starts_with('/') && token.len() > 1 {
        Some("bot_command")
    } else if token.starts_with("http://") || token.starts_with("https://") {
        Some("url")
    } else {
        None
    };
    if let Some(kind) = kind {
        entities.push(MessageEntity {
            kind: kind.to_string(),
            offset: start,
            length,
            url: None,
            document_id: None,
        });
    }
}

fn overlaps(entities: &[MessageEntity], start: u32, length: u32) -> bool {
    let end = start + length;
    entities.iter().any(|entity| {
        let entity_end = entity.offset + entity.length;
        start < entity_end && end > entity.offset
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_crlf_and_extracts_markdown_and_tokens() {
        let prepared = prepare_outgoing_text(
            "**bold** and `code` [docs](https://example.com) @ada #tag /cmd\r\nnext",
        )
        .unwrap();
        assert_eq!(prepared.text, "bold and code docs @ada #tag /cmd\nnext");
        assert!(prepared
            .entities
            .iter()
            .any(|entity| entity.kind == "bold" && entity.length == 4));
        assert!(prepared
            .entities
            .iter()
            .any(|entity| entity.kind == "code" && entity.length == 4));
        let link = prepared
            .entities
            .iter()
            .find(|entity| entity.kind == "text_url")
            .unwrap();
        assert_eq!(link.url.as_deref(), Some("https://example.com"));
        assert_eq!(link.length, 4);
        assert!(prepared
            .entities
            .iter()
            .any(|entity| entity.kind == "mention"));
        assert!(prepared
            .entities
            .iter()
            .any(|entity| entity.kind == "hashtag"));
        assert!(prepared
            .entities
            .iter()
            .any(|entity| entity.kind == "bot_command"));
        let plain_url = prepare_outgoing_text("visit https://example.com").unwrap();
        assert!(plain_url.entities.iter().any(|entity| entity.kind == "url"));

        let rich =
            prepare_outgoing_text("> quoted line\n__it__ ++un++ ~~st~~ ||hid|| ```fn main(){}```")
                .unwrap();
        assert_eq!(rich.text, "quoted line\nit un st hid fn main(){}");
        for expected in [
            "blockquote",
            "italic",
            "underline",
            "strike",
            "spoiler",
            "pre",
        ] {
            assert!(
                rich.entities.iter().any(|e| e.kind == expected),
                "missing entity kind {expected}"
            );
        }
    }

    #[test]
    fn rejects_empty_unsafe_and_overlong_text() {
        assert_eq!(prepare_outgoing_text("   "), Err(MessageKey::ComposerEmpty));
        assert_eq!(
            prepare_outgoing_text("bad\0text"),
            Err(MessageKey::ComposerUnsafeText)
        );
        assert_eq!(
            prepare_outgoing_text("bad\u{0007}text"),
            Err(MessageKey::ComposerUnsafeText)
        );
        let overlong = "a".repeat(MAX_MESSAGE_UTF16 + 1);
        assert_eq!(
            prepare_outgoing_text(&overlong),
            Err(MessageKey::ComposerTooLong)
        );
        let max = "a".repeat(MAX_MESSAGE_UTF16);
        assert_eq!(
            prepare_outgoing_text(&max).unwrap().text.len(),
            MAX_MESSAGE_UTF16
        );
    }

    #[test]
    fn emoji_length_counts_utf16_units() {
        let prepared = prepare_outgoing_text("😀 @ada").unwrap();
        let mention = prepared
            .entities
            .iter()
            .find(|entity| entity.kind == "mention")
            .unwrap();
        assert_eq!(mention.offset, 3);
        assert_eq!(mention.length, 4);
    }
}
