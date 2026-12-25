//! Protocol-independent call, group-call, and screen-sharing UI state (TD-405).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use tgx_core::api::Event;
use tgx_core::model::{
    CallId, CallMediaKind, CallSession, CallState as CoreCallState, GroupCallInfo,
    GroupCallParticipant, PeerId,
};
use tgx_core::session::unix_timestamp;

/// Signaling payload exchanged over `phone.sendSignalingData` for one-to-one
/// WebRTC calls. Transport encryption is provided by MTProto and DTLS-SRTP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CallSignal {
    Offer { sdp: String },
    Answer { sdp: String },
    Ice { mline: u32, candidate: String },
}

impl CallSignal {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|error| format!("failed to encode call signal: {error}"))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|error| format!("invalid call signal: {error}"))
    }
}

/// One-to-one call state for the call modal and WebRTC bridge.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OneToOneCallUi {
    pub session: Option<CallSession>,
    pub muted: bool,
    pub video_enabled: bool,
    pub screen_sharing: bool,
    pub error: Option<String>,
    pub incoming_signals: VecDeque<(CallId, Vec<u8>)>,
}

impl OneToOneCallUi {
    pub fn open_session(&self) -> Option<&CallSession> {
        self.session
            .as_ref()
            .filter(|session| !session.state.is_terminal())
    }

    pub fn is_open(&self) -> bool {
        self.open_session().is_some()
    }

    /// True while an incoming call is ringing and can be accepted or declined.
    pub fn is_incoming(&self) -> bool {
        self.open_session().is_some_and(|session| {
            session.is_incoming()
                && matches!(
                    session.state,
                    CoreCallState::Ringing | CoreCallState::Waiting
                )
        })
    }

    pub fn is_active(&self) -> bool {
        self.open_session()
            .is_some_and(|session| session.is_active())
    }

    pub fn duration_secs(&self) -> u32 {
        let Some(session) = self.open_session() else {
            return 0;
        };
        match (session.started_at, session.duration_secs) {
            (Some(started), _) if session.is_active() => {
                (unix_timestamp() as i64 - started).max(0) as u32
            }
            (_, Some(duration)) => duration,
            _ => 0,
        }
    }

    pub fn elapsed_label(&self) -> String {
        let secs = self.duration_secs();
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    pub fn status_label(&self) -> String {
        let Some(session) = self.session.as_ref() else {
            return String::new();
        };
        match session.state {
            CoreCallState::Requesting | CoreCallState::Waiting => {
                if session.is_incoming() {
                    "Incoming call".to_string()
                } else {
                    "Calling...".to_string()
                }
            }
            CoreCallState::Ringing => {
                if session.is_incoming() {
                    "Incoming call".to_string()
                } else {
                    "Ringing...".to_string()
                }
            }
            CoreCallState::ExchangingKeys | CoreCallState::Connecting => {
                "Connecting...".to_string()
            }
            CoreCallState::Active => self.elapsed_label(),
            CoreCallState::Ended | CoreCallState::Discarded => "Call ended".to_string(),
        }
    }

    pub fn media_label(&self) -> &'static str {
        match self.session.as_ref().map(|session| session.kind) {
            Some(CallMediaKind::Video) => "Video call",
            _ => "Voice call",
        }
    }
}

/// Group-call room state rendered in the chat call panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupCallRoom {
    pub info: Option<GroupCallInfo>,
    pub participants: Vec<GroupCallParticipant>,
    pub joined: bool,
    pub muted: bool,
    pub video_enabled: bool,
    pub screen_sharing: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub connection_params: Option<String>,
    pub presentation_params: Option<String>,
}

impl GroupCallRoom {
    pub fn is_active(&self) -> bool {
        self.joined || self.info.as_ref().is_some_and(GroupCallInfo::is_active)
    }

