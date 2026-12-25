use std::collections::HashMap;

use tgx_core::api::{AuthState, ConnectionState};
use tgx_core::model::{
    CallId, CallSession, Dialog, Folder, FolderId, GroupCallConnection, GroupCallInfo,
    GroupCallParticipant, LocalMessageId, Message, MessageId, Peer, PeerId, RequestId, SendState,
};
use tokio::time::Instant;

use crate::backend::UpdateCursor;

#[derive(Debug, Clone)]
pub(crate) struct PendingSend {
    pub request_id: RequestId,
    pub message: Message,
    pub attempts: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingRead {
    pub up_to: MessageId,
    pub deadline: Instant,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TypingExpiry {
    pub deadline: Instant,
}

#[derive(Debug, Clone)]
pub(crate) struct RuntimeGroupCall {
    pub call: GroupCallInfo,
    pub participants: Vec<GroupCallParticipant>,
    pub joined: bool,
    pub connection: Option<GroupCallConnection>,
}

pub(crate) struct RuntimeState {
    pub auth_state: AuthState,
    pub connection: ConnectionState,
    pub dialogs: HashMap<PeerId, Dialog>,
    pub dialog_previews: HashMap<PeerId, String>,
    pub messages: HashMap<(PeerId, MessageId), Message>,
    pub peers: HashMap<PeerId, Peer>,
    pub folders: Vec<Folder>,
    pub dialogs_exhausted: bool,
    pub active_folder: Option<FolderId>,
    pub active_peer: Option<PeerId>,
    pub unread: HashMap<PeerId, u32>,
    pub typing: HashMap<PeerId, TypingExpiry>,
    pub presence: HashMap<PeerId, bool>,
    pub pending_sends: HashMap<LocalMessageId, PendingSend>,
    pub pending_reads: HashMap<PeerId, PendingRead>,
    pub next_local_id: u64,
    pub last_cursor: Option<UpdateCursor>,
    pub flood_wait_until: Option<Instant>,
    pub auth_attempt: Option<u64>,
    pub active: bool,
    pub calls: HashMap<CallId, CallSession>,
    pub group_calls: HashMap<PeerId, RuntimeGroupCall>,
    pub last_group_call_peer: Option<PeerId>,
}

impl RuntimeState {
    pub fn new() -> Self {
        Self {
            auth_state: AuthState::LoggedOut,
            connection: ConnectionState::Disconnected,
            dialogs: HashMap::new(),
            dialog_previews: HashMap::new(),
            messages: HashMap::new(),
            peers: HashMap::new(),
            folders: Vec::new(),
            dialogs_exhausted: false,
            active_folder: None,
            active_peer: None,
            unread: HashMap::new(),
            typing: HashMap::new(),
            presence: HashMap::new(),
            pending_sends: HashMap::new(),
            pending_reads: HashMap::new(),
            next_local_id: 1,
            last_cursor: None,
            flood_wait_until: None,
            auth_attempt: None,
            active: false,
            calls: HashMap::new(),
            group_calls: HashMap::new(),
            last_group_call_peer: None,
        }
    }

    pub fn merge_peers(&mut self, peers: &[Peer]) -> Vec<Peer> {
        let mut changed = Vec::new();
        for peer in peers {
            let mut merged = peer.clone();
            if let Some(existing) = self.peers.get(&peer.id) {
                if merged.avatar_ref.is_none() {
                    merged.avatar_ref = existing.avatar_ref.clone();
                }
                if merged.send_permissions.is_none() {
                    merged.send_permissions = existing.send_permissions;
                }
            }
            if self.peers.get(&peer.id) != Some(&merged) {
                self.peers.insert(peer.id, merged.clone());
                changed.push(merged);
            }
        }
        changed
    }

    pub fn merge_dialogs(&mut self, dialogs: &[Dialog]) -> Vec<Dialog> {
        let mut changed = Vec::new();
        for dialog in dialogs {
            let merged = match self.dialogs.get(&dialog.peer_id) {
                Some(existing) => merge_dialog_fields(existing, dialog),
                None => dialog.clone(),
            };
            self.unread.insert(merged.peer_id, merged.unread_count);
            if self.dialogs.get(&dialog.peer_id) != Some(&merged) {
                self.dialogs.insert(merged.peer_id, merged.clone());
                changed.push(merged);
            }
        }
        changed
    }

    /// Store the latest preview for a dialog; empty previews clear the cached value.
    pub fn set_dialog_preview(&mut self, peer_id: PeerId, preview: Option<String>) -> bool {
        let next = preview.filter(|preview| !preview.is_empty());
        let changed = self.dialog_previews.get(&peer_id).map(String::as_str) != next.as_deref();
        match next {
            Some(preview) => {
                self.dialog_previews.insert(peer_id, preview);
            }
            None => {
                self.dialog_previews.remove(&peer_id);
            }
        }
        changed
    }

    pub fn sorted_dialogs(&self, folder_id: Option<FolderId>) -> Vec<Dialog> {
        let folder = folder_id.and_then(|id| self.folders.iter().find(|folder| folder.id == id));
        let mut dialogs: Vec<Dialog> = self
            .dialogs
            .values()
            .filter(|dialog| match folder_id {
                Some(_) => folder.is_some_and(|folder| {
                    tgx_core::model::dialog_matches_folder(
                        dialog,
                        self.peers.get(&dialog.peer_id),
                        folder,
                    )
                }),
                None => true,
            })
            .cloned()
            .collect();
        dialogs.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.sort_key.cmp(&a.sort_key))
                .then_with(|| a.peer_id.cmp(&b.peer_id))
        });
        dialogs
    }

    /// Merge messages idempotently and return only newly inserted or changed rows.
    pub fn merge_messages(&mut self, incoming: &[Message]) -> Vec<Message> {
        let mut changed = Vec::new();
        for message in incoming {
            if self.upsert_message(message.clone()) {
                changed.push(message.clone());
            }
        }
        changed
    }

    /// Upsert one message. Returns false when the incoming copy is an exact or
    /// older duplicate, preserving idempotent replay semantics.
    pub fn upsert_message(&mut self, message: Message) -> bool {
        let key = (message.peer_id, message.id);
        if let Some(existing) = self.messages.get(&key) {
            if existing == &message {
                return false;
            }
            let existing_edit = existing.edit_date.unwrap_or(0);
            let incoming_edit = message.edit_date.unwrap_or(0);
            if existing.date > message.date && existing_edit >= incoming_edit {
                return false;
            }
            if existing.date == message.date && existing_edit > incoming_edit {
                return false;
            }
        }
        self.messages.insert(key, message);
        const MAX_RUNTIME_MESSAGES: usize = 4096;
        if self.messages.len() > MAX_RUNTIME_MESSAGES {
            let active = self.active_peer;
            // First drop messages belonging to inactive peers; if still over
            // cap (e.g. deep scroll in one multi-year chat), drop the oldest
            // half by message id so runtime memory stays bounded.
            self.messages.retain(|(peer, _), _| Some(*peer) == active);
            if self.messages.len() > MAX_RUNTIME_MESSAGES {
                let mut keys: Vec<(PeerId, MessageId)> = self.messages.keys().copied().collect();
                keys.sort_by_key(|(_, id)| id.0);
                let drop_count = self.messages.len() - (MAX_RUNTIME_MESSAGES / 2);
                for old_key in keys.into_iter().take(drop_count) {
                    self.messages.remove(&old_key);
                }
            }
        }
        true
    }

    pub fn delete_message(&mut self, peer_id: PeerId, message_id: MessageId) -> bool {
        self.messages.remove(&(peer_id, message_id)).is_some()
    }

    pub fn new_local_message(
        &mut self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
    ) -> (LocalMessageId, Message) {
        let sequence = self.next_local_id;
        self.next_local_id += 1;
        let local_id = LocalMessageId(format!("local-{}", sequence));
        let message = Message {
            id: MessageId(0),
            peer_id,
            sender_id: None,
            date: tgx_core::session::unix_timestamp() as i64,
            edit_date: None,
            text,
            entities: Vec::new(),
            media: None,
            reply_to_message_id: reply_to,
            grouped_id: None,
            forward_from: None,
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Pending,
            local_id: Some(local_id.clone()),
        };
        (local_id, message)
    }

    pub fn mark_send_failed(&mut self, local_id: &LocalMessageId) {
        if let Some(pending) = self.pending_sends.get_mut(local_id) {
            pending.message.send_state = SendState::Failed;
            pending.attempts += 1;
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let read_deadline = self
            .pending_reads
            .values()
            .map(|pending| pending.deadline)
            .min();
        let typing_deadline = self.typing.values().map(|typing| typing.deadline).min();
        match (read_deadline, typing_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub fn take_due_reads(&mut self, now: Instant) -> Vec<(PeerId, MessageId)> {
        let due: Vec<PeerId> = self
            .pending_reads
            .iter()
            .filter(|(_, pending)| pending.deadline <= now)
            .map(|(peer_id, _)| *peer_id)
            .collect();
        let mut result = Vec::new();
        for peer_id in due {
            if let Some(pending) = self.pending_reads.remove(&peer_id) {
                result.push((peer_id, pending.up_to));
            }
        }
        result
    }

    pub fn expire_typing(&mut self, now: Instant) -> Vec<PeerId> {
        let expired: Vec<PeerId> = self
            .typing
            .iter()
            .filter(|(_, expiry)| expiry.deadline <= now)
            .map(|(peer_id, _)| *peer_id)
            .collect();
        for peer_id in &expired {
            self.typing.remove(peer_id);
        }
        expired
    }

    pub fn schedule_typing(&mut self, peer_id: PeerId, deadline: Instant) {
        self.typing.insert(peer_id, TypingExpiry { deadline });
    }

    pub fn flood_wait_remaining(&mut self, now: Instant) -> Option<u64> {
        let until = self.flood_wait_until?;
        if now >= until {
            self.flood_wait_until = None;
            return None;
        }
        Some((until - now).as_secs_f64().ceil() as u64)
    }

    pub fn set_flood_wait(&mut self, now: Instant, seconds: u64) {
        self.flood_wait_until = Some(now + std::time::Duration::from_secs(seconds.max(1)));
    }

    pub fn upsert_call(&mut self, call: CallSession) -> bool {
        let changed = self.calls.get(&call.id) != Some(&call);
        if changed {
            self.calls.insert(call.id, call);
        }
        changed
    }

    /// Find the peer owning a group call by its Telegram call id.
    pub fn group_call_peer_for_id(&self, call_id: i64) -> Option<PeerId> {
        self.group_calls
            .iter()
            .find(|(_, group)| group.call.call.id == call_id)
            .map(|(peer_id, _)| *peer_id)
    }

    /// Resolve the peer that a connection/participant update belongs to.
    pub fn active_group_call_peer(&self) -> Option<PeerId> {
        if let Some(peer_id) = self.last_group_call_peer {
            if self.group_calls.contains_key(&peer_id) {
                return Some(peer_id);
            }
        }
        self.group_calls
            .iter()
            .find(|(_, group)| group.joined)
            .map(|(peer_id, _)| *peer_id)
            .or_else(|| self.group_calls.keys().next().copied())
    }

    pub fn update_group_call(
        &mut self,
        peer_id: PeerId,
        call: GroupCallInfo,
        participants: Option<Vec<GroupCallParticipant>>,
    ) {
        let existing = self.group_calls.remove(&peer_id);
        let joined = existing.as_ref().is_some_and(|group| group.joined);
        let connection = existing.as_ref().and_then(|group| group.connection.clone());
        let participants = participants.unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|group| group.participants.clone())
                .unwrap_or_default()
        });
        self.group_calls.insert(
            peer_id,
            RuntimeGroupCall {
                call,
                participants,
                joined,
                connection,
            },
        );
        self.last_group_call_peer = Some(peer_id);
    }

    pub fn update_unread(&mut self, peer_id: PeerId, unread_count: u32) -> bool {
        let changed = self.unread.get(&peer_id).copied().unwrap_or_default() != unread_count;
        self.unread.insert(peer_id, unread_count);
        if let Some(dialog) = self.dialogs.get_mut(&peer_id) {
            dialog.unread_count = unread_count;
        }
        changed
    }
}

