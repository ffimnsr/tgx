//! Durable optimistic send outbox with runtime-local-id reconciliation.

use tgx_core::api::Command;
use tgx_core::model::{LocalMessageId, Message, MessageId, PeerId, SendState};
use tgx_store::outbox::OutboxRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxStatus {
    Pending,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxEntry {
    pub local_id: String,
    pub runtime_local_id: Option<String>,
    pub peer_id: PeerId,
    pub text: String,
    pub reply_to: Option<MessageId>,
    pub status: OutboxStatus,
    pub attempts: u32,
    pub error: Option<String>,
    pub created_at: i64,
}

impl OutboxEntry {
    pub fn optimistic_message(&self) -> Message {
        Message {
            id: MessageId(0),
            peer_id: self.peer_id,
            sender_id: None,
            date: self.created_at,
            edit_date: None,
            text: self.text.clone(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: self.reply_to,
            grouped_id: None,
            forward_from: None,
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: match self.status {
                OutboxStatus::Pending => SendState::Pending,
                OutboxStatus::Failed => SendState::Failed,
            },
            local_id: Some(LocalMessageId(self.local_id.clone())),
        }
    }

    pub fn to_record(&self) -> OutboxRecord {
        OutboxRecord {
            local_id: self.local_id.clone(),
            peer_id: self.peer_id.0,
            text: self.text.clone(),
            reply_to_message_id: self.reply_to.map(|id| id.0 as i64),
            state: match self.status {
                OutboxStatus::Pending => "pending".to_string(),
                OutboxStatus::Failed => "failed".to_string(),
            },
            attempts: self.attempts,
            error: self.error.clone(),
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outbox {
    next_id: u64,
    entries: Vec<OutboxEntry>,
}

impl Outbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> &[OutboxEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, local_id: &str) -> Option<&OutboxEntry> {
        self.entries.iter().find(|entry| entry.local_id == local_id)
    }

    pub fn pending_for_peer(&self, peer_id: PeerId) -> Vec<OutboxEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.peer_id == peer_id)
            .cloned()
            .collect()
    }

    pub fn enqueue(
        &mut self,
        peer_id: PeerId,
        text: String,
        reply_to: Option<MessageId>,
        created_at: i64,
    ) -> OutboxEntry {
        let local_id = self.next_local_id();
        let entry = OutboxEntry {
            local_id,
            runtime_local_id: None,
            peer_id,
            text,
            reply_to,
            status: OutboxStatus::Pending,
            attempts: 0,
            error: None,
            created_at,
        };
        self.entries.push(entry.clone());
        entry
    }

    /// Match a runtime pending-message echo to an outbox entry and return the
    /// desktop-local id that the message list should display.
    pub fn on_message_upserted(&mut self, message: &Message) -> Option<LocalMessageId> {
        if message.send_state != SendState::Pending {
            return None;
        }
        let runtime_id = message.local_id.as_ref()?.0.clone();
        if let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.local_id == runtime_id)
        {
            return Some(LocalMessageId(entry.local_id.clone()));
        }
        if let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.runtime_local_id.as_deref() == Some(runtime_id.as_str()))
        {
            return Some(LocalMessageId(entry.local_id.clone()));
        }
        let entry = self.entries.iter_mut().find(|entry| {
            entry.status == OutboxStatus::Pending
                && entry.runtime_local_id.is_none()
                && entry.peer_id == message.peer_id
                && entry.text == message.text
                && entry.reply_to == message.reply_to_message_id
        })?;
        entry.runtime_local_id = Some(runtime_id);
        Some(LocalMessageId(entry.local_id.clone()))
    }

    pub fn on_acked(&mut self, runtime_local_id: &LocalMessageId) -> Option<OutboxEntry> {
        let index = self.entries.iter().position(|entry| {
            entry.runtime_local_id.as_deref() == Some(runtime_local_id.0.as_str())
                || entry.local_id == runtime_local_id.0
        })?;
        Some(self.entries.remove(index))
    }

    pub fn on_failed(
        &mut self,
        runtime_local_id: &LocalMessageId,
        error: &str,
    ) -> Option<OutboxEntry> {
        let entry = self.entries.iter_mut().find(|entry| {
            entry.runtime_local_id.as_deref() == Some(runtime_local_id.0.as_str())
                || entry.local_id == runtime_local_id.0
        })?;
        entry.status = OutboxStatus::Failed;
        entry.attempts = entry.attempts.saturating_add(1);
        entry.error = Some(error.to_string());
        Some(entry.clone())
    }

    pub fn mark_failed_by_local_id(
        &mut self,
        local_id: &str,
        error: impl Into<String>,
    ) -> Option<OutboxEntry> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.local_id == local_id)?;
        entry.status = OutboxStatus::Failed;
        entry.attempts = entry.attempts.saturating_add(1);
        entry.error = Some(error.into());
        Some(entry.clone())
    }

    pub fn retry(&mut self, local_id: &str) -> Option<Command> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.local_id == local_id && entry.status == OutboxStatus::Failed)?;
        entry.status = OutboxStatus::Pending;
        entry.runtime_local_id = None;
        entry.error = None;
        entry.attempts = entry.attempts.saturating_add(1);
        Some(Command::SendText {
            peer_id: entry.peer_id,
            text: entry.text.clone(),
            reply_to: entry.reply_to,
        })
    }

    /// Reconnect reconciliation: every unsent entry is retried with a fresh
    /// runtime attempt and a cleared runtime local id.
    pub fn retry_all_on_reconnect(&mut self) -> Vec<(String, Command)> {
        let mut commands = Vec::new();
        for entry in &mut self.entries {
            if entry.status == OutboxStatus::Failed || entry.status == OutboxStatus::Pending {
                entry.status = OutboxStatus::Pending;
                entry.runtime_local_id = None;
                entry.error = None;
                entry.attempts = entry.attempts.saturating_add(1);
                commands.push((
                    entry.local_id.clone(),
                    Command::SendText {
                        peer_id: entry.peer_id,
                        text: entry.text.clone(),
                        reply_to: entry.reply_to,
                    },
                ));
            }
        }
        commands
    }

    pub fn discard(&mut self, local_id: &str) -> Option<OutboxEntry> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.local_id == local_id)?;
        Some(self.entries.remove(index))
    }

    pub fn from_records(records: Vec<OutboxRecord>) -> Self {
        let mut outbox = Self::default();
        let mut max_id = 0_u64;
        for record in records {
            if record.state == "sent" {
                continue;
            }
            if let Some(suffix) = record.local_id.strip_prefix("outbox-") {
                if let Ok(value) = suffix.parse::<u64>() {
                    max_id = max_id.max(value);
                }
            }
            let status = if record.state == "failed" {
                OutboxStatus::Failed
            } else {
                OutboxStatus::Pending
            };
            outbox.entries.push(OutboxEntry {
                local_id: record.local_id,
                runtime_local_id: None,
                peer_id: PeerId(record.peer_id),
                text: record.text,
                reply_to: record.reply_to_message_id.map(|id| MessageId(id as i32)),
                status,
                attempts: record.attempts,
                error: record.error,
                created_at: record.created_at,
            });
        }
        outbox.next_id = max_id;
        outbox
    }

    fn next_local_id(&mut self) -> String {
        loop {
            self.next_id = self.next_id.saturating_add(1);
            let candidate = format!("outbox-{}", self.next_id);
            if !self.entries.iter().any(|entry| entry.local_id == candidate) {
                return candidate;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(peer_id: i64, local_id: &str, text: &str) -> Message {
        Message {
            id: MessageId(0),
            peer_id: PeerId(peer_id),
            sender_id: None,
            date: 100,
            edit_date: None,
            text: text.to_string(),
            entities: Vec::new(),
            media: None,
            reply_to_message_id: None,
            grouped_id: None,
            forward_from: None,
            outbound: true,
            service: None,
            reactions: Vec::new(),
            comments: None,
            send_state: SendState::Pending,
            local_id: Some(LocalMessageId(local_id.into())),
        }
    }

    #[test]
    fn outbox_matches_runtime_echo_acks_and_failures() {
        let mut outbox = Outbox::new();
        let entry = outbox.enqueue(PeerId(10), "hello".into(), None, 100);
        assert_eq!(entry.local_id, "outbox-1");
        let desktop_id = outbox
            .on_message_upserted(&message(10, "runtime-7", "hello"))
            .unwrap();
        assert_eq!(desktop_id, LocalMessageId("outbox-1".into()));
        assert_eq!(
            outbox
                .entry("outbox-1")
                .unwrap()
                .runtime_local_id
                .as_deref(),
            Some("runtime-7")
        );
        // Duplicate runtime echo does not rematch.
        assert!(outbox
            .on_message_upserted(&message(10, "runtime-8", "hello"))
            .is_none());

        let acked = outbox
            .on_acked(&LocalMessageId("runtime-7".into()))
            .unwrap();
        assert_eq!(acked.local_id, "outbox-1");
        assert!(outbox.is_empty());

        outbox.enqueue(PeerId(10), "retry me".into(), Some(MessageId(3)), 101);
        let mut echo = message(10, "runtime-9", "retry me");
        echo.reply_to_message_id = Some(MessageId(3));
        outbox.on_message_upserted(&echo).unwrap();
        let failed = outbox
            .on_failed(&LocalMessageId("runtime-9".into()), "offline")
            .unwrap();
        assert_eq!(failed.status, OutboxStatus::Failed);
        assert_eq!(failed.attempts, 1);
        assert_eq!(failed.error.as_deref(), Some("offline"));
        assert_eq!(
            outbox.retry("outbox-2"),
            Some(Command::SendText {
                peer_id: PeerId(10),
                text: "retry me".into(),
                reply_to: Some(MessageId(3)),
            })
        );
        assert_eq!(outbox.entry("outbox-2").unwrap().attempts, 2);
        assert_eq!(
            outbox.entry("outbox-2").unwrap().status,
            OutboxStatus::Pending
        );
    }

    #[test]
    fn reconnect_retries_and_records_roundtrip() {
        let mut outbox = Outbox::new();
        outbox.enqueue(PeerId(10), "a".into(), None, 1);
        outbox.enqueue(PeerId(11), "b".into(), Some(MessageId(2)), 2);
        outbox.mark_failed_by_local_id("outbox-1", "offline");
        let records: Vec<OutboxRecord> = outbox
            .entries()
            .iter()
            .map(OutboxEntry::to_record)
            .collect();
        let mut restored = Outbox::from_records(records);
        assert_eq!(restored.len(), 2);
        let retries = restored.retry_all_on_reconnect();
        assert_eq!(retries.len(), 2);
        assert_eq!(
            retries[0].1,
            Command::SendText {
                peer_id: PeerId(10),
                text: "a".into(),
                reply_to: None,
            }
        );
        assert_eq!(restored.entry("outbox-1").unwrap().attempts, 2);
        let entry = restored.discard("outbox-1").unwrap();
        assert_eq!(entry.local_id, "outbox-1");
        assert_eq!(restored.len(), 1);
        assert_eq!(restored.pending_for_peer(PeerId(11)).len(), 1);
        let optimistic = restored.entry("outbox-2").unwrap().optimistic_message();
        assert_eq!(optimistic.send_state, SendState::Pending);
        assert_eq!(optimistic.reply_to_message_id, Some(MessageId(2)));
    }
}
