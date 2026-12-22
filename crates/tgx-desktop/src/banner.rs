//! Connection banner state driven by runtime events.

use tgx_core::api::{ConnectionState, Event};

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionBanner {
    connection: ConnectionState,
    flood_seconds: Option<u64>,
    session_revoked: bool,
}

impl Default for ConnectionBanner {
    fn default() -> Self {
        Self {
            connection: ConnectionState::Disconnected,
            flood_seconds: None,
            session_revoked: false,
        }
    }
}

impl ConnectionBanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    pub fn flood_seconds(&self) -> Option<u64> {
        self.flood_seconds
    }

    pub fn on_connection(&mut self, state: ConnectionState) {
        self.connection = state;
        if state == ConnectionState::Connected {
            self.session_revoked = false;
        }
    }

    pub fn is_session_revoked(&self) -> bool {
        self.session_revoked
    }

    pub fn on_flood_wait(&mut self, seconds: u64) {
        self.flood_seconds = Some(seconds.max(1));
    }

    pub fn on_reconnected(&mut self) {
        self.connection = ConnectionState::Connected;
        self.session_revoked = false;
    }

    /// Decrement the flood-wait countdown by one second.
    pub fn tick(&mut self) {
        if let Some(seconds) = self.flood_seconds {
            self.flood_seconds = if seconds <= 1 {
                None
            } else {
                Some(seconds - 1)
            };
        }
    }

    pub fn visible(&self) -> bool {
        self.flood_seconds.is_some() || self.connection != ConnectionState::Connected
    }

    pub fn message_key(&self) -> Option<MessageKey> {
        if self.session_revoked {
            Some(MessageKey::SessionRevoked)
        } else if self.flood_seconds.is_some() {
            Some(MessageKey::CodeFloodWait)
        } else {
            match self.connection {
                ConnectionState::Disconnected => Some(MessageKey::Offline),
                ConnectionState::Connecting => Some(MessageKey::MainConnectingBanner),
                ConnectionState::Reconnecting => Some(MessageKey::MainReconnectingBanner),
                ConnectionState::Connected => None,
            }
        }
    }

    /// Apply one runtime event. Returns true when the banner changed.
    pub fn apply_event(&mut self, event: &Event) -> bool {
        let before = self.clone();
        match event {
            Event::ConnectionChanged { state } => self.on_connection(*state),
            Event::FloodWaitStarted { seconds, .. } => self.on_flood_wait(*seconds),
            Event::SessionRevoked { .. } => {
                self.session_revoked = true;
                self.connection = ConnectionState::Disconnected;
            }
            Event::Reconnected { .. } => self.on_reconnected(),
            _ => return false,
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::api::RequestId;

    #[test]
    fn banner_updates_from_runtime_events_and_hides_when_connected() {
        let mut banner = ConnectionBanner::new();
        assert!(banner.visible());
        assert_eq!(banner.message_key(), Some(MessageKey::Offline));

        assert!(banner.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Connecting,
        }));
        assert_eq!(banner.message_key(), Some(MessageKey::MainConnectingBanner));

        assert!(banner.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Reconnecting,
        }));
        assert_eq!(
            banner.message_key(),
            Some(MessageKey::MainReconnectingBanner)
        );

        assert!(banner.apply_event(&Event::ConnectionChanged {
            state: ConnectionState::Connected,
        }));
        assert!(!banner.visible());
        assert_eq!(banner.message_key(), None);

        assert!(banner.apply_event(&Event::FloodWaitStarted {
            request_id: RequestId(1),
            seconds: 2,
        }));
        assert_eq!(banner.message_key(), Some(MessageKey::CodeFloodWait));
        banner.tick();
        assert_eq!(banner.flood_seconds(), Some(1));
        banner.tick();
        assert_eq!(banner.flood_seconds(), None);
        assert!(!banner.visible());

        banner.on_connection(ConnectionState::Reconnecting);
        assert!(banner.apply_event(&Event::Reconnected {
            request_id: RequestId(2),
        }));
        assert!(!banner.visible());
    }
}
