//! Bounded mark-read scheduling from visible message ids.

use std::time::{Duration, Instant};

use tgx_core::api::Command;
use tgx_core::model::{MessageId, PeerId};

pub const READ_RECEIPT_DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadScheduler {
    pub peer_id: Option<PeerId>,
    pub pending_up_to: Option<MessageId>,
    pub last_scheduled: Option<MessageId>,
    pub last_sent: Option<MessageId>,
    pub deadline: Option<Instant>,
}

impl ReadScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self, peer_id: PeerId) {
        self.peer_id = Some(peer_id);
        self.pending_up_to = None;
        self.last_scheduled = None;
        self.last_sent = None;
        self.deadline = None;
    }

    pub fn is_pending(&self) -> bool {
        self.pending_up_to.is_some()
    }

    /// Observe the currently visible message ids. Only the highest positive
    /// message id is scheduled, and only when it advances. Re-observing the
    /// same window is a no-op, preventing read-receipt spam while scrolling.
    pub fn on_visible(
        &mut self,
        peer_id: PeerId,
        visible: impl IntoIterator<Item = MessageId>,
        now: Instant,
    ) -> bool {
        if self.peer_id != Some(peer_id) {
            self.reset(peer_id);
        }
        let Some(highest) = visible
            .into_iter()
            .filter(|message_id| message_id.0 > 0)
            .max()
        else {
            return false;
        };
        let baseline = match (self.pending_up_to, self.last_sent) {
            (Some(pending), Some(sent)) => Some(pending.max(sent)),
            (Some(pending), None) => Some(pending),
            (None, Some(sent)) => Some(sent),
            (None, None) => None,
        };
        if baseline.is_some_and(|baseline| highest <= baseline) {
            return false;
        }
        self.pending_up_to = Some(highest);
        self.last_scheduled = Some(highest);
        self.deadline = Some(now + READ_RECEIPT_DEBOUNCE);
        true
    }

    pub fn tick(&mut self, now: Instant) -> Option<Command> {
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        let peer_id = self.peer_id?;
        let up_to = self.pending_up_to.take()?;
        self.deadline = None;
        if self.last_sent.is_some_and(|sent| up_to <= sent) {
            return None;
        }
        self.last_sent = Some(up_to);
        Some(Command::MarkRead {
            peer_id,
            up_to_message_id: up_to,
        })
    }

    /// Record a read receipt emitted by the runtime.
    pub fn on_receipt(&mut self, peer_id: PeerId, up_to: MessageId) {
        if self.peer_id != Some(peer_id) {
            return;
        }
        if self.last_sent.is_none_or(|sent| up_to > sent) {
            self.last_sent = Some(up_to);
        }
        if self.pending_up_to.is_some_and(|pending| pending <= up_to) {
            self.pending_up_to = None;
            self.deadline = None;
        }
    }

    pub fn mark_sent(&mut self, up_to: MessageId) {
        if self.last_sent.is_none_or(|sent| up_to > sent) {
            self.last_sent = Some(up_to);
        }
        if self.pending_up_to.is_some_and(|pending| pending <= up_to) {
            self.pending_up_to = None;
            self.deadline = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_changes_schedule_one_bounded_debounced_mark_read() {
        let mut scheduler = ReadScheduler::new();
        let t0 = Instant::now();
        assert!(scheduler.on_visible(PeerId(10), [MessageId(1), MessageId(2)], t0));
        assert_eq!(scheduler.pending_up_to, Some(MessageId(2)));
        assert_eq!(scheduler.tick(t0), None);

        // Same window again does not spam.
        assert!(!scheduler.on_visible(PeerId(10), [MessageId(1), MessageId(2)], t0));
        // Scrolling further advances the pending id and restarts debounce.
        assert!(scheduler.on_visible(
            PeerId(10),
            [MessageId(2), MessageId(5)],
            t0 + READ_RECEIPT_DEBOUNCE / 2
        ));
        assert_eq!(scheduler.pending_up_to, Some(MessageId(5)));
        assert_eq!(scheduler.tick(t0 + READ_RECEIPT_DEBOUNCE), None);

        let at = t0 + READ_RECEIPT_DEBOUNCE / 2 + READ_RECEIPT_DEBOUNCE;
        assert_eq!(
            scheduler.tick(at),
            Some(Command::MarkRead {
                peer_id: PeerId(10),
                up_to_message_id: MessageId(5),
            })
        );
        // Already sent up to 5; nothing else to emit.
        assert_eq!(scheduler.tick(at + READ_RECEIPT_DEBOUNCE), None);
        assert!(!scheduler.on_visible(PeerId(10), [MessageId(4)], at));
    }

    #[test]
    fn zero_ids_and_peer_switch_reset_safely() {
        let mut scheduler = ReadScheduler::new();
        let t0 = Instant::now();
        assert!(!scheduler.on_visible(PeerId(10), [MessageId(0)], t0));
        assert!(scheduler.on_visible(PeerId(10), [MessageId(3)], t0));
        scheduler.on_receipt(PeerId(10), MessageId(3));
        assert!(!scheduler.is_pending());
        assert!(!scheduler.on_visible(PeerId(10), [MessageId(3)], t0));

        assert!(scheduler.on_visible(PeerId(11), [MessageId(9)], t0));
        assert_eq!(scheduler.peer_id, Some(PeerId(11)));
        assert_eq!(scheduler.pending_up_to, Some(MessageId(9)));
    }
}
