//! Debounced typing/send-action state.

use std::time::{Duration, Instant};

use tgx_core::api::Command;
use tgx_core::model::PeerId;

pub const TYPING_DEBOUNCE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TypingState {
    pub peer_id: Option<PeerId>,
    pub active: bool,
    pub last_sent: Option<Instant>,
}

impl TypingState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self, peer_id: PeerId) {
        self.peer_id = Some(peer_id);
        self.active = false;
        self.last_sent = None;
    }

    pub fn stop(&mut self) {
        self.active = false;
    }

    /// Emit at most one typing action per peer per debounce window.
    pub fn on_text_changed(&mut self, text: &str, now: Instant) -> Option<Command> {
        let peer_id = self.peer_id?;
        if text.trim().is_empty() {
            self.active = false;
            return None;
        }
        let due = self
            .last_sent
            .is_none_or(|last| now.duration_since(last) >= TYPING_DEBOUNCE);
        if !due {
            return None;
        }
        self.last_sent = Some(now);
        self.active = true;
        Some(Command::SendTyping { peer_id })
    }

    pub fn reset_sent(&mut self) {
        self.last_sent = None;
        self.active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_debounced_and_stops_on_empty_text() {
        let mut typing = TypingState::new();
        typing.reset(PeerId(10));
        let t0 = Instant::now();
        assert_eq!(
            typing.on_text_changed("hi", t0),
            Some(Command::SendTyping {
                peer_id: PeerId(10)
            })
        );
        assert_eq!(typing.on_text_changed("hi there", t0), None);
        assert_eq!(
            typing.on_text_changed("more", t0 + TYPING_DEBOUNCE / 2),
            None
        );
        assert_eq!(
            typing.on_text_changed("more", t0 + TYPING_DEBOUNCE),
            Some(Command::SendTyping {
                peer_id: PeerId(10)
            })
        );
        assert_eq!(
            typing.on_text_changed("   ", t0 + TYPING_DEBOUNCE * 2),
            None
        );
        assert!(!typing.active);
    }
}
