//! Per-peer composer draft buffer with debounced save ticks.

use std::time::{Duration, Instant};

use tgx_core::model::{MessageId, PeerId};

pub const DRAFT_DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSnapshot {
    pub peer_id: PeerId,
    pub text: String,
    pub reply_to_message_id: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DraftBuffer {
    pub peer_id: Option<PeerId>,
    pub text: String,
    pub reply_to_message_id: Option<MessageId>,
    pub deadline: Option<Instant>,
    pub dirty: bool,
}

impl DraftBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self, peer_id: Option<PeerId>) {
        self.peer_id = peer_id;
        self.text.clear();
        self.reply_to_message_id = None;
        self.deadline = None;
        self.dirty = false;
    }

    pub fn restore(
        &mut self,
        peer_id: PeerId,
        text: String,
        reply_to_message_id: Option<MessageId>,
    ) {
        self.peer_id = Some(peer_id);
        self.text = text;
        self.reply_to_message_id = reply_to_message_id;
        self.deadline = None;
        self.dirty = false;
    }

    pub fn update(
        &mut self,
        text: String,
        reply_to_message_id: Option<MessageId>,
        now: Instant,
    ) -> bool {
        if self.peer_id.is_none() {
            return false;
        }
        if self.text == text && self.reply_to_message_id == reply_to_message_id {
            return false;
        }
        self.text = text;
        self.reply_to_message_id = reply_to_message_id;
        self.deadline = Some(now + DRAFT_DEBOUNCE);
        self.dirty = true;
        true
    }

    pub fn tick(&mut self, now: Instant) -> Option<DraftSnapshot> {
        if !self.dirty {
            return None;
        }
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        self.take_snapshot()
    }

    pub fn flush(&mut self) -> Option<DraftSnapshot> {
        if !self.dirty {
            return None;
        }
        self.take_snapshot()
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
        self.deadline = None;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn take_snapshot(&mut self) -> Option<DraftSnapshot> {
        let peer_id = self.peer_id?;
        self.dirty = false;
        self.deadline = None;
        Some(DraftSnapshot {
            peer_id,
            text: self.text.clone(),
            reply_to_message_id: self.reply_to_message_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_updates_debounce_and_flush() {
        let mut draft = DraftBuffer::new();
        draft.reset(Some(PeerId(10)));
        let t0 = Instant::now();
        assert!(!draft.update(String::new(), None, t0));
        assert!(draft.update("hello".into(), None, t0));
        assert_eq!(draft.tick(t0), None);
        assert_eq!(draft.tick(t0 + DRAFT_DEBOUNCE / 2), None);
        let snapshot = draft.tick(t0 + DRAFT_DEBOUNCE).unwrap();
        assert_eq!(snapshot.peer_id, PeerId(10));
        assert_eq!(snapshot.text, "hello");
        assert!(!draft.is_dirty());

        assert!(draft.update("hello".into(), Some(MessageId(3)), t0 + DRAFT_DEBOUNCE));
        let snapshot = draft.flush().unwrap();
        assert_eq!(snapshot.reply_to_message_id, Some(MessageId(3)));
        assert!(draft.flush().is_none());
    }

    #[test]
    fn draft_restore_does_not_mark_dirty() {
        let mut draft = DraftBuffer::new();
        draft.restore(PeerId(11), "saved".into(), None);
        assert!(!draft.is_dirty());
        assert!(draft.tick(Instant::now()).is_none());
        assert_eq!(draft.text, "saved");
    }
}
