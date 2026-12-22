//! Headless UI state for inline bots, bot keyboards, and bot slash commands (TD-410).

use std::collections::{BTreeMap, BTreeSet};

use tgx_core::api::Event;
use tgx_core::model::{
    BotCallbackAnswer, BotCommand, InlineBotResults, KeyboardButton, MessageId, PeerId, ReplyMarkup,
};

/// Active bot UI state shared across the desktop shell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BotUiState {
    pub commands_by_peer: BTreeMap<PeerId, Vec<BotCommand>>,
    pub markups: BTreeMap<(PeerId, MessageId), ReplyMarkup>,
    pub latest_reply_keyboard: BTreeMap<PeerId, Vec<Vec<KeyboardButton>>>,
    pub reply_keyboard_hidden: BTreeSet<PeerId>,
    pub inline_results: Option<InlineBotResults>,
    pub last_inline_query: Option<(PeerId, String, String)>,
    pub callback_alert: Option<String>,
}

impl BotUiState {
    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::BotCommandsLoaded {
                peer_id, commands, ..
            } => {
                self.commands_by_peer.insert(*peer_id, commands.clone());
            }
            Event::InlineBotResultsLoaded { results, .. } => {
                self.inline_results = Some(results.clone());
            }
            Event::BotCallbackAnswered { answer, .. } => {
                self.apply_callback_answer(answer);
            }
            Event::MessageMarkupUpdated {
                peer_id,
                message_id,
                markup,
            } => {
                self.set_markup(*peer_id, *message_id, markup.clone());
            }
            _ => {}
        }
    }

    pub fn set_markup(&mut self, peer_id: PeerId, message_id: MessageId, markup: ReplyMarkup) {
        match &markup {
            ReplyMarkup::Keyboard { rows, .. } => {
                self.reply_keyboard_hidden.remove(&peer_id);
                self.latest_reply_keyboard.insert(peer_id, rows.clone());
            }
            ReplyMarkup::Hide => {
                self.latest_reply_keyboard.remove(&peer_id);
                self.reply_keyboard_hidden.insert(peer_id);
            }
            ReplyMarkup::Inline { .. } | ReplyMarkup::ForceReply { .. } => {}
        }
        self.markups.insert((peer_id, message_id), markup);
    }

    pub fn apply_callback_answer(&mut self, answer: &BotCallbackAnswer) {
        if let Some(msg) = &answer.message {
            if !msg.is_empty() {
                self.callback_alert = Some(msg.clone());
            }
        } else if let Some(url) = &answer.url {
            if !url.is_empty() {
                self.callback_alert = Some(format!("Open link: {url}"));
            }
        }
    }

    pub fn inline_markup(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Option<&[Vec<KeyboardButton>]> {
        match self.markups.get(&(peer_id, message_id)) {
            Some(ReplyMarkup::Inline { rows }) if !rows.is_empty() => Some(rows.as_slice()),
            _ => None,
        }
    }

    pub fn reply_keyboard(&self, peer_id: PeerId) -> Option<&[Vec<KeyboardButton>]> {
        if self.reply_keyboard_hidden.contains(&peer_id) {
            return None;
        }
        self.latest_reply_keyboard
            .get(&peer_id)
            .filter(|rows| !rows.is_empty())
            .map(Vec::as_slice)
    }

    pub fn filtered_commands(&self, peer_id: PeerId, composer_text: &str) -> Vec<&BotCommand> {
        let Some(prefix) = detect_command_prefix(composer_text) else {
            return Vec::new();
        };
        let Some(commands) = self.commands_by_peer.get(&peer_id) else {
            return Vec::new();
        };
        commands
            .iter()
            .filter(|cmd| {
                cmd.command
                    .to_lowercase()
                    .starts_with(&prefix.to_lowercase())
            })
            .take(8)
            .collect()
    }

    pub fn clear_inline_results(&mut self) {
        self.inline_results = None;
        self.last_inline_query = None;
    }
}

/// If the composer starts with `/cmd` (no spaces yet), return the prefix after `/`.
pub fn detect_command_prefix(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// If the composer starts with `@botusername query`, return `(bot_username, query)`.
pub fn detect_inline_query(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('@')?;
    let space_idx = rest.find(' ')?;
    let bot = &rest[..space_idx];
    if bot.len() < 3 || !bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let query = rest[space_idx + 1..].to_string();
    Some((bot.to_string(), query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_slash_commands_and_inline_bot_queries() {
        assert_eq!(detect_command_prefix("/he"), Some("he"));
        assert_eq!(detect_command_prefix("/"), Some(""));
        assert_eq!(detect_command_prefix("/help arg"), None);
        assert_eq!(detect_command_prefix("hello"), None);

        assert_eq!(
            detect_inline_query("@gif cats"),
            Some(("gif".to_string(), "cats".to_string()))
        );
        assert_eq!(
            detect_inline_query("@pic "),
            Some(("pic".to_string(), String::new()))
        );
        assert_eq!(detect_inline_query("@ab hi"), None);
        assert_eq!(detect_inline_query("@gif"), None);
    }

    #[test]
    fn filters_commands_and_tracks_inline_and_reply_keyboards() {
        let mut bots = BotUiState::default();
        let peer = PeerId(10);
        bots.apply_event(&Event::BotCommandsLoaded {
            request_id: tgx_core::api::RequestId(1),
            peer_id: peer,
            commands: vec![
                BotCommand {
                    command: "start".into(),
                    description: "Start bot".into(),
                },
                BotCommand {
                    command: "help".into(),
                    description: "Show help".into(),
                },
            ],
        });
        assert_eq!(bots.filtered_commands(peer, "/he").len(), 1);
        assert_eq!(bots.filtered_commands(peer, "/he")[0].command, "help");

        bots.set_markup(
            peer,
            MessageId(5),
            ReplyMarkup::Inline {
                rows: vec![vec![KeyboardButton::Callback {
                    text: "Click".into(),
                    data: b"cb".to_vec(),
                }]],
            },
        );
        assert!(bots.inline_markup(peer, MessageId(5)).is_some());

        bots.set_markup(
            peer,
            MessageId(6),
            ReplyMarkup::Keyboard {
                rows: vec![vec![KeyboardButton::Text { text: "Yes".into() }]],
                resize: true,
                single_use: false,
                placeholder: None,
            },
        );
        assert!(bots.reply_keyboard(peer).is_some());

        bots.set_markup(peer, MessageId(7), ReplyMarkup::Hide);
        assert!(bots.reply_keyboard(peer).is_none());
    }
}
