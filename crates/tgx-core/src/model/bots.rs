//! Protocol-independent models for bot commands, inline bot queries, and bot
//! keyboards / reply markups (TD-410).

use serde::{Deserialize, Serialize};

/// A single slash command advertised by a Telegram bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCommand {
    pub command: String,
    pub description: String,
}

/// One candidate returned by `messages.getInlineBotResults`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineBotResult {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_text: Option<String>,
}

/// Collection of inline bot results for a specific `@bot query` lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineBotResults {
    pub query_id: i64,
    pub bot_username: String,
    pub query: String,
    pub results: Vec<InlineBotResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch_pm_text: Option<String>,
}

/// Server response returned when a user presses an inline callback button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCallbackAnswer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub alert: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Interactive button inside an inline keyboard or reply keyboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyboardButton {
    Text {
        text: String,
    },
    Callback {
        text: String,
        data: Vec<u8>,
    },
    Url {
        text: String,
        url: String,
    },
    SwitchInline {
        text: String,
        query: String,
        same_peer: bool,
    },
}

impl KeyboardButton {
    pub fn label(&self) -> &str {
        match self {
            Self::Text { text }
            | Self::Callback { text, .. }
            | Self::Url { text, .. }
            | Self::SwitchInline { text, .. } => text,
        }
    }
}

/// Reply markup attached to a Telegram message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplyMarkup {
    Inline {
        rows: Vec<Vec<KeyboardButton>>,
    },
    Keyboard {
        rows: Vec<Vec<KeyboardButton>>,
        resize: bool,
        single_use: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
    Hide,
    ForceReply {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
}
