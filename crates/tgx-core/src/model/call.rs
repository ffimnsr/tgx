//! Protocol-independent call, group-call, and screen-sharing models (TD-405).

use serde::{Deserialize, Serialize};

use super::ids::{CallId, PeerId};

/// One-to-one call media kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallMediaKind {
    #[default]
    Voice,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallDirection {
    Incoming,
    Outgoing,
}

/// Lifecycle of a one-to-one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    Requesting,
    Waiting,
    Ringing,
    ExchangingKeys,
    Connecting,
    Active,
    Ended,
    Discarded,
}

impl CallState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Ended | Self::Discarded)
    }

    pub fn is_connected(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallDiscardReason {
    Missed,
    Disconnect,
    Hangup,
    Busy,
    Migrate,
}

/// One transport endpoint returned by Telegram call signaling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallConnection {
    Udp {
        id: i64,
        ip: String,
        ipv6: String,
        port: i32,
        tcp: bool,
        peer_tag: Vec<u8>,
    },
    WebRtc {
        id: i64,
        ip: String,
        ipv6: String,
        port: i32,
        username: String,
        password: String,
        turn: bool,
        stun: bool,
    },
}

/// Telegram phone-call protocol descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallProtocol {
    pub udp_p2p: bool,
    pub udp_reflector: bool,
    pub min_layer: i32,
    pub max_layer: i32,
    pub library_versions: Vec<String>,
}

impl Default for CallProtocol {
    fn default() -> Self {
        Self {
            udp_p2p: true,
            udp_reflector: true,
            min_layer: 92,
            max_layer: 92,
            library_versions: vec!["5.0.0".to_string()],
        }
    }
}

/// Normalized one-to-one call session state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSession {
    pub id: CallId,
    pub access_hash: i64,
    pub peer_id: PeerId,
    pub kind: CallMediaKind,
    pub direction: CallDirection,
    pub state: CallState,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discard_reason: Option<CallDiscardReason>,
    #[serde(default)]
    pub p2p_allowed: bool,
    #[serde(default)]
    pub connections: Vec<CallConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_fingerprint: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_parameters: Option<String>,
}

impl CallSession {
    pub fn is_incoming(&self) -> bool {
        self.direction == CallDirection::Incoming
    }

    pub fn is_terminal(&self) -> bool {
        self.state.is_terminal()
    }

    pub fn is_active(&self) -> bool {
        self.state.is_connected()
    }
}

/// Stable reference to a group call (`inputGroupCall`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupCallRef {
    pub id: i64,
    pub access_hash: i64,
}

/// Normalized group-call metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCallInfo {
    pub call: GroupCallRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_id: Option<PeerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub participants_count: u32,
    #[serde(default)]
    pub join_muted: bool,
    #[serde(default)]
    pub can_change_join_muted: bool,
    #[serde(default)]
    pub can_start_video: bool,
    #[serde(default)]
    pub record_video_active: bool,
    #[serde(default)]
    pub rtmp_stream: bool,
    #[serde(default)]
    pub listeners_hidden: bool,
    #[serde(default)]
    pub conference: bool,
    #[serde(default)]
    pub creator: bool,
    #[serde(default = "default_true")]
    pub messages_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_date: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_start_date: Option<i64>,
    #[serde(default)]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default)]
    pub version: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmuted_video_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmuted_video_limit: Option<u32>,
}

fn default_true() -> bool {
    true
}

impl GroupCallInfo {
    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// One participant in a group call, including video/screen-share state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCallParticipant {
    pub peer_id: PeerId,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub can_self_unmute: bool,
    #[serde(default)]
    pub muted_by_you: bool,
    #[serde(default)]
    pub self_participant: bool,
    #[serde(default)]
    pub video_joined: bool,
    #[serde(default)]
    pub video_paused: bool,
    #[serde(default)]
    pub screen_sharing: bool,
    #[serde(default)]
    pub screen_paused: bool,
    #[serde(default)]
    pub raised_hand: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    #[serde(default)]
    pub source: i32,
    #[serde(default)]
    pub date: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_date: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

/// Partial group-call participant update fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCallParticipantEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raise_hand: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_stopped: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_paused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_paused: Option<bool>,
}

/// Group-call WebRTC/transport parameters pushed by Telegram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCallConnection {
    pub peer_id: PeerId,
    pub presentation: bool,
    pub params: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_session_serialization_roundtrip() {
        let session = CallSession {
            id: CallId(9),
            access_hash: 42,
            peer_id: PeerId(10),
            kind: CallMediaKind::Video,
            direction: CallDirection::Outgoing,
            state: CallState::ExchangingKeys,
            created_at: 100,
            started_at: None,
            ended_at: None,
            duration_secs: None,
            discard_reason: None,
            p2p_allowed: false,
            connections: vec![CallConnection::WebRtc {
                id: 1,
                ip: "127.0.0.1".into(),
                ipv6: "::1".into(),
                port: 3478,
                username: "u".into(),
                password: "p".into(),
                turn: true,
                stun: false,
            }],
            key_fingerprint: Some(-7),
            custom_parameters: Some("{}".into()),
        };
        let json = serde_json::to_string(&session).unwrap();
        let decoded: CallSession = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, session);
        assert!(!session.is_active());
    }

    #[test]
    fn group_call_and_participant_roundtrip() {
        let call = GroupCallInfo {
            call: GroupCallRef {
                id: 1,
                access_hash: 2,
            },
            peer_id: Some(PeerId(3)),
            title: Some("Standup".into()),
            participants_count: 4,
            join_muted: true,
            can_change_join_muted: true,
            can_start_video: true,
            record_video_active: false,
            rtmp_stream: false,
            listeners_hidden: false,
            conference: false,
            creator: true,
            messages_enabled: true,
            schedule_date: None,
            record_start_date: None,
            active: true,
            duration_secs: Some(12),
            version: 7,
            invite_link: None,
            unmuted_video_count: Some(1),
            unmuted_video_limit: Some(5),
        };
        let participant = GroupCallParticipant {
            peer_id: PeerId(3),
            muted: false,
            left: false,
            can_self_unmute: true,
            muted_by_you: false,
            self_participant: true,
            video_joined: true,
            video_paused: false,
            screen_sharing: true,
            screen_paused: false,
            raised_hand: false,
            volume: Some(100),
            source: 1,
            date: 5,
            active_date: Some(6),
            about: Some("sharing screen".into()),
        };
        let json = serde_json::to_string(&(call, participant)).unwrap();
        let decoded: (GroupCallInfo, GroupCallParticipant) = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.0.participants_count, 4);
        assert!(decoded.1.screen_sharing);
    }
}
