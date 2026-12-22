use std::collections::HashMap;

use tgx_core::api::{AuthState, ConnectionState};
use tgx_core::model::{
    Dialog, Folder, FolderId, LocalMessageId, Message, MessageId, Peer, PeerId, RequestId,
    SendState,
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

pub(crate) struct RuntimeState {
    pub auth_state: AuthState,
    pub connection: ConnectionState,
    pub dialogs: HashMap<PeerId, Dialog>,
    pub messages: HashMap<(PeerId, MessageId), Message>,
    pub peers: HashMap<PeerId, Peer>,
    pub folders: Vec<Folder>,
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
}

impl RuntimeState {
    pub fn new() -> Self {
        Self {
            auth_state: AuthState::LoggedOut,
            connection: ConnectionState::Disconnected,
            dialogs: HashMap::new(),
            messages: HashMap::new(),
            peers: HashMap::new(),
            folders: Vec::new(),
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
        }
    }

    pub fn merge_peers(&mut self, peers: &[Peer]) {
        for peer in peers {
            self.peers.insert(peer.id, peer.clone());
        }
    }

    pub fn merge_dialogs(&mut self, dialogs: &[Dialog]) {
        for dialog in dialogs {
            self.dialogs.insert(dialog.peer_id, dialog.clone());
            self.unread.insert(dialog.peer_id, dialog.unread_count);
        }
    }

    pub fn sorted_dialogs(&self, folder_id: Option<FolderId>) -> Vec<Dialog> {
        let mut dialogs: Vec<Dialog> = self
            .dialogs
            .values()
            .filter(|dialog| match folder_id {
                Some(id) => self.dialog_matches_folder(dialog, id),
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

    fn dialog_matches_folder(&self, dialog: &Dialog, folder_id: FolderId) -> bool {
        let Some(folder) = self.folders.iter().find(|folder| folder.id == folder_id) else {
            return false;
        };
        let peer = dialog.peer_id.0.to_string();
        let mut has_peer_include = false;
        let mut included = false;
        let mut excluded = false;
        for rule in &folder.rules {
            if rule.kind != "peer" {
                continue;
            }
            if rule.include {
                has_peer_include = true;
                if rule.value == peer {
                    included = true;
                }
            } else if rule.value == peer {
                excluded = true;
            }
        }
        if excluded {
            return false;
        }
        if has_peer_include {
            included
        } else {
            true
        }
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

    pub fn update_unread(&mut self, peer_id: PeerId, unread_count: u32) -> bool {
        let changed = self.unread.get(&peer_id).copied().unwrap_or_default() != unread_count;
        self.unread.insert(peer_id, unread_count);
        if let Some(dialog) = self.dialogs.get_mut(&peer_id) {
            dialog.unread_count = unread_count;
        }
        changed
    }
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self::new()
    }
}
