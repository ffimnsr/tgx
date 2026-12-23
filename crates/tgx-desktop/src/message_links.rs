//! Activation of clickable message entities: web/Telegram links, `@mentions`,
//! bot `/commands`, and `#hashtags`.

use std::time::Instant;

use tgx_core::model::{MessageId, PeerId};

use crate::deep_links::{parse_deep_link, DeepLinkAction};
use crate::i18n::MessageKey;
use crate::main_state::MainFocus;
use crate::message_list::LinkTarget;
use crate::search::SearchScope;
use crate::App;

/// Result of activating a clickable message entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkOpenOutcome {
    /// Handled locally (for example a bot command was inserted).
    Handled,
    /// A safe external URL is waiting for user confirmation.
    ExternalConfirmation,
    /// Open a chat, optionally jumping to a specific message.
    OpenChat {
        peer_id: PeerId,
        message_id: Option<MessageId>,
    },
    /// The target could not be routed; callers show an actionable notice.
    Unsupported(MessageKey),
}

impl App {
    /// Activate a clickable entity from a message bubble.
    pub fn activate_link_target(&mut self, target: &LinkTarget, now: Instant) -> LinkOpenOutcome {
        match target {
            LinkTarget::Url(url) => self.activate_url_link(url),
            LinkTarget::Mention(mention) => self.activate_mention(mention),
            LinkTarget::Command(command) => self.activate_command(command, now),
            LinkTarget::Hashtag(hashtag) => self.activate_hashtag(hashtag, now),
        }
    }

    fn activate_url_link(&mut self, url: &str) -> LinkOpenOutcome {
        match parse_deep_link(url) {
            DeepLinkAction::ExternalUrl { url, .. } => {
                self.pending_external_link = Some(url);
                self.deep_link_notice = None;
                LinkOpenOutcome::ExternalConfirmation
            }
            DeepLinkAction::OpenChat { username, peer_id } => {
                self.activate_internal_target(username.as_deref(), peer_id, None)
            }
            DeepLinkAction::OpenMessage {
                username,
                peer_id,
                message_id,
            } => self.activate_internal_target(username.as_deref(), peer_id, Some(message_id)),
            DeepLinkAction::Join { .. } | DeepLinkAction::Unsupported { .. } => {
                self.deep_link_notice = Some(MessageKey::SettingsDeepLinkUnsupported);
                LinkOpenOutcome::Unsupported(MessageKey::SettingsDeepLinkUnsupported)
            }
        }
    }

    fn activate_internal_target(
        &mut self,
        username: Option<&str>,
        peer_id: Option<PeerId>,
        message_id: Option<MessageId>,
    ) -> LinkOpenOutcome {
        match self.resolve_deep_link_peer(username, peer_id) {
            Some(peer_id) => {
                self.deep_link_notice = None;
                LinkOpenOutcome::OpenChat {
                    peer_id,
                    message_id,
                }
            }
            None => LinkOpenOutcome::Unsupported(MessageKey::MainChatNotFound),
        }
    }

    fn activate_mention(&mut self, mention: &str) -> LinkOpenOutcome {
        let username = mention.trim().trim_start_matches('@');
        if username.is_empty() {
            return LinkOpenOutcome::Unsupported(MessageKey::MainChatNotFound);
        }
        self.activate_internal_target(Some(username), None, None)
    }

    fn activate_command(&mut self, raw: &str, now: Instant) -> LinkOpenOutcome {
        let command = raw.trim();
        if command.is_empty()
            || command
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return LinkOpenOutcome::Unsupported(MessageKey::ComposerUnsafeText);
        }
        let command = if command.starts_with('/') {
            command.to_string()
        } else {
            format!("/{command}")
        };
        self.main.composer.set_text(format!("{command} "), now);
        self.main.focus = MainFocus::Composer;
        self.main.refresh_autocomplete();
        LinkOpenOutcome::Handled
    }

    fn activate_hashtag(&mut self, raw: &str, now: Instant) -> LinkOpenOutcome {
        let tag = raw.trim();
        if tag.is_empty() {
            return LinkOpenOutcome::Unsupported(MessageKey::MainSearchNoResults);
        }
        if let Some(peer_id) = self.main.chat_pane.peer_id {
            self.main.header.search_open = true;
            let _ = self.set_message_search_scope(SearchScope::InChat(peer_id), now);
        }
        let _ = self.set_message_search_query(tag.to_string(), now);
        LinkOpenOutcome::Handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tgx_core::model::{Dialog, FolderId, Peer, PeerKind};

    fn app() -> App {
        let dir = TempDir::new().unwrap();
        App::new_booting(dir.path().join("config.toml"))
    }

    fn add_peer(app: &mut App, id: i64, username: &str) {
        app.main.chat_list.apply_dialogs(
            vec![Dialog {
                peer_id: PeerId(id),
                folder_id: Some(FolderId(0)),
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 1,
            }],
            vec![Peer {
                id: PeerId(id),
                kind: PeerKind::User,
                username: Some(username.to_string()),
                display_name: username.to_string(),
                phone: None,
                avatar_ref: None,
            }],
        );
    }

    #[test]
    fn activates_commands_mentions_external_links_and_hashtags() {
        let mut app = app();
        let now = Instant::now();
        app.main.open_chat(PeerId(10));
        let outcome = app.activate_link_target(&LinkTarget::Command("/help".into()), now);
        assert_eq!(outcome, LinkOpenOutcome::Handled);
        assert_eq!(app.main.composer.text, "/help ");

        add_peer(&mut app, 20, "alice");
        let outcome = app.activate_link_target(&LinkTarget::Mention("@alice".into()), now);
        assert_eq!(
            outcome,
            LinkOpenOutcome::OpenChat {
                peer_id: PeerId(20),
                message_id: None
            }
        );

        let outcome =
            app.activate_link_target(&LinkTarget::Url("https://t.me/alice/42".into()), now);
        assert_eq!(
            outcome,
            LinkOpenOutcome::OpenChat {
                peer_id: PeerId(20),
                message_id: Some(MessageId(42))
            }
        );

        let outcome =
            app.activate_link_target(&LinkTarget::Url("https://example.com/docs".into()), now);
        assert_eq!(outcome, LinkOpenOutcome::ExternalConfirmation);
        assert_eq!(
            app.pending_external_link.as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(
            app.confirm_external_link().as_deref(),
            Some("https://example.com/docs")
        );

        let outcome = app.activate_link_target(&LinkTarget::Url("javascript:alert(1)".into()), now);
        assert_eq!(
            outcome,
            LinkOpenOutcome::Unsupported(MessageKey::SettingsDeepLinkUnsupported)
        );

        let outcome = app.activate_link_target(&LinkTarget::Hashtag("#rust".into()), now);
        assert_eq!(outcome, LinkOpenOutcome::Handled);
        assert!(app.main.header.search_open);
        assert_eq!(app.main.message_search.query, "#rust");
    }
}