    pub fn title(&self) -> String {
        self.info
            .as_ref()
            .and_then(|info| info.title.clone())
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| "Voice chat".to_string())
    }

    pub fn participants_count(&self) -> u32 {
        let from_list = self
            .participants
            .iter()
            .filter(|participant| !participant.left)
            .count() as u32;
        self.info
            .as_ref()
            .map(|info| info.participants_count)
            .unwrap_or(0)
            .max(from_list)
    }

    pub fn self_participant(&self) -> Option<&GroupCallParticipant> {
        self.participants
            .iter()
            .find(|participant| participant.self_participant)
    }

    pub fn can_start_video(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.can_start_video)
    }

    pub fn can_change_join_muted(&self) -> bool {
        self.info
            .as_ref()
            .is_some_and(|info| info.can_change_join_muted)
    }

    pub fn join_muted(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.join_muted)
    }

    /// Optimistically apply a local participant edit so the UI reacts before
    /// the server echoes `updateGroupCallParticipants`.
    pub fn apply_participant_edit(
        &mut self,
        member_id: PeerId,
        muted: Option<bool>,
        volume: Option<i32>,
    ) {
        if let Some(participant) = self
            .participants
            .iter_mut()
            .find(|participant| participant.peer_id == member_id)
        {
            if let Some(muted) = muted {
                participant.muted = muted;
                participant.muted_by_you = muted;
            }
            if let Some(volume) = volume {
                participant.volume = Some(volume.max(0) as u32);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CallState {
    pub one_to_one: OneToOneCallUi,
    pub groups: BTreeMap<PeerId, GroupCallRoom>,
    /// Peer whose group-call request is currently in flight, used to attach
    /// failures that do not carry a peer id.
    pub pending_group: Option<PeerId>,
    pub pending_auto_join: Option<PeerId>,
    pub no_call: BTreeSet<PeerId>,
    pub expanded_group: Option<PeerId>,
}

impl CallState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::CallUpdated { call } => {
                let new_call = self
                    .one_to_one
                    .session
                    .as_ref()
                    .is_none_or(|existing| existing.id != call.id);
                if new_call {
                    self.one_to_one.muted = false;
                    self.one_to_one.video_enabled = call.kind == CallMediaKind::Video;
                    self.one_to_one.screen_sharing = false;
                    self.one_to_one.incoming_signals.clear();
                }
                if call.state.is_terminal() {
                    self.one_to_one.screen_sharing = false;
                }
                self.one_to_one.error = None;
                self.one_to_one.session = Some(call.clone());
            }
            Event::CallSignalingData { call_id, data } => {
                if self
                    .one_to_one
                    .session
                    .as_ref()
                    .is_none_or(|session| session.id == *call_id)
                {
                    self.one_to_one
                        .incoming_signals
                        .push_back((*call_id, data.clone()));
                }
            }
            Event::CallFailed { call_id, error, .. } => {
                if call_id.is_none_or(|id| {
                    self.one_to_one
                        .session
                        .as_ref()
                        .is_some_and(|session| session.id == id)
                }) {
                    self.one_to_one.error = Some(error.to_string());
                }
            }
            Event::GroupCallLoaded {
                peer_id,
                call,
                participants,
                ..
            } => {
                self.pending_group = None;
                match call {
                    Some(info) => {
                        self.no_call.remove(peer_id);
                        let room = self.groups.entry(*peer_id).or_default();
                        room.info = Some(info.clone());
                        room.participants = participants.clone();
                        room.loading = false;
                        room.error = None;
                        if !info.active {
                            room.joined = false;
                        }
                    }
                    None => {
                        self.no_call.insert(*peer_id);
                        if self.groups.get(peer_id).is_some_and(|room| !room.joined) {
                            self.groups.remove(peer_id);
                        } else if let Some(room) = self.groups.get_mut(peer_id) {
                            room.loading = false;
                            room.error = None;
                        }
                    }
                }
            }
            Event::GroupCallUpdated { peer_id, call } => {
                if call.active {
                    self.no_call.remove(peer_id);
                } else {
                    self.no_call.insert(*peer_id);
                }
                let room = self.groups.entry(*peer_id).or_default();
                room.loading = false;
                if !call.active {
                    room.joined = false;
                    room.screen_sharing = false;
                    room.connection_params = None;
                    room.presentation_params = None;
                }
                room.info = Some(call.clone());
            }
            Event::GroupCallParticipantsUpdated {
                peer_id,
                participants,
                ..
            } => {
                let room = self.groups.entry(*peer_id).or_default();
                room.participants = participants.clone();
            }
            Event::GroupCallConnectionUpdated {
                peer_id,
                presentation,
                params,
            } => {
                let room = self.groups.entry(*peer_id).or_default();
                if *presentation {
                    if params.is_empty() {
                        room.presentation_params = None;
                        room.screen_sharing = false;
                    } else {
                        room.presentation_params = Some(params.clone());
                        room.screen_sharing = true;
                    }
                } else if params.is_empty() {
                    room.connection_params = None;
                } else {
                    room.connection_params = Some(params.clone());
                }
            }
            Event::GroupCallJoined {
                peer_id, params, ..
            } => {
                self.pending_group = None;
                let room = self.groups.entry(*peer_id).or_default();
                room.joined = true;
                room.loading = false;
                room.error = None;
                if let Some(params) = params {
                    room.connection_params = Some(params.clone());
                }
            }
            Event::GroupCallLeft { peer_id, .. } => {
                self.pending_group = None;
                if self.pending_auto_join == Some(*peer_id) {
                    self.pending_auto_join = None;
                }
                if let Some(room) = self.groups.get_mut(peer_id) {
                    room.joined = false;
                    room.muted = false;
                    room.video_enabled = false;
                    room.screen_sharing = false;
                    room.connection_params = None;
                    room.presentation_params = None;
                }
                if let Some(info) = self
                    .groups
                    .get_mut(peer_id)
                    .and_then(|room| room.info.as_mut())
                {
                    info.active = false;
                }
                if self.expanded_group == Some(*peer_id) {
                    self.expanded_group = None;
                }
            }
            Event::GroupCallFailed { error, .. } => {
                self.pending_auto_join = None;
                let peer_id = self
                    .pending_group
                    .take()
                    .or_else(|| {
                        self.groups
                            .iter()
                            .find(|(_, room)| room.loading)
                            .map(|(peer, _)| *peer)
                    })
                    .or_else(|| {
                        self.groups
                            .iter()
                            .find(|(_, room)| room.joined)
                            .map(|(peer, _)| *peer)
                    });
                if let Some(peer_id) = peer_id {
                    let room = self.groups.entry(peer_id).or_default();
                    room.loading = false;
                    room.error = Some(error.to_string());
                }
            }
            _ => {}
        }
    }

    pub fn room(&self, peer_id: PeerId) -> Option<&GroupCallRoom> {
        self.groups.get(&peer_id)
    }

    pub fn room_mut(&mut self, peer_id: PeerId) -> &mut GroupCallRoom {
        self.groups.entry(peer_id).or_default()
    }

    pub fn clear_call_error(&mut self) {
        self.one_to_one.error = None;
    }

    pub fn clear_group_error(&mut self, peer_id: PeerId) {
        if let Some(room) = self.groups.get_mut(&peer_id) {
            room.error = None;
        }
    }

    /// Record a locally detected media/transport failure for a call.
    pub fn set_call_error(&mut self, error: impl Into<String>) {
        self.one_to_one.error = Some(error.into());
    }

    pub fn set_group_error(&mut self, peer_id: PeerId, error: impl Into<String>) {
        let room = self.groups.entry(peer_id).or_default();
        room.loading = false;
        room.error = Some(error.into());
    }

    /// Drives the housekeeping tick while a call timer or in-flight request is
    /// visible.
    pub fn needs_tick(&self) -> bool {
        self.one_to_one.is_open()
            || self.pending_group.is_some()
            || self.pending_auto_join.is_some()
            || self
                .groups
                .values()
                .any(|room| room.joined || room.loading || room.is_active() || room.error.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::api::{ApiError, Event, RequestId};
    use tgx_core::model::{
        CallConnection, CallDirection, CallId, CallMediaKind, CallSession,
        CallState as CoreCallState, GroupCallInfo, GroupCallParticipant, GroupCallRef, PeerId,
    };

    fn call(id: i64, direction: CallDirection, state: CoreCallState) -> CallSession {
        CallSession {
            id: CallId(id),
            access_hash: 1,
            peer_id: PeerId(7),
            kind: CallMediaKind::Voice,
            direction,
            state,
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
                port: 443,
                username: "u".into(),
                password: "p".into(),
                turn: true,
                stun: false,
            }],
            key_fingerprint: None,
            custom_parameters: None,
        }
    }

    fn group_info() -> GroupCallInfo {
        GroupCallInfo {
            call: GroupCallRef {
                id: 44,
                access_hash: 55,
            },
            peer_id: Some(PeerId(8)),
            title: Some("Team sync".into()),
            participants_count: 3,
            join_muted: true,
            can_change_join_muted: true,
            can_start_video: true,
            record_video_active: false,
            rtmp_stream: false,
            listeners_hidden: false,
            conference: false,
            creator: false,
            messages_enabled: true,
            schedule_date: None,
            record_start_date: None,
            active: true,
            duration_secs: None,
            version: 1,
            invite_link: None,
            unmuted_video_count: None,
            unmuted_video_limit: None,
        }
    }

    #[test]
    fn incoming_call_accepts_and_ends_cleanly() {
        let mut state = CallState::new();
        state.apply_event(&Event::CallUpdated {
            call: call(1, CallDirection::Incoming, CoreCallState::Ringing),
        });
        assert!(state.one_to_one.is_incoming());
        assert_eq!(state.one_to_one.media_label(), "Voice call");
        assert_eq!(state.one_to_one.status_label(), "Incoming call");

        state.one_to_one.muted = true;
        let mut active = call(1, CallDirection::Incoming, CoreCallState::Active);
        active.started_at = Some(unix_timestamp() as i64 - 12);
        state.apply_event(&Event::CallUpdated { call: active });
        assert!(state.one_to_one.is_active());
        assert!(state.one_to_one.muted);
        assert_eq!(state.one_to_one.elapsed_label(), "00:12");

        let mut ended = call(1, CallDirection::Incoming, CoreCallState::Ended);
        ended.duration_secs = Some(40);
        state.apply_event(&Event::CallUpdated { call: ended });
        assert!(!state.one_to_one.is_open());
        assert!(!state.one_to_one.is_active());
        assert_eq!(state.one_to_one.status_label(), "Call ended");
    }

    #[test]
    fn call_signaling_roundtrips_and_queues() {
        let signal = CallSignal::Offer {
            sdp: "v=0\r\n".into(),
        };
        let encoded = signal.encode().unwrap();
        assert_eq!(CallSignal::decode(&encoded).unwrap(), signal);
        assert!(CallSignal::decode(b"not-json").is_err());

        let mut state = CallState::new();
        state.apply_event(&Event::CallSignalingData {
            call_id: CallId(2),
            data: encoded.clone(),
        });
        assert_eq!(state.one_to_one.incoming_signals.len(), 1);
        assert_eq!(
            state.one_to_one.incoming_signals.front(),
            Some(&(CallId(2), encoded))
        );

        state.apply_event(&Event::CallFailed {
            request_id: Some(RequestId(1)),
            call_id: None,
            error: ApiError::Network("signaling failed".into()),
        });
        assert_eq!(state.one_to_one.error.as_deref(), Some("signaling failed"));
    }

    #[test]
    fn group_call_lifecycle_tracks_participants_and_presentation() {
        let peer = PeerId(8);
        let mut state = CallState::new();
        state.pending_group = Some(peer);
        state.apply_event(&Event::GroupCallLoaded {
            request_id: RequestId(1),
            peer_id: peer,
            call: Some(group_info()),
            participants: vec![GroupCallParticipant {
                peer_id: PeerId(9),
                muted: false,
                left: false,
                can_self_unmute: true,
                muted_by_you: false,
                self_participant: false,
                video_joined: false,
                video_paused: false,
                screen_sharing: false,
                screen_paused: false,
                raised_hand: false,
                volume: Some(100),
                source: 0,
                date: 1,
                active_date: None,
                about: None,
            }],
        });
        assert_eq!(state.room(peer).unwrap().participants_count(), 3);
        assert!(!state.room(peer).unwrap().joined);

        state.apply_event(&Event::GroupCallJoined {
            request_id: RequestId(2),
            peer_id: peer,
            params: Some("params".into()),
        });
        state.apply_event(&Event::GroupCallConnectionUpdated {
            peer_id: peer,
            presentation: false,
            params: "remote-params".into(),
        });
        state.apply_event(&Event::GroupCallConnectionUpdated {
            peer_id: peer,
            presentation: true,
            params: "screen-params".into(),
        });
        let room = state.room(peer).unwrap();
        assert!(room.joined);
        assert!(room.screen_sharing);
        assert_eq!(room.connection_params.as_deref(), Some("remote-params"));
        assert_eq!(room.presentation_params.as_deref(), Some("screen-params"));

        state.apply_event(&Event::GroupCallParticipantsUpdated {
            peer_id: peer,
            participants: vec![GroupCallParticipant {
                peer_id: PeerId(9),
                muted: true,
                left: false,
                can_self_unmute: true,
                muted_by_you: true,
                self_participant: false,
                video_joined: false,
                video_paused: false,
                screen_sharing: false,
                screen_paused: false,
                raised_hand: false,
                volume: Some(70),
                source: 0,
                date: 2,
                active_date: None,
                about: None,
            }],
            version: 2,
        });
        state
            .room_mut(peer)
            .apply_participant_edit(PeerId(9), Some(false), Some(90));
        let participant = &state.room(peer).unwrap().participants[0];
        assert!(!participant.muted);
        assert_eq!(participant.volume, Some(90));

        state.apply_event(&Event::GroupCallLeft {
            request_id: RequestId(3),
            peer_id: peer,
        });
        let room = state.room(peer).unwrap();
        assert!(!room.joined);
        assert!(!room.screen_sharing);
        assert!(room.connection_params.is_none());
        assert!(!room.info.as_ref().unwrap().active);

        state.apply_event(&Event::GroupCallFailed {
            request_id: RequestId(4),
            error: ApiError::Network("join failed".into()),
        });
        // No pending peer and no active room; error stays unattached.
        assert!(state.room_mut(PeerId(12)).error.is_none());
    }

    #[test]
    fn group_call_connection_event_clears_presentation_on_empty_params() {
        let peer = PeerId(8);
        let mut state = CallState::new();
        state.apply_event(&Event::GroupCallLoaded {
            request_id: RequestId(1),
            peer_id: peer,
            call: Some(group_info()),
            participants: Vec::new(),
        });
        state.apply_event(&Event::GroupCallJoined {
            request_id: RequestId(2),
            peer_id: peer,
            params: None,
        });
        state.apply_event(&Event::GroupCallConnectionUpdated {
            peer_id: peer,
            presentation: true,
            params: "presentation".into(),
        });
        assert!(state.room(peer).unwrap().screen_sharing);
        state.apply_event(&Event::GroupCallConnectionUpdated {
            peer_id: peer,
            presentation: true,
            params: String::new(),
        });
        assert!(!state.room(peer).unwrap().screen_sharing);
        assert!(state.room(peer).unwrap().presentation_params.is_none());
    }
}
