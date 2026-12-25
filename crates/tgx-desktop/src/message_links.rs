//! Activation of clickable message entities: web/Telegram links, `@mentions`,
//! bot `/commands`, and `#hashtags`.

use std::time::Instant;

use tgx_core::api::Command;
use tgx_core::model::{Dialog, Message, MessageId, Peer, PeerId, PeerKind};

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
    /// Resolve an unknown username through the runtime before opening it.
    ResolveUsername { username: String },
    /// The target could not be routed; callers show an actionable notice.
    Unsupported(MessageKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLinkResolution {
    pub username: String,
    pub message_id: Option<MessageId>,
}

/// Build a shareable Telegram message link for channels and supergroups.
pub fn message_link_for(message: &Message, peer: Option<&Peer>) -> Option<String> {
    if message.id.0 <= 0 || message.service.is_some() {
        return None;
    }
    let peer = peer?;
    if !matches!(peer.kind, PeerKind::Channel | PeerKind::Supergroup) {
        return None;
    }
    if let Some(username) = peer
        .username
        .as_deref()
        .map(str::trim)
        .filter(|username| !username.is_empty())
    {
        return Some(format!("https://t.me/{username}/{}", message.id.0));
    }
    Some(format!("https://t.me/c/{}/{}", peer.id.0, message.id.0))
}

impl App {
    /// Shareable Telegram message link for a loaded message, when available.
    pub fn message_link(&self, message_id: MessageId) -> Option<String> {
        let message = self.main.chat_pane.message(message_id)?;
        let peer = self.main.chat_list.peer(message.peer_id);
        message_link_for(message, peer)
    }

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
        if let Some(peer_id) = self.resolve_deep_link_peer(username, peer_id) {
            self.ensure_chat_dialog(peer_id);
            self.deep_link_notice = None;
            return LinkOpenOutcome::OpenChat {
                peer_id,
                message_id,
            };
        }
        let username = username
            .map(|value| value.trim().trim_start_matches('@'))
            .filter(|value| valid_username(value));
        match username {
            Some(username) => {
                let username = username.to_string();
                self.pending_link_resolution = Some(PendingLinkResolution {
                    username: username.clone(),
                    message_id,
                });
                LinkOpenOutcome::ResolveUsername { username }
            }
            None => LinkOpenOutcome::Unsupported(MessageKey::MainChatNotFound),
        }
    }

    fn ensure_chat_dialog(&mut self, peer_id: PeerId) {
        if self.main.chat_list.dialog(peer_id).is_some() {
            return;
        }
        if let Some(peer) = self.main.chat_list.peer(peer_id).cloned() {
            self.ensure_chat_peer(peer);
        }
    }

    pub fn ensure_chat_peer(&mut self, peer: Peer) {
        let dialog = self
            .main
            .chat_list
            .dialog(peer.id)
            .cloned()
            .unwrap_or(Dialog {
                peer_id: peer.id,
                folder_id: None,
                pinned: false,
                unread_count: 0,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: None,
                last_message_date: None,
                mute_until: None,
                sort_key: 0,
            });
        self.main.chat_list.apply_dialogs(vec![dialog], vec![peer]);
    }

    pub async fn handle_peer_resolved(
        &mut self,
        username: &str,
        peer: Option<Peer>,
    ) -> Vec<Command> {
        let _ = self.handle_local_folder_peer_resolved(username, peer.as_ref());
        let normalized = username.trim().trim_start_matches('@');
        let Some(pending) = self.pending_link_resolution.clone() else {
            return Vec::new();
        };
        if !pending.username.eq_ignore_ascii_case(normalized) {
            return Vec::new();
        }
        self.pending_link_resolution = None;
        let Some(peer) = peer else {
            self.deep_link_notice = Some(MessageKey::MainChatNotFound);
            self.push_toast(MessageKey::MainChatNotFound, None, Instant::now());
            return Vec::new();
        };
        self.ensure_chat_peer(peer.clone());
        let mut commands = match self
            .select_chat_with_mode(peer.id, crate::main_state::ChatOpenMode::Forward)
            .await
        {
            Ok(commands) => commands,
            Err(key) => {
                self.deep_link_notice = Some(key);
                self.push_toast(key, None, Instant::now());
                return Vec::new();
            }
        };
        if let Some(message_id) = pending.message_id {
            if !self.main.request_jump_to_message(peer.id, message_id) {
                commands.push(Command::LoadMessage {
                    peer_id: peer.id,
                    message_id,
                });
            }
        }
        self.deep_link_notice = None;
        commands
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

fn valid_username(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tgx_core::api::{Event, RequestId};
    use tgx_core::model::{Dialog, FolderId, Peer, PeerKind, SendState};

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
                send_permissions: None,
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

    #[test]
    fn message_links_use_username_or_private_channel_path() {
        let message = |id| Message {
            id: MessageId(id),
            peer_id: PeerId(100),
            sender_id: None,
            date: 1,
            edit_date: None,
            text: "hello".into(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: false,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Sent,
            local_id: None,
        };
        let mut peer = Peer {
            id: PeerId(100),
            kind: PeerKind::Channel,
            username: Some("public_channel".into()),
            display_name: "Channel".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        assert_eq!(
            message_link_for(&message(42), Some(&peer)).as_deref(),
            Some("https://t.me/public_channel/42")
        );
        peer.username = None;
        peer.kind = PeerKind::Supergroup;
        assert_eq!(
            message_link_for(&message(42), Some(&peer)).as_deref(),
            Some("https://t.me/c/100/42")
        );
        peer.kind = PeerKind::User;
        assert_eq!(message_link_for(&message(42), Some(&peer)), None);
        assert_eq!(message_link_for(&message(0), Some(&peer)), None);
    }

    #[tokio::test]
    async fn resolves_unknown_mention_and_opens_target_message() {
        let mut app = app();
        app.screen = crate::Screen::Main;
        let now = Instant::now();
        assert_eq!(
            app.activate_link_target(&LinkTarget::Mention("@bob".into()), now),
            LinkOpenOutcome::ResolveUsername {
                username: "bob".into()
            }
        );
        assert_eq!(
            app.pending_link_resolution,
            Some(PendingLinkResolution {
                username: "bob".into(),
                message_id: None,
            })
        );

        let peer = Peer {
            id: PeerId(30),
            kind: PeerKind::User,
            username: Some("bob".into()),
            display_name: "Bob".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        let commands = app
            .handle_event(Event::PeerResolved {
                request_id: RequestId(1),
                username: "bob".into(),
                peer: Some(peer),
            })
            .await;
        assert_eq!(app.main.chat_pane.peer_id, Some(PeerId(30)));
        assert!(app.main.chat_list.dialog(PeerId(30)).is_some());
        assert!(commands
            .iter()
            .any(|command| matches!(command, Command::LoadHistory { peer_id, .. } if *peer_id == PeerId(30))));

        assert_eq!(
            app.activate_link_target(&LinkTarget::Url("https://t.me/ghost/42".into()), now),
            LinkOpenOutcome::ResolveUsername {
                username: "ghost".into()
            }
        );
        let peer = Peer {
            id: PeerId(31),
            kind: PeerKind::User,
            username: Some("ghost".into()),
            display_name: "Ghost".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        let commands = app
            .handle_event(Event::PeerResolved {
                request_id: RequestId(2),
                username: "ghost".into(),
                peer: Some(peer),
            })
            .await;
        assert_eq!(app.main.chat_pane.peer_id, Some(PeerId(31)));
        assert!(commands
            .iter()
            .any(|command| matches!(command, Command::LoadMessage { peer_id, message_id } if *peer_id == PeerId(31) && *message_id == MessageId(42))));
    }
}
