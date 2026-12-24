//! Rich message formatting toolbar helpers and scheduled message state (TD-411).

use std::collections::BTreeMap;

use tgx_core::model::{Message, MessageId, PeerId};

/// Supported rich-text formatting actions in the composer toolbar and shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatStyle {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Pre,
    Spoiler,
    Quote,
    Link,
}

impl FormatStyle {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Bold => "B",
            Self::Italic => "I",
            Self::Underline => "U",
            Self::Strike => "S",
            Self::Code => "</>",
            Self::Pre => "{ }",
            Self::Spoiler => "||",
            Self::Quote => ">",
            Self::Link => "Link",
        }
    }

    pub const ALL: [FormatStyle; 9] = [
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strike,
        Self::Code,
        Self::Pre,
        Self::Spoiler,
        Self::Quote,
        Self::Link,
    ];
}

/// Apply a formatting style to the composer text.
///
/// If the buffer is empty, inserts a placeholder template. Otherwise wraps the
/// trailing word/line cleanly so keyboard-only and button-driven formatting
/// both produce valid Telegram entities at send time.
pub fn apply_format_to_text(text: &str, style: FormatStyle) -> String {
    let trimmed_end = text.trim_end_matches(' ');
    if trimmed_end.is_empty() {
        return match style {
            FormatStyle::Bold => "**bold**".to_string(),
            FormatStyle::Italic => "__italic__".to_string(),
            FormatStyle::Underline => "++underline++".to_string(),
            FormatStyle::Strike => "~~strike~~".to_string(),
            FormatStyle::Code => "`code`".to_string(),
            FormatStyle::Pre => "```\ncode\n```".to_string(),
            FormatStyle::Spoiler => "||spoiler||".to_string(),
            FormatStyle::Quote => "> quote".to_string(),
            FormatStyle::Link => "[text](https://example.com)".to_string(),
        };
    }

    if style == FormatStyle::Quote {
        let mut lines: Vec<String> = text
            .lines()
            .map(|line| {
                if line.starts_with("> ") {
                    line.to_string()
                } else {
                    format!("> {line}")
                }
            })
            .collect();
        if lines.is_empty() {
            lines.push("> quote".to_string());
        }
        return lines.join("\n");
    }

    let (prefix, target) = match trimmed_end.rfind(char::is_whitespace) {
        Some(idx) => (&trimmed_end[..=idx], &trimmed_end[idx + 1..]),
        None => ("", trimmed_end),
    };
    let wrapped = match style {
        FormatStyle::Bold => format!("**{target}**"),
        FormatStyle::Italic => format!("__{target}__"),
        FormatStyle::Underline => format!("++{target}++"),
        FormatStyle::Strike => format!("~~{target}~~"),
        FormatStyle::Code => format!("`{target}`"),
        FormatStyle::Pre => format!("```\n{target}\n```"),
        FormatStyle::Spoiler => format!("||{target}||"),
        FormatStyle::Link => format!("[{target}](https://example.com)"),
        FormatStyle::Quote => format!("> {target}"),
    };
    format!("{prefix}{wrapped}")
}

/// Quick schedule presets offered in the schedule picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePreset {
    In15Minutes,
    In1Hour,
    TomorrowMorning,
    CustomTimestamp(i64),
}

/// Compute a future Unix timestamp (seconds) from `now_unix` for `preset`.
pub fn compute_schedule_timestamp(now_unix: i64, preset: SchedulePreset) -> i64 {
    match preset {
        SchedulePreset::In15Minutes => now_unix.saturating_add(15 * 60),
        SchedulePreset::In1Hour => now_unix.saturating_add(60 * 60),
        SchedulePreset::TomorrowMorning => {
            let day = 86_400;
            let start_of_today = now_unix.div_euclid(day) * day;
            start_of_today + day + 9 * 3600
        }
        SchedulePreset::CustomTimestamp(ts) => ts.max(now_unix.saturating_add(60)),
    }
}

/// Format a scheduled Unix timestamp (UTC) as a compact human label.
pub fn format_schedule_label(ts: i64) -> String {
    let secs_in_day = ts.rem_euclid(86_400);
    let hour = secs_in_day / 3600;
    let minute = (secs_in_day % 3600) / 60;
    let days_since_epoch = ts.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days_since_epoch);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// Headless UI state for the formatting toolbar, schedule picker, and
/// per-chat scheduled message queue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduledState {
    pub toolbar_open: bool,
    pub picker_open: bool,
    pub panel_open: bool,
    pub custom_minutes_input: String,
    pub by_peer: BTreeMap<PeerId, Vec<Message>>,
}

impl ScheduledState {
    pub fn set_for_peer(&mut self, peer_id: PeerId, mut messages: Vec<Message>) {
        messages.sort_by_key(|m| m.date);
        self.by_peer.insert(peer_id, messages);
    }

    pub fn upsert_for_peer(&mut self, peer_id: PeerId, incoming: Vec<Message>) {
        let list = self.by_peer.entry(peer_id).or_default();
        for msg in incoming {
            if let Some(slot) = list.iter_mut().find(|existing| existing.id == msg.id) {
                *slot = msg;
            } else {
                list.push(msg);
            }
        }
        list.sort_by_key(|m| m.date);
    }

    pub fn remove_ids(&mut self, peer_id: PeerId, ids: &[MessageId]) {
        if let Some(list) = self.by_peer.get_mut(&peer_id) {
            list.retain(|msg| !ids.contains(&msg.id));
        }
    }

    pub fn messages(&self, peer_id: PeerId) -> &[Message] {
        self.by_peer.get(&peer_id).map(Vec::as_slice).unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_formatting_to_empty_and_trailing_word() {
        assert_eq!(apply_format_to_text("", FormatStyle::Bold), "**bold**");
        assert_eq!(
            apply_format_to_text("hello world", FormatStyle::Spoiler),
            "hello ||world||"
        );
        assert_eq!(
            apply_format_to_text("line one\nline two", FormatStyle::Quote),
            "> line one\n> line two"
        );
    }

    #[test]
    fn computes_and_formats_schedule_timestamps() {
        let base = 1_700_000_000;
        assert_eq!(
            compute_schedule_timestamp(base, SchedulePreset::In15Minutes),
            base + 900
        );
        assert_eq!(
            compute_schedule_timestamp(base, SchedulePreset::In1Hour),
            base + 3600
        );
        let tomorrow = compute_schedule_timestamp(base, SchedulePreset::TomorrowMorning);
        assert!(tomorrow > base);
        assert_eq!(format_schedule_label(0), "1970-01-01 00:00 UTC");
    }

    #[test]
    fn scheduled_state_upserts_sorts_and_removes() {
        let peer = PeerId(7);
        let mut state = ScheduledState::default();
        let make = |id: i32, date: i64| Message {
            id: MessageId(id),
            peer_id: peer,
            sender_id: None,
            date,
            edit_date: None,
            text: format!("msg {id}"),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: tgx_core::model::SendState::Pending,
            local_id: None,
        };
        state.upsert_for_peer(peer, vec![make(2, 200), make(1, 100)]);
        assert_eq!(state.messages(peer)[0].id, MessageId(1));
        assert_eq!(state.messages(peer)[1].id, MessageId(2));
        state.remove_ids(peer, &[MessageId(1)]);
        assert_eq!(state.messages(peer).len(), 1);
        assert_eq!(state.messages(peer)[0].id, MessageId(2));
    }
}
