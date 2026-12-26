//! Forward target picker state: complete dialog enumeration, Saved Messages,
//! case-insensitive search, and virtualized list scroll offset.

use tgx_core::model::{MessageId, Peer, PeerId};

use crate::chat_list::ChatListState;

pub const SAVED_MESSAGES_TITLE: &str = "Saved Messages";

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardTarget {
    pub peer_id: PeerId,
    pub title: String,
    pub is_saved_messages: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForwardPickerState {
    message_ids: Vec<MessageId>,
    query: String,
    scroll_offset: f32,
}

impl ForwardPickerState {
    pub fn new(message_ids: Vec<MessageId>) -> Self {
        Self {
            message_ids,
            query: String::new(),
            scroll_offset: 0.0,
        }
    }

    pub fn message_ids(&self) -> &[MessageId] {
        &self.message_ids
    }

    pub fn into_message_ids(self) -> Vec<MessageId> {
        self.message_ids
    }

    pub fn message_count(&self) -> usize {
        self.message_ids.len()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Update the forward search query. Returns whether the query changed and
    /// resets scroll to the top when it did.
    pub fn set_query(&mut self, query: impl Into<String>) -> bool {
        let query = query.into();
        if self.query == query {
            return false;
        }
        self.query = query;
        self.scroll_offset = 0.0;
        true
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll_offset
    }

    pub fn set_scroll_offset(&mut self, offset: f32) {
        self.scroll_offset = if offset.is_finite() {
            offset.max(0.0)
        } else {
            0.0
        };
    }

    /// Resolve every chat the message can be forwarded to: Saved Messages
    /// first when the logged-in account is known, followed by all dialogs
    /// regardless of the chat list's active folder or search filter.
    pub fn targets(
        &self,
        chat_list: &ChatListState,
        self_peer: Option<&Peer>,
        self_peer_id: Option<PeerId>,
    ) -> Vec<ForwardTarget> {
        let self_id = self_peer.map(|peer| peer.id).or(self_peer_id);
        let self_peer = self_peer.or_else(|| self_id.and_then(|id| chat_list.peer(id)));
        let mut targets = Vec::new();
        if let Some(peer_id) = self_id {
            if matches_peer_query(&self.query, SAVED_MESSAGES_TITLE, self_peer) {
                targets.push(ForwardTarget {
                    peer_id,
                    title: SAVED_MESSAGES_TITLE.to_string(),
                    is_saved_messages: true,
                });
            }
        }
        for peer_id in chat_list.all_dialog_peer_ids() {
            if self_id == Some(peer_id) {
                continue;
            }
            let peer = chat_list.peer(peer_id);
            let title = peer
                .map(|peer| peer.display_name.trim().to_string())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| format!("Chat {}", peer_id.0));
            if matches_peer_query(&self.query, &title, peer) {
                targets.push(ForwardTarget {
                    peer_id,
                    title,
                    is_saved_messages: false,
                });
            }
        }
        targets
    }
}

fn matches_peer_query(query: &str, title: &str, peer: Option<&Peer>) -> bool {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|term| term.to_lowercase())
        .collect();
    if terms.is_empty() {
        return true;
    }
    let mut haystack = title.to_lowercase();
    if let Some(peer) = peer {
        if !peer.display_name.trim().is_empty() {
            haystack.push(' ');
            haystack.push_str(&peer.display_name.to_lowercase());
        }
        if let Some(username) = peer.username.as_deref() {
            haystack.push(' ');
            haystack.push_str(&username.to_lowercase());
        }
        if let Some(phone) = peer.phone.as_deref() {
            haystack.push(' ');
            haystack.push_str(&phone.to_lowercase());
        }
    }
    terms.iter().all(|term| haystack.contains(term.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{Dialog, FolderId, FolderRule, PeerKind};

    fn dialog(peer_id: i64, sort_key: i64) -> Dialog {
        Dialog {
            peer_id: PeerId(peer_id),
            folder_id: None,
            pinned: false,
            unread_count: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: None,
            last_message_date: None,
            mute_until: None,
            sort_key,
        }
    }

    fn peer(peer_id: i64, name: &str) -> Peer {
        Peer {
            id: PeerId(peer_id),
            kind: PeerKind::User,
            username: None,
            display_name: name.to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    #[test]
    fn targets_include_saved_messages_and_all_dialogs_sorted() {
        let mut chat_list = ChatListState::new();
        let mut oldest = dialog(11, 10);
        oldest.pinned = true;
        chat_list.apply_dialogs(
            vec![oldest, dialog(12, 30), dialog(13, 20)],
            vec![peer(11, "Pinned"), peer(12, "Newest"), peer(13, "Middle")],
        );
        let self_peer = peer(777, "Ada Lovelace");
        let picker = ForwardPickerState::new(vec![MessageId(1), MessageId(2)]);
        let targets = picker.targets(&chat_list, Some(&self_peer), Some(PeerId(777)));

        assert_eq!(picker.message_count(), 2);
        assert_eq!(
            targets
                .iter()
                .map(|target| (target.peer_id, target.title.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (PeerId(777), SAVED_MESSAGES_TITLE),
                (PeerId(11), "Pinned"),
                (PeerId(12), "Newest"),
                (PeerId(13), "Middle"),
            ]
        );
        assert!(targets[0].is_saved_messages);
    }

    #[test]
    fn targets_ignore_active_folder_search_and_dedupe_self_dialog() {
        let mut chat_list = ChatListState::new();
        chat_list.apply_dialogs(
            vec![dialog(10, 30), dialog(11, 20), dialog(12, 10)],
            vec![peer(10, "Alice"), peer(11, "Bob"), peer(12, "Carol")],
        );
        chat_list.set_peers(vec![peer(777, "Me")]);
        chat_list.apply_folders(vec![tgx_core::model::Folder {
            id: FolderId(2),
            title: "Work".to_string(),
            emoticon: None,
            order: 1,
            rules: vec![FolderRule {
                kind: "peer".to_string(),
                value: "10".to_string(),
                include: true,
            }],
        }]);
        assert!(chat_list.set_active_folder(Some(FolderId(2))));
        assert!(chat_list.set_query("nomatch", std::time::Instant::now()));
        assert!(chat_list.peer_ids().is_empty());

        let picker = ForwardPickerState::new(vec![MessageId(9)]);
        let targets = picker.targets(&chat_list, None, Some(PeerId(777)));
        assert_eq!(
            targets
                .iter()
                .map(|target| target.peer_id)
                .collect::<Vec<_>>(),
            vec![PeerId(777), PeerId(10), PeerId(11), PeerId(12)]
        );

        let mut with_self_dialog = ChatListState::new();
        with_self_dialog.apply_dialogs(
            vec![dialog(777, 30), dialog(10, 20)],
            vec![peer(777, "Me"), peer(10, "Alice")],
        );
        let targets = picker.targets(&with_self_dialog, None, Some(PeerId(777)));
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].title, SAVED_MESSAGES_TITLE);
        assert_eq!(targets[1].peer_id, PeerId(10));
    }

    #[test]
    fn query_filters_saved_messages_and_peers_and_resets_scroll() {
        let mut chat_list = ChatListState::new();
        let mut alice = peer(10, "Alice Wonderland");
        alice.username = Some("alice_handle".to_string());
        chat_list.apply_dialogs(
            vec![dialog(10, 20), dialog(11, 10)],
            vec![alice, peer(11, "Bob")],
        );
        let self_peer = peer(777, "My Name");
        let mut picker = ForwardPickerState::new(vec![MessageId(4)]);
        picker.set_scroll_offset(180.0);

        assert!(picker.set_query("saved"));
        assert_eq!(picker.scroll_offset(), 0.0);
        let targets = picker.targets(&chat_list, Some(&self_peer), Some(PeerId(777)));
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].title, SAVED_MESSAGES_TITLE);

        assert!(picker.set_query("ALICE_HANDLE"));
        let targets = picker.targets(&chat_list, Some(&self_peer), Some(PeerId(777)));
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].peer_id, PeerId(10));

        assert!(picker.set_query("my name"));
        let targets = picker.targets(&chat_list, Some(&self_peer), Some(PeerId(777)));
        assert_eq!(targets.len(), 1);
        assert!(targets[0].is_saved_messages);

        assert!(!picker.set_query("my name"));
    }
}
