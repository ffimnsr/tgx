//! Safe `tg://` and `t.me` deep-link parsing and routing helpers.

use tgx_core::model::{MessageId, PeerId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkAction {
    OpenChat {
        username: Option<String>,
        peer_id: Option<PeerId>,
    },
    OpenMessage {
        username: Option<String>,
        peer_id: Option<PeerId>,
        message_id: MessageId,
    },
    Join {
        invite: String,
    },
    ExternalUrl {
        url: String,
        requires_confirmation: bool,
    },
    Unsupported {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepLinkRouteOutcome {
    pub action: DeepLinkAction,
    pub navigated: bool,
    pub requires_confirmation: bool,
}

/// Parse a Telegram deep link or a safe external HTTPS URL. Unsafe schemes,
/// control characters, path traversal, and malformed links never navigate.
pub fn parse_deep_link(input: &str) -> DeepLinkAction {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        || trimmed.contains("..")
        || trimmed.len() > 2048
    {
        return DeepLinkAction::Unsupported {
            reason: "empty, whitespace, control character, or traversal".into(),
        };
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("tg://") {
        return parse_tg_scheme(trimmed);
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = trimmed
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or("");
        let host = rest.split('/').next().unwrap_or("");
        if is_telegram_host(host) {
            return parse_web_link(rest);
        }
        return DeepLinkAction::ExternalUrl {
            url: trimmed.to_string(),
            requires_confirmation: true,
        };
    }
    let host = lower.split('/').next().unwrap_or("");
    if is_telegram_host(host) {
        return parse_web_link(trimmed);
    }
    DeepLinkAction::Unsupported {
        reason: "unsupported or unsafe URL scheme".into(),
    }
}

fn is_telegram_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "t.me"
            | "www.t.me"
            | "telegram.me"
            | "www.telegram.me"
            | "telegram.dog"
            | "www.telegram.dog"
    )
}

fn parse_tg_scheme(input: &str) -> DeepLinkAction {
    let body = &input[5..];
    let (path, query) = body.split_once('?').unwrap_or((body, ""));
    let path = path.trim_matches('/');
    match path.to_ascii_lowercase().as_str() {
        "resolve" => {
            let params = parse_query(query);
            let username = params
                .iter()
                .find(|(key, _)| key == "domain")
                .map(|(_, value)| value.trim_start_matches('@').to_string())
                .filter(|value| valid_username(value));
            let message_id = params
                .iter()
                .find(|(key, _)| matches!(key.as_str(), "post" | "message_id" | "message"))
                .and_then(|(_, value)| value.parse::<i32>().ok())
                .filter(|id| *id > 0)
                .map(MessageId);
            match username {
                Some(username) => match message_id {
                    Some(message_id) => DeepLinkAction::OpenMessage {
                        username: Some(username),
                        peer_id: None,
                        message_id,
                    },
                    None => DeepLinkAction::OpenChat {
                        username: Some(username),
                        peer_id: None,
                    },
                },
                None => DeepLinkAction::Unsupported {
                    reason: "resolve link requires a valid domain".into(),
                },
            }
        }
        "openmessage" => {
            let params = parse_query(query);
            let peer_id = params
                .iter()
                .find(|(key, _)| key == "user_id" || key == "chat_id")
                .and_then(|(_, value)| value.parse::<i64>().ok())
                .filter(|id| *id > 0)
                .map(PeerId);
            let message_id = params
                .iter()
                .find(|(key, _)| key == "message_id" || key == "post")
                .and_then(|(_, value)| value.parse::<i32>().ok())
                .filter(|id| *id > 0)
                .map(MessageId);
            match (peer_id, message_id) {
                (Some(peer_id), Some(message_id)) => DeepLinkAction::OpenMessage {
                    username: None,
                    peer_id: Some(peer_id),
                    message_id,
                },
                _ => DeepLinkAction::Unsupported {
                    reason: "openmessage link requires positive user/chat and message ids".into(),
                },
            }
        }
        "join" => {
            let params = parse_query(query);
            let invite = params
                .iter()
                .find(|(key, _)| key == "invite")
                .map(|(_, value)| value.clone())
                .filter(|value| valid_invite(value));
            match invite {
                Some(invite) => DeepLinkAction::Join { invite },
                None => DeepLinkAction::Unsupported {
                    reason: "join link requires a valid invite hash".into(),
                },
            }
        }
        "msg" | "message" => DeepLinkAction::Unsupported {
            reason: "tg://msg links are not supported; use an openmessage link".into(),
        },
        _ => DeepLinkAction::Unsupported {
            reason: "unsupported tg:// route".into(),
        },
    }
}

fn parse_web_link(rest: &str) -> DeepLinkAction {
    let (without_scheme, query) = rest.split_once('?').unwrap_or((rest, ""));
    let without_scheme = without_scheme
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(without_scheme);
    let path = without_scheme.trim_matches('/');
    let parts: Vec<&str> = path.split('/').collect();
    if parts.is_empty() || parts[0].is_empty() {
        return DeepLinkAction::Unsupported {
            reason: "empty t.me path".into(),
        };
    }
    if is_telegram_host(parts[0]) {
        if parts.len() < 2 || parts[1].is_empty() {
            return DeepLinkAction::Unsupported {
                reason: "empty t.me path".into(),
            };
        }
        return parse_web_link(&with_query(parts[1..].join("/"), query));
    }
    if parts[0] == "s" && parts.len() >= 2 {
        return parse_web_link(&with_query(parts[1..].join("/"), query));
    }
    let query_message_id = query_message_id(query);
    match parts.as_slice() {
        [username] if valid_username(username) => match query_message_id {
            Some(message_id) => DeepLinkAction::OpenMessage {
                username: Some((*username).to_string()),
                peer_id: None,
                message_id,
            },
            None => DeepLinkAction::OpenChat {
                username: Some((*username).to_string()),
                peer_id: None,
            },
        },
        [username, message] if valid_username(username) => {
            match message.parse::<i32>().ok().filter(|id| *id > 0) {
                Some(message_id) => DeepLinkAction::OpenMessage {
                    username: Some((*username).to_string()),
                    peer_id: None,
                    message_id: MessageId(message_id),
                },
                None => DeepLinkAction::Unsupported {
                    reason: "message id must be a positive integer".into(),
                },
            }
        }
        ["c", channel, message] => {
            let peer = channel.parse::<i64>().ok().filter(|id| *id > 0);
            let message = message.parse::<i32>().ok().filter(|id| *id > 0);
            match (peer, message) {
                (Some(peer), Some(message)) => DeepLinkAction::OpenMessage {
                    username: None,
                    peer_id: Some(PeerId(peer)),
                    message_id: MessageId(message),
                },
                _ => DeepLinkAction::Unsupported {
                    reason: "private link requires positive channel and message ids".into(),
                },
            }
        }
        ["joinchat", invite] if valid_invite(invite) => DeepLinkAction::Join {
            invite: (*invite).to_string(),
        },
        [invite] if invite.strip_prefix('+').is_some_and(valid_invite) => DeepLinkAction::Join {
            invite: invite.trim_start_matches('+').to_string(),
        },
        _ => DeepLinkAction::Unsupported {
            reason: "unsupported t.me path".into(),
        },
    }
}

fn with_query(path: String, query: &str) -> String {
    if query.is_empty() {
        path
    } else {
        format!("{path}?{query}")
    }
}

fn query_message_id(query: &str) -> Option<MessageId> {
    parse_query(query)
        .into_iter()
        .find(|(key, _)| matches!(key.as_str(), "post" | "message_id" | "message"))
        .and_then(|(_, value)| value.parse::<i32>().ok())
        .filter(|id| *id > 0)
        .map(MessageId)
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            Some((key.to_ascii_lowercase(), percent_decode(value)?))
        })
        .collect()
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            let byte = u8::from_str_radix(hex, 16).ok()?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn valid_username(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn valid_invite(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_covers_resolve_openmessage_join_web_unsupported_and_external() {
        assert_eq!(
            parse_deep_link("tg://resolve?domain=alice"),
            DeepLinkAction::OpenChat {
                username: Some("alice".into()),
                peer_id: None
            }
        );
        assert_eq!(
            parse_deep_link("tg://openmessage?user_id=42&message_id=7"),
            DeepLinkAction::OpenMessage {
                username: None,
                peer_id: Some(PeerId(42)),
                message_id: MessageId(7)
            }
        );
        assert_eq!(
            parse_deep_link("tg://join?invite=abc_DEF-123"),
            DeepLinkAction::Join {
                invite: "abc_DEF-123".into()
            }
        );
        assert_eq!(
            parse_deep_link("https://t.me/alice/9"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(9)
            }
        );
        assert_eq!(
            parse_deep_link("https://t.me/alice/9?single"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(9)
            }
        );
        assert_eq!(
            parse_deep_link("https://t.me/alice?post=42"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(42)
            }
        );
        assert_eq!(
            parse_deep_link("tg://resolve?domain=alice&post=77"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(77)
            }
        );
        assert_eq!(
            parse_deep_link("https://t.me/c/12345/8"),
            DeepLinkAction::OpenMessage {
                username: None,
                peer_id: Some(PeerId(12345)),
                message_id: MessageId(8)
            }
        );
        // Telegram web domains and www variants normalize to the same routes.
        assert_eq!(
            parse_deep_link("https://www.t.me/alice/9"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(9)
            }
        );
        assert_eq!(
            parse_deep_link("telegram.me/alice?post=11"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(11)
            }
        );
        assert_eq!(
            parse_deep_link("www.telegram.dog/alice"),
            DeepLinkAction::OpenChat {
                username: Some("alice".into()),
                peer_id: None
            }
        );
        // Public preview links resolve to the channel message.
        assert_eq!(
            parse_deep_link("https://t.me/s/alice/7"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(7)
            }
        );
        // Plus invites are accepted without a slash after the plus.
        assert_eq!(
            parse_deep_link("https://t.me/+abc_DEF-123"),
            DeepLinkAction::Join {
                invite: "abc_DEF-123".into()
            }
        );
        assert_eq!(
            parse_deep_link("tg://resolve?domain=@alice&post=3"),
            DeepLinkAction::OpenMessage {
                username: Some("alice".into()),
                peer_id: None,
                message_id: MessageId(3)
            }
        );
        assert!(matches!(
            parse_deep_link("tg://unknown?x=1"),
            DeepLinkAction::Unsupported { .. }
        ));
        assert!(matches!(
            parse_deep_link("tg://resolve?domain=../../etc"),
            DeepLinkAction::Unsupported { .. }
        ));
        assert!(matches!(
            parse_deep_link("javascript:alert(1)"),
            DeepLinkAction::Unsupported { .. }
        ));
        assert!(matches!(
            parse_deep_link("file:///etc/passwd"),
            DeepLinkAction::Unsupported { .. }
        ));
        assert_eq!(
            parse_deep_link("https://example.com/path"),
            DeepLinkAction::ExternalUrl {
                url: "https://example.com/path".into(),
                requires_confirmation: true
            }
        );
    }
}
