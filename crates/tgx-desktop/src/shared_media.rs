//! Chat-info shared media totals state and load command generation.

use tgx_core::api::{Command, Event};
use tgx_core::model::{PeerId, SharedMediaCounts};

use crate::shared_media_pages::SharedMediaPagesState;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedMediaCountsState {
    pub counts: Option<SharedMediaCounts>,
    pub peer: Option<PeerId>,
    pub loading: bool,
    pub error: bool,
    pub pages: SharedMediaPagesState,
}

impl SharedMediaCountsState {
    pub fn apply_event(&mut self, event: &Event) {
        self.pages.apply_event(event);
        match event {
            Event::SharedMediaCountsLoaded { counts, .. } => {
                if self.peer == Some(counts.peer_id) {
                    self.peer = Some(counts.peer_id);
                    self.counts = Some(counts.clone());
                    self.loading = false;
                    self.error = false;
                }
            }
            Event::SharedMediaCountsFailed { .. } => {
                if self.loading {
                    self.loading = false;
                    self.error = true;
                }
            }
            Event::ChatLeft { peer_id, .. } if self.peer == Some(*peer_id) => {
                *self = Self::default();
            }
            _ => {}
        }
    }

    /// Build a load command when `peer_id` has no loaded or in-flight totals.
    pub fn load_command(&mut self, peer_id: PeerId) -> Option<Command> {
        if self.peer == Some(peer_id) {
            if self.loading || self.counts.is_some() || self.error {
                return None;
            }
        } else {
            self.counts = None;
            self.error = false;
            self.pages.reset();
        }
        self.peer = Some(peer_id);
        self.loading = true;
        Some(Command::LoadSharedMediaCounts { peer_id })
    }

    pub fn counts_for(&self, peer_id: PeerId) -> Option<&SharedMediaCounts> {
        self.counts
            .as_ref()
            .filter(|counts| counts.peer_id == peer_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::api::{ApiError, RequestId};

    #[test]
    fn shared_media_counts_load_once_and_track_events() {
        let mut state = SharedMediaCountsState::default();
        assert_eq!(
            state.load_command(PeerId(10)),
            Some(Command::LoadSharedMediaCounts {
                peer_id: PeerId(10)
            })
        );
        assert!(state.loading);
        assert_eq!(state.load_command(PeerId(10)), None);

        let counts = SharedMediaCounts::new(PeerId(10), 12, 4, 3, 8);
        state.apply_event(&Event::SharedMediaCountsLoaded {
            request_id: RequestId(1),
            counts: counts.clone(),
        });
        assert!(!state.loading);
        assert!(!state.error);
        assert_eq!(state.counts_for(PeerId(10)), Some(&counts));
        assert_eq!(state.load_command(PeerId(10)), None);

        assert_eq!(
            state.load_command(PeerId(20)),
            Some(Command::LoadSharedMediaCounts {
                peer_id: PeerId(20)
            })
        );
        assert!(state.counts.is_none());
        state.apply_event(&Event::SharedMediaCountsFailed {
            request_id: RequestId(2),
            error: ApiError::Network("offline".into()),
        });
        assert!(!state.loading);
        assert!(state.error);
        assert_eq!(state.load_command(PeerId(20)), None);
    }

    #[test]
    fn stale_counts_response_is_ignored_after_peer_switch() {
        let mut state = SharedMediaCountsState::default();
        let _ = state.load_command(PeerId(10));
        let _ = state.load_command(PeerId(20));
        state.apply_event(&Event::SharedMediaCountsLoaded {
            request_id: RequestId(1),
            counts: SharedMediaCounts::new(PeerId(10), 1, 2, 3, 4),
        });
        assert!(state.loading);
        assert!(state.counts_for(PeerId(20)).is_none());
    }
}
