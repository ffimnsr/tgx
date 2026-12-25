//! Non-blocking synchronous runtime event reducer for the `iced` UI thread.
//!
//! Applies in-memory state updates without `.await` or `block_on` and returns
//! [`EventSyncEffects`] describing follow-up commands and persistence tasks
//! that the desktop shell dispatches asynchronously.

use tgx_core::api::{Command, Event};
use tgx_core::model::{AccountId, MessageId, PeerId};

use crate::app::{App, Screen};
use crate::composer::OutboxEntry;
use crate::i18n::MessageKey;

/// Async follow-up work produced by [`App::apply_runtime_event_sync`].
#[derive(Debug, Default)]
pub struct EventSyncEffects {
    pub commands: Vec<Command>,
    pub outbox_upserted: Vec<OutboxEntry>,
    pub outbox_removed: Vec<String>,
    pub login_account: Option<(AccountId, Option<String>)>,
    pub resolved_open_chat: Option<(PeerId, Option<MessageId>)>,
    pub invalidated_images: Vec<String>,
    pub retry_failed_images: Vec<String>,
    pub history_loaded_peer: Option<PeerId>,
}

impl EventSyncEffects {
    pub fn extend(&mut self, other: Self) {
        self.commands.extend(other.commands);
        self.outbox_upserted.extend(other.outbox_upserted);
        self.outbox_removed.extend(other.outbox_removed);
        if other.login_account.is_some() {
            self.login_account = other.login_account;
        }
        if other.resolved_open_chat.is_some() {
            self.resolved_open_chat = other.resolved_open_chat;
        }
        self.invalidated_images.extend(other.invalidated_images);
        self.retry_failed_images.extend(other.retry_failed_images);
        if other.history_loaded_peer.is_some() {
            self.history_loaded_peer = other.history_loaded_peer;
        }
    }
}