fn merge_dialog_fields(existing: &Dialog, incoming: &Dialog) -> Dialog {
    let existing_last = existing.last_message_id.unwrap_or(MessageId(0));
    let incoming_last = incoming.last_message_id.unwrap_or(MessageId(0));
    let incoming_newer = incoming_last > existing_last
        || (incoming_last == existing_last
            && incoming.last_message_date > existing.last_message_date);
    if incoming_newer {
        return incoming.clone();
    }
    let same_position =
        incoming_last == existing_last && incoming.last_message_date == existing.last_message_date;
    Dialog {
        peer_id: existing.peer_id,
        folder_id: incoming.folder_id,
        pinned: incoming.pinned,
        unread_count: if same_position {
            existing.unread_count.min(incoming.unread_count)
        } else {
            existing.unread_count
        },
        read_inbox_max_id: existing.read_inbox_max_id.max(incoming.read_inbox_max_id),
        read_outbox_max_id: existing.read_outbox_max_id.max(incoming.read_outbox_max_id),
        last_message_id: existing.last_message_id,
        last_message_date: existing.last_message_date,
        mute_until: incoming.mute_until,
        sort_key: existing.sort_key,
    }
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(unread_count: u32, last_message_id: i32, date: i64) -> Dialog {
        Dialog {
            peer_id: PeerId(10),
            folder_id: None,
            pinned: false,
            unread_count,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(last_message_id)),
            last_message_date: Some(date),
            mute_until: None,
            sort_key: date,
        }
    }

    #[test]
    fn stale_dialog_snapshot_keeps_live_unread_and_last_message() {
        let mut state = RuntimeState::new();
        state.merge_dialogs(&[dialog(0, 2, 20)]);
        let changed = state.merge_dialogs(&[dialog(7, 1, 10)]);
        assert!(changed.is_empty());
        let merged = state.dialogs.get(&PeerId(10)).unwrap();
        assert_eq!(merged.unread_count, 0);
        assert_eq!(merged.last_message_id, Some(MessageId(2)));
        assert_eq!(state.unread.get(&PeerId(10)), Some(&0));
    }

    #[test]
    fn merge_peers_preserves_cached_avatar_when_incoming_is_blank() {
        let mut state = RuntimeState::new();
        let peer = || Peer {
            id: PeerId(10),
            kind: tgx_core::model::PeerKind::User,
            username: Some("alice".into()),
            display_name: "Alice".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        };
        let permissions = tgx_core::model::ChatSendPermissions {
            can_send_text: true,
            can_send_media: false,
            ..Default::default()
        };
        state.merge_peers(&[Peer {
            avatar_ref: Some("/cache/peer_10_1.jpg".into()),
            send_permissions: Some(permissions),
            ..peer()
        }]);
        let changed = state.merge_peers(&[peer()]);
        assert!(changed.is_empty());
        let merged = state.peers.get(&PeerId(10)).unwrap();
        assert_eq!(merged.avatar_ref.as_deref(), Some("/cache/peer_10_1.jpg"));
        assert_eq!(merged.send_permissions, Some(permissions));
    }

    #[test]
    fn refreshed_dialog_snapshot_clears_unread_when_position_unchanged() {
        let mut state = RuntimeState::new();
        state.merge_dialogs(&[dialog(2, 5, 100)]);
        let changed = state.merge_dialogs(&[dialog(0, 5, 100)]);
        assert_eq!(changed.len(), 1);
        let merged = state.dialogs.get(&PeerId(10)).unwrap();
        assert_eq!(merged.unread_count, 0);
        assert_eq!(state.unread.get(&PeerId(10)), Some(&0));
    }

    #[test]
    fn newer_dialog_snapshot_replaces_live_values() {
        let mut state = RuntimeState::new();
        state.merge_dialogs(&[dialog(1, 2, 20)]);
        let changed = state.merge_dialogs(&[dialog(3, 4, 30)]);
        assert_eq!(changed.len(), 1);
        let merged = state.dialogs.get(&PeerId(10)).unwrap();
        assert_eq!(merged.unread_count, 3);
        assert_eq!(merged.last_message_id, Some(MessageId(4)));
        assert_eq!(state.unread.get(&PeerId(10)), Some(&3));
    }
}
