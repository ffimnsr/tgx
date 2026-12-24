//! Chat header view state: peer identity, presence, typing, mute, and
//! search/menu affordances.

use tgx_core::api::Event;
use tgx_core::model::{Dialog, Peer, PeerId};
use tgx_core::session::unix_timestamp;

use crate::chat_list::{avatar_color, avatar_initials};
use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatStatus {
    Typing,
    Online,
    Offline,
    Unknown,
}

impl ChatStatus {
    pub fn message_key(self) -> MessageKey {
        match self {
            Self::Typing => MessageKey::MainTyping,
            Self::Online => MessageKey::MainOnline,
            Self::Offline => MessageKey::MainOffline,
            Self::Unknown => MessageKey::MainStatusUnknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatHeaderState {
    pub peer_id: Option<PeerId>,
    pub title: String,
    pub avatar_initials: String,
    pub avatar_color: u32,
    pub avatar_path: Option<String>,
    pub online: Option<bool>,
    pub muted: bool,
    pub typing: bool,
    pub search_open: bool,
    pub menu_open: bool,
    pub unread_count: u32,
}

impl ChatHeaderState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(&mut self, peer_id: PeerId, peer: Option<&Peer>, dialog: Option<&Dialog>) {
        let same_peer = self.peer_id == Some(peer_id);
        self.peer_id = Some(peer_id);
        let title = peer
            .map(|peer| peer.display_name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Chat {}", peer_id.0));
        self.title = title.clone();
        self.avatar_initials = avatar_initials(&title);
        self.avatar_color = avatar_color(peer_id);
        self.avatar_path = peer.and_then(|peer| peer.avatar_ref.clone());
        self.muted = dialog.is_some_and(is_muted);
        self.unread_count = dialog.map(|dialog| dialog.unread_count).unwrap_or(0);
        if !same_peer {
            self.online = None;
            self.typing = false;
            self.search_open = false;
            self.menu_open = false;
        }
    }

    pub fn update_peer(&mut self, peer: &Peer) -> bool {
        if self.peer_id != Some(peer.id) {
            return false;
        }
        let mut changed = false;
        let title = peer.display_name.trim();
        if !title.is_empty() && title != self.title {
            self.title = title.to_string();
            self.avatar_initials = avatar_initials(&self.title);
            changed = true;
        }
        if peer.avatar_ref.is_some() && self.avatar_path != peer.avatar_ref {
            self.avatar_path = peer.avatar_ref.clone();
            changed = true;
        }
        changed
    }

    pub fn update_dialog(&mut self, dialog: &Dialog) -> bool {
        if self.peer_id != Some(dialog.peer_id) {
            return false;
        }
        let muted = is_muted(dialog);
        let changed = self.muted != muted || self.unread_count != dialog.unread_count;
        self.muted = muted;
        self.unread_count = dialog.unread_count;
        changed
    }

    pub fn status(&self) -> ChatStatus {
        if self.typing {
            ChatStatus::Typing
        } else {
            match self.online {
                Some(true) => ChatStatus::Online,
                Some(false) => ChatStatus::Offline,
                None => ChatStatus::Unknown,
            }
        }
    }

    pub fn status_key(&self) -> MessageKey {
        self.status().message_key()
    }

    pub fn apply_event(&mut self, event: &Event) -> bool {
        match event {
            Event::DialogsLoaded { dialogs, peers, .. } => {
                let Some(peer_id) = self.peer_id else {
                    return false;
                };
                let mut changed = false;
                if let Some(peer) = peers.iter().find(|peer| peer.id == peer_id) {
                    changed |= self.update_peer(peer);
                }
                if let Some(dialog) = dialogs.iter().find(|dialog| dialog.peer_id == peer_id) {
                    changed |= self.update_dialog(dialog);
                }
                changed
            }
            Event::PeerUpdated { peer } => self.update_peer(peer),
            Event::PresenceChanged { peer_id, online } => {
                if self.peer_id != Some(*peer_id) {
                    return false;
                }
                let changed = self.online != Some(*online);
                self.online = Some(*online);
                if *online {
                    self.typing = false;
                }
                changed
            }
            Event::TypingChanged { peer_id, typing } => {
                if self.peer_id != Some(*peer_id) {
                    return false;
                }
                let changed = self.typing != *typing;
                self.typing = *typing;
                changed
            }
            Event::UnreadChanged {
                peer_id,
                unread_count,
            } => {
                if self.peer_id != Some(*peer_id) || self.unread_count == *unread_count {
                    return false;
                }
                self.unread_count = *unread_count;
                true
            }
            _ => false,
        }
    }

    pub fn toggle_search(&mut self) -> bool {
        self.search_open = !self.search_open;
        self.search_open
    }

    pub fn close_search(&mut self) {
        self.search_open = false;
    }

    pub fn toggle_menu(&mut self) -> bool {
        self.menu_open = !self.menu_open;
        self.menu_open
    }

    pub fn close_menu(&mut self) {
        self.menu_open = false;
    }
}

fn is_muted(dialog: &Dialog) -> bool {
    let now = unix_timestamp() as i64;
    dialog
        .mute_until
        .is_some_and(|until| until > now || until == i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::PeerKind;

    fn peer(id: i64, name: &str) -> Peer {
        Peer {
            id: PeerId(id),
            kind: PeerKind::User,
            username: None,
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn dialog(id: i64) -> Dialog {
        Dialog {
            peer_id: PeerId(id),
            folder_id: None,
            pinned: false,
            unread_count: 2,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: None,
            last_message_date: None,
            mute_until: Some(i64::MAX),
            sort_key: 0,
        }
    }

    #[test]
    fn header_updates_from_peer_presence_and_typing_events() {
        let mut header = ChatHeaderState::new();
        header.load(
            PeerId(10),
            Some(&peer(10, "Ada Lovelace")),
            Some(&dialog(10)),
        );
        assert_eq!(header.title, "Ada Lovelace");
        assert_eq!(header.avatar_initials, "AL");
        assert_eq!(header.avatar_color, avatar_color(PeerId(10)));
        assert!(header.muted);
        assert_eq!(header.status(), ChatStatus::Unknown);

        assert!(header.apply_event(&Event::PresenceChanged {
            peer_id: PeerId(10),
            online: true,
        }));
        assert_eq!(header.status(), ChatStatus::Online);
        assert_eq!(header.status_key(), MessageKey::MainOnline);

        assert!(header.apply_event(&Event::TypingChanged {
            peer_id: PeerId(10),
            typing: true,
        }));
        assert_eq!(header.status(), ChatStatus::Typing);
        assert_eq!(header.status_key(), MessageKey::MainTyping);

        assert!(header.apply_event(&Event::TypingChanged {
            peer_id: PeerId(10),
            typing: false,
        }));
        assert_eq!(header.status(), ChatStatus::Online);

        assert!(header.apply_event(&Event::PresenceChanged {
            peer_id: PeerId(10),
            online: false,
        }));
        assert_eq!(header.status(), ChatStatus::Offline);

        // Events for other peers do not affect this header.
        assert!(!header.apply_event(&Event::TypingChanged {
            peer_id: PeerId(11),
            typing: true,
        }));
        assert_eq!(header.status(), ChatStatus::Offline);
    }

    #[test]
    fn header_updates_from_dialogs_loaded_and_toggles_controls() {
        let mut header = ChatHeaderState::new();
        header.load(PeerId(10), None, None);
        assert_eq!(header.title, "Chat 10");
        assert!(!header.muted);

        assert!(header.apply_event(&Event::DialogsLoaded {
            request_id: tgx_core::api::RequestId(1),
            dialogs: vec![dialog(10)],
            peers: vec![peer(10, "Grace Hopper")],
        }));
        assert_eq!(header.title, "Grace Hopper");
        assert!(header.muted);
        assert_eq!(header.unread_count, 2);

        assert!(header.toggle_search());
        assert!(header.search_open);
        assert!(header.toggle_menu());
        assert!(header.menu_open);
        header.close_search();
        header.close_menu();
        assert!(!header.search_open);
        assert!(!header.menu_open);
    }
}