impl App {
    /// Apply one runtime event synchronously without blocking on SQLite or
    /// runtime channels. Callers execute the returned [`EventSyncEffects`]
    /// using async `iced::Task`s.
    pub fn apply_runtime_event_sync(&mut self, event: Event) -> EventSyncEffects {
        let mut effects = EventSyncEffects::default();

        match &event {
            Event::ThumbnailReady { path, .. } => {
                effects.invalidated_images.push(path.clone());
            }
            Event::ThumbnailFailed { .. } => {}
            Event::DownloadFinished {
                path: Some(path), ..
            } => {
                effects.invalidated_images.push(path.clone());
            }
            Event::PeerUpdated { peer } => {
                if let Some(path) = &peer.avatar_ref {
                    effects.retry_failed_images.push(path.clone());
                }
            }
            Event::HistoryPageLoaded { peer_id, .. } => {
                effects.history_loaded_peer = Some(*peer_id);
            }
            _ => {}
        }

        let (event, extra_commands, upserted, removed) = if self.screen == Screen::Main {
            self.reconcile_outbox_event(event)
        } else {
            (event, Vec::new(), Vec::new(), Vec::new())
        };
        effects.outbox_upserted = upserted;
        effects.outbox_removed = removed;

        let mut commands = if self.screen == Screen::Main {
            let commands = self.main.apply_event(&event);
            self.sync_viewer_media_paths();
            commands
        } else {
            match &event {
                Event::ConnectionChanged { state } => {
                    self.main.banner.on_connection(*state);
                    self.main.chat_list.set_connection(*state);
                }
                Event::Reconnected { .. } => {
                    self.main.banner.on_reconnected();
                    self.main
                        .chat_list
                        .set_connection(tgx_core::api::ConnectionState::Connected);
                }
                _ => {}
            }
            Vec::new()
        };
        commands.extend(extra_commands);

        if self.screen == Screen::Main {
            if let Event::PeerResolved { username, peer, .. } = &event {
                let _ = self.handle_local_folder_peer_resolved(username, peer.as_ref());
                let normalized = username.trim().trim_start_matches('@');
                let matches_pending = self
                    .pending_link_resolution
                    .as_ref()
                    .is_some_and(|pending| pending.username.eq_ignore_ascii_case(normalized));
                if matches_pending {
                    let pending = self.pending_link_resolution.take();
                    if let Some(peer) = peer.clone() {
                        let peer_id = peer.id;
                        self.ensure_chat_peer(peer);
                        self.deep_link_notice = None;
                        effects.resolved_open_chat =
                            Some((peer_id, pending.and_then(|p| p.message_id)));
                    } else {
                        self.deep_link_notice = Some(MessageKey::MainChatNotFound);
                        self.push_toast(
                            MessageKey::MainChatNotFound,
                            None,
                            std::time::Instant::now(),
                        );
                    }
                }
            }
        }

        match event {
            Event::CodeSent { phone, .. } => {
                self.auth.on_code_sent(phone);
                self.screen = Screen::Auth;
            }
            Event::PasswordRequired { hint, .. } => {
                self.auth.on_password_required(hint);
                self.screen = Screen::Auth;
            }
            Event::QrLoginToken {
                url, expires_unix, ..
            } => {
                let now = tgx_core::session::unix_timestamp() as i64;
                self.auth.on_qr_token(url, expires_unix, now);
                self.screen = Screen::Auth;
            }
            Event::EmailRequired { email_pattern, .. } => {
                self.auth.on_email_required(email_pattern);
                self.screen = Screen::Auth;
            }
            Event::EmailCodeSent { email_pattern, .. } => {
                self.auth.on_email_code_sent(email_pattern);
                self.screen = Screen::Auth;
            }
            Event::EmailVerified { email, .. } => {
                self.auth.on_email_verified(email);
                self.screen = Screen::Auth;
            }
            Event::LoginCompleted { account_id, .. } => {
                self.auth.on_login_completed();
                effects.login_account =
                    Some((account_id.clone(), self.auth.normalized_phone.clone()));
                self.active_account = Some(account_id);
                self.screen = Screen::Main;
                self.session_revoked_notice = false;
                self.sync_local_folders_to_chat_list();
                effects.commands = vec![Command::LoadSelf];
                return effects;
            }
            Event::AuthFailed { error, .. } => {
                self.auth.on_auth_failed(&error);
            }
            Event::FloodWaitStarted { seconds, .. } => {
                self.auth.on_flood_wait(seconds);
            }
            Event::SessionRevoked { .. } => {
                self.handle_session_revoked();
            }
            Event::AuthStateChanged {
                state: tgx_core::api::AuthState::LoggedOut,
                ..
            } if self.screen == Screen::Main => {
                self.handle_session_revoked();
            }
            Event::Error { error, .. } if self.screen == Screen::Auth => {
                self.auth.on_auth_failed(&error);
            }
            Event::SessionListUpdated { session_ids, .. } => {
                self.sessions = session_ids;
            }
            Event::SelfUpdated { peer } => {
                self.self_peer = Some(peer.clone());
                self.main.chat_pane.set_self_peer_id(peer.id);
                self.main.chat_list.set_peers(vec![peer.clone()]);
                if self.profile.saving || self.profile.is_dirty() {
                    self.profile.mark_saved(Some(&peer));
                } else {
                    self.profile_from_peer(&peer);
                }
            }
            Event::PeerUpdated { peer } => {
                if self
                    .self_peer
                    .as_ref()
                    .is_some_and(|existing| existing.id == peer.id)
                {
                    self.self_peer = Some(peer);
                }
            }
            Event::MessageUpserted { message }
                if self.screen == Screen::Main && self.window_role.is_main() =>
            {
                if !message.outbound && message.service.is_none() {
                    let muted = self
                        .main
                        .chat_list
                        .dialog(message.peer_id)
                        .and_then(|dialog| dialog.mute_until)
                        .is_some_and(|until| until > tgx_core::session::unix_timestamp() as i64);
                    let title = self
                        .main
                        .chat_list
                        .peer(message.peer_id)
                        .map(|peer| peer.display_name.clone())
                        .unwrap_or_else(|| format!("Peer {}", message.peer_id.0));
                    let body = if message.text.is_empty() {
                        "Media".to_string()
                    } else {
                        message.text.clone()
                    };
                    self.dispatch_notification(message.peer_id, message.id, title, body, muted);
                }
            }
            Event::Error { error, .. } if self.screen == Screen::Main => {
                let _ = error;
                self.main.chat_pane.clear_loading_on_error();
                self.main.refresh_screens();
                self.toasts
                    .push(MessageKey::MainErrorTitle, None, std::time::Instant::now());
                if self.profile.saving {
                    self.profile.mark_error(MessageKey::MainErrorTitle);
                }
            }
            _ => {}
        }

        effects.commands = commands;
        effects
    }
}
