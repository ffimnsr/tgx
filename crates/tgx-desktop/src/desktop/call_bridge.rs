//! WebRTC engine bridge for one-to-one calls, group calls, and screen sharing
//! (TD-405).
//!
//! Owns GStreamer `webrtcbin` pipelines and translates their local
//! descriptions/candidates into runtime commands while feeding remote
//! signaling back into the pipelines.

use std::collections::VecDeque;

use tgx_core::api::Command;
use tgx_core::model::{CallConnection, CallId, CallSession, CallState as CoreCallState, PeerId};
use tgx_desktop::calls::{CallSignal, CallState};
use tgx_desktop::media::{
    build_group_answer_sdp, build_group_join_params, parse_remote_group_params, RtcConnectionState,
    RtcEvent, RtcSdpKind, WebRtcConfig, WebRtcEngine,
};

const MAX_PENDING_SIGNALS: usize = 64;

struct CallEngine {
    call_id: CallId,
    engine: WebRtcEngine,
    offerer: bool,
    remote_set: bool,
    pending_ice: Vec<(u32, String)>,
}

struct GroupEngine {
    peer_id: PeerId,
    engine: WebRtcEngine,
    local_offer: Option<String>,
    join_sent: bool,
    remote_set: bool,
    applied_params: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GroupIntent {
    peer_id: PeerId,
    muted: bool,
}

#[derive(Default)]
pub(crate) struct CallRtcBridge {
    call: Option<CallEngine>,
    group: Option<GroupEngine>,
    presentation: Option<GroupEngine>,
    group_intent: Option<GroupIntent>,
    presentation_intent: Option<PeerId>,
    pending_call_signals: VecDeque<(CallId, CallSignal)>,
    group_muted: bool,
}

impl CallRtcBridge {
    pub(crate) fn sync(&mut self, calls: &mut CallState) -> Vec<Command> {
        let mut commands = Vec::new();
        self.sync_one_to_one(calls, &mut commands);
        self.sync_group(calls, &mut commands);
        commands
    }

    pub(crate) fn begin_group_join(
        &mut self,
        calls: &mut CallState,
        peer_id: PeerId,
        muted: bool,
    ) -> Result<(), String> {
        self.reset_group_engines();
        calls.pending_auto_join = None;
        let engine = WebRtcEngine::new(WebRtcConfig {
            offerer: true,
            audio: true,
            video: false,
            screen: false,
            ..WebRtcConfig::default()
        })?;
        engine.create_offer();
        self.group = Some(GroupEngine {
            peer_id,
            engine,
            local_offer: None,
            join_sent: false,
            remote_set: false,
            applied_params: None,
        });
        self.group_intent = Some(GroupIntent { peer_id, muted });
        self.group_muted = muted;
        let room = calls.room_mut(peer_id);
        room.loading = true;
        room.error = None;
        room.muted = muted;
        calls.pending_group = Some(peer_id);
        Ok(())
    }

    pub(crate) fn begin_presentation(
        &mut self,
        calls: &mut CallState,
        peer_id: PeerId,
    ) -> Result<(), String> {
        self.presentation = None;
        self.presentation_intent = None;
        let engine = WebRtcEngine::new(WebRtcConfig {
            offerer: true,
            audio: false,
            video: false,
            screen: true,
            ..WebRtcConfig::default()
        })?;
        engine.create_offer();
        self.presentation = Some(GroupEngine {
            peer_id,
            engine,
            local_offer: None,
            join_sent: false,
            remote_set: false,
            applied_params: None,
        });
        self.presentation_intent = Some(peer_id);
        calls.room_mut(peer_id).error = None;
        Ok(())
    }

    pub(crate) fn stop_presentation(&mut self) {
        self.presentation = None;
        self.presentation_intent = None;
    }

    pub(crate) fn leave_group(&mut self) {
        self.reset_group_engines();
    }

    pub(crate) fn set_group_muted(&mut self, muted: bool) {
        self.group_muted = muted;
        if let Some(intent) = self.group_intent.as_mut() {
            intent.muted = muted;
        }
    }

    pub(crate) fn clear_one_to_one(&mut self) {
        self.call = None;
        self.pending_call_signals.clear();
    }

    fn reset_group_engines(&mut self) {
        self.group = None;
        self.presentation = None;
        self.group_intent = None;
        self.presentation_intent = None;
    }

    fn sync_one_to_one(&mut self, calls: &mut CallState, commands: &mut Vec<Command>) {
        while let Some((call_id, data)) = calls.one_to_one.incoming_signals.pop_front() {
            match CallSignal::decode(&data) {
                Ok(signal) => {
                    if self.pending_call_signals.len() < MAX_PENDING_SIGNALS {
                        self.pending_call_signals.push_back((call_id, signal));
                    }
                }
                Err(error) => calls.set_call_error(error),
            }
        }

        let session = calls.one_to_one.open_session().cloned();
        let Some(session) = session else {
            self.call = None;
            self.pending_call_signals.clear();
            return;
        };

        if self
            .call
            .as_ref()
            .is_some_and(|engine| engine.call_id != session.id)
        {
            self.call = None;
            self.pending_call_signals
                .retain(|(call_id, _)| *call_id == session.id);
        }

        if session.state.is_terminal() {
            self.call = None;
            self.pending_call_signals.clear();
            return;
        }

        if session.state == CoreCallState::Active && self.call.is_none() {
            let offerer = session.direction == tgx_core::model::CallDirection::Outgoing;
            let (stun, turn) = connection_servers(&session);
            let config = WebRtcConfig {
                stun_server: stun,
                turn_server: turn,
                audio: true,
                video: calls.one_to_one.video_enabled && !calls.one_to_one.screen_sharing,
                screen: calls.one_to_one.screen_sharing,
                offerer,
            };
            match WebRtcEngine::new(config) {
                Ok(engine) => {
                    engine.set_muted(calls.one_to_one.muted);
                    if offerer {
                        engine.create_offer();
                    }
                    self.call = Some(CallEngine {
                        call_id: session.id,
                        engine,
                        offerer,
                        remote_set: false,
                        pending_ice: Vec::new(),
                    });
                }
                Err(error) => calls.set_call_error(error),
            }
        }

        if let Some(engine) = self.call.as_mut() {
            engine.engine.set_muted(calls.one_to_one.muted);
            engine.engine.set_video_enabled(
                calls.one_to_one.video_enabled && !calls.one_to_one.screen_sharing,
            );
            engine
                .engine
                .set_screen_share(calls.one_to_one.screen_sharing);

            let mut remaining = VecDeque::new();
            while let Some((call_id, signal)) = self.pending_call_signals.pop_front() {
                if call_id == engine.call_id {
                    apply_call_signal(engine, signal, calls);
                } else {
                    remaining.push_back((call_id, signal));
                }
            }
            self.pending_call_signals = remaining;

            let events = engine.engine.poll();
            for event in events {
                handle_call_engine_event(engine, event, calls, commands);
            }
        }
    }

    fn sync_group(&mut self, calls: &mut CallState, commands: &mut Vec<Command>) {
        // Drop an in-flight join when the room failed or was ended remotely.
        if let Some(intent) = self.group_intent {
            let should_drop = calls.room(intent.peer_id).is_some_and(|room| {
                let inactive = room.info.as_ref().is_some_and(|info| !info.active);
                !room.joined && !room.loading && (inactive || room.error.is_some())
            });
            if should_drop {
                self.group_intent = None;
                self.group = None;
            }
        }

        if let Some(peer_id) = calls.pending_auto_join {
            let ready = calls
                .room(peer_id)
                .is_some_and(|room| room.is_active() && !room.joined);
            if ready && self.group.is_none() && self.group_intent.is_none() {
                let muted = calls
                    .room(peer_id)
                    .map(|room| room.join_muted())
                    .unwrap_or(false);
                calls.pending_auto_join = None;
                if let Err(error) = self.begin_group_join(calls, peer_id, muted) {
                    calls.set_group_error(peer_id, error);
                }
            } else if calls.room(peer_id).is_none() && self.group_intent.is_none() {
                calls.pending_auto_join = None;
            }
        }

        if let Some(intent) = self.group_intent {
            self.group_muted = intent.muted;
            let needs_engine = self
                .group
                .as_ref()
                .is_none_or(|group| group.peer_id != intent.peer_id);
            if needs_engine {
                self.group = None;
                match WebRtcEngine::new(WebRtcConfig {
                    offerer: true,
                    audio: true,
                    video: false,
                    screen: false,
                    ..WebRtcConfig::default()
                }) {
                    Ok(engine) => {
                        engine.create_offer();
                        self.group = Some(GroupEngine {
                            peer_id: intent.peer_id,
                            engine,
                            local_offer: None,
                            join_sent: false,
                            remote_set: false,
                            applied_params: None,
                        });
                    }
                    Err(error) => {
                        calls.set_group_error(intent.peer_id, error);
                        self.group_intent = None;
                    }
                }
            }
        }

        if self.group_intent.is_none() {
            if let Some(group) = self.group.as_ref() {
                let joined = calls.room(group.peer_id).is_some_and(|room| room.joined);
                if !joined {
                    self.group = None;
                }
            }
        }

        if let Some(group) = self.group.as_mut() {
            group.engine.set_muted(self.group_muted);
            group.engine.set_video_enabled(
                calls
                    .room(group.peer_id)
                    .is_some_and(|room| room.video_enabled),
            );
            let events = group.engine.poll();
            for event in events {
                handle_group_engine_event(group, event, self.group_intent, calls, commands);
            }
            if let Some(room) = calls.room(group.peer_id) {
                if room.joined {
                    if let Some(params) = room.connection_params.clone() {
                        if group.applied_params.as_deref() != Some(params.as_str()) {
                            apply_group_remote(group, &params, calls);
                        }
                    }
                }
            }
        }

        if self.presentation_intent.is_some() {
            if self.presentation.is_none() {
                let peer_id = self.presentation_intent.unwrap_or(PeerId(0));
                match WebRtcEngine::new(WebRtcConfig {
                    offerer: true,
                    audio: false,
                    video: false,
                    screen: true,
                    ..WebRtcConfig::default()
                }) {
                    Ok(engine) => {
                        engine.create_offer();
                        self.presentation = Some(GroupEngine {
                            peer_id,
                            engine,
                            local_offer: None,
                            join_sent: false,
                            remote_set: false,
                            applied_params: None,
                        });
                    }
                    Err(error) => {
                        calls.set_group_error(peer_id, error);
                        self.presentation_intent = None;
                    }
                }
            }
            if let Some(group) = self.presentation.as_mut() {
                let events = group.engine.poll();
                for event in events {
                    handle_presentation_event(group, event, calls, commands);
                }
                if let Some(room) = calls.room(group.peer_id) {
                    if room.joined {
                        if let Some(params) = room.presentation_params.clone() {
                            if group.applied_params.as_deref() != Some(params.as_str()) {
                                apply_group_remote(group, &params, calls);
                            }
                        }
                    }
                }
            }
        } else {
            self.presentation = None;
        }
    }
}

fn handle_call_engine_event(
    engine: &mut CallEngine,
    event: RtcEvent,
    calls: &mut CallState,
    commands: &mut Vec<Command>,
) {
    match event {
        RtcEvent::LocalDescription { kind, sdp } => {
            let signal = match kind {
                RtcSdpKind::Offer => CallSignal::Offer { sdp },
                RtcSdpKind::Answer => CallSignal::Answer { sdp },
                RtcSdpKind::PrAnswer | RtcSdpKind::Rollback => return,
            };
            if let Ok(data) = signal.encode() {
                commands.push(Command::SendCallSignaling {
                    call_id: engine.call_id,
                    data,
                });
            }
        }
        RtcEvent::LocalCandidate { mline, candidate } => {
            if let Ok(data) = (CallSignal::Ice { mline, candidate }).encode() {
                commands.push(Command::SendCallSignaling {
                    call_id: engine.call_id,
                    data,
                });
            }
        }
        RtcEvent::ConnectionState(state) => match state {
            RtcConnectionState::Failed => {
                calls.set_call_error("Call connection failed");
            }
            RtcConnectionState::Connected => calls.clear_call_error(),
            RtcConnectionState::New
            | RtcConnectionState::Connecting
            | RtcConnectionState::Disconnected
            | RtcConnectionState::Closed => {}
        },
        RtcEvent::Error(error) => calls.set_call_error(error),
    }
}

fn apply_call_signal(engine: &mut CallEngine, signal: CallSignal, calls: &mut CallState) {
    match signal {
        CallSignal::Offer { sdp } => {
            if let Err(error) = engine
                .engine
                .set_remote_description(RtcSdpKind::Offer, &sdp)
            {
                calls.set_call_error(error);
                return;
            }
            engine.remote_set = true;
            flush_call_ice(engine, calls);
        }
        CallSignal::Answer { sdp } => {
            if !engine.offerer {
                return;
            }
            if let Err(error) = engine
                .engine
                .set_remote_description(RtcSdpKind::Answer, &sdp)
            {
                calls.set_call_error(error);
                return;
            }
            engine.remote_set = true;
            flush_call_ice(engine, calls);
        }
        CallSignal::Ice { mline, candidate } => {
            if engine.remote_set {
                if let Err(error) = engine.engine.add_remote_candidate(mline, &candidate) {
                    calls.set_call_error(error);
                }
            } else {
                engine.pending_ice.push((mline, candidate));
            }
        }
    }
}

fn flush_call_ice(engine: &mut CallEngine, calls: &mut CallState) {
    let pending = std::mem::take(&mut engine.pending_ice);
    for (mline, candidate) in pending {
        if let Err(error) = engine.engine.add_remote_candidate(mline, &candidate) {
            calls.set_call_error(error);
        }
    }
}

fn handle_group_engine_event(
    group: &mut GroupEngine,
    event: RtcEvent,
    intent: Option<GroupIntent>,
    calls: &mut CallState,
    commands: &mut Vec<Command>,
) {
    match event {
        RtcEvent::LocalDescription { kind, sdp } => {
            if kind == RtcSdpKind::Offer {
                group.local_offer = Some(sdp.clone());
                if let Some(intent) = intent.filter(|intent| intent.peer_id == group.peer_id) {
                    match build_group_join_params(&sdp) {
                        Ok(params) => {
                            if !group.join_sent
                                || calls.room(group.peer_id).is_some_and(|room| room.joined)
                            {
                                commands.push(Command::JoinGroupCall {
                                    peer_id: group.peer_id,
                                    muted: intent.muted,
                                    params,
                                });
                            }
                            group.join_sent = true;
                        }
                        Err(error) => calls.set_group_error(group.peer_id, error),
                    }
                }
            }
        }
        RtcEvent::LocalCandidate { .. } => {}
        RtcEvent::ConnectionState(RtcConnectionState::Failed) => {
            calls.set_group_error(group.peer_id, "Group call connection failed");
        }
        RtcEvent::ConnectionState(_) => {}
        RtcEvent::Error(error) => calls.set_group_error(group.peer_id, error),
    }
}

fn handle_presentation_event(
    group: &mut GroupEngine,
    event: RtcEvent,
    calls: &mut CallState,
    commands: &mut Vec<Command>,
) {
    match event {
        RtcEvent::LocalDescription { kind, sdp } => {
            if kind == RtcSdpKind::Offer {
                group.local_offer = Some(sdp.clone());
                if !group.join_sent {
                    match build_group_join_params(&sdp) {
                        Ok(params) => {
                            commands.push(Command::SetGroupCallScreenShare {
                                peer_id: group.peer_id,
                                enabled: true,
                                params,
                            });
                            group.join_sent = true;
                        }
                        Err(error) => calls.set_group_error(group.peer_id, error),
                    }
                }
            }
        }
        RtcEvent::LocalCandidate { .. } => {}
        RtcEvent::ConnectionState(RtcConnectionState::Failed) => {
            calls.set_group_error(group.peer_id, "Screen share connection failed");
        }
        RtcEvent::ConnectionState(_) => {}
        RtcEvent::Error(error) => calls.set_group_error(group.peer_id, error),
    }
}

fn apply_group_remote(group: &mut GroupEngine, params: &str, calls: &mut CallState) {
    let Some(local_offer) = group.local_offer.clone() else {
        return;
    };
    match build_group_answer_sdp(&local_offer, params) {
        Ok(sdp) => {
            if let Err(error) = group
                .engine
                .set_remote_description(RtcSdpKind::Answer, &sdp)
            {
                calls.set_group_error(group.peer_id, error);
                return;
            }
            group.remote_set = true;
            group.applied_params = Some(params.to_string());
            if let Ok(remote) = parse_remote_group_params(params) {
                for candidate in remote.candidates {
                    let _ = group.engine.add_remote_candidate(0, &candidate);
                }
            }
        }
        Err(error) => calls.set_group_error(group.peer_id, error),
    }
}

fn connection_servers(session: &CallSession) -> (Option<String>, Option<String>) {
    let mut stun = None;
    let mut turn = None;
    for connection in &session.connections {
        let CallConnection::WebRtc {
            ip,
            ipv6,
            port,
            username,
            password,
            turn: is_turn,
            stun: is_stun,
            ..
        } = connection
        else {
            continue;
        };
        let host = if !ip.is_empty() {
            ip.clone()
        } else {
            ipv6.clone()
        };
        if host.is_empty() {
            continue;
        }
        let address = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host
        };
        let address = if *port > 0 {
            format!("{address}:{port}")
        } else {
            address
        };
        if *is_turn && turn.is_none() && !username.is_empty() {
            turn = Some(format!("turn://{}:{}@{}", username, password, address));
        } else if *is_stun && stun.is_none() {
            stun = Some(format!("stun://{address}"));
        }
    }
    (stun, turn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{
        CallDirection, CallDiscardReason, CallMediaKind, CallSession, CallState as CoreCallState,
    };

    fn session_with(
        connections: Vec<CallConnection>,
        direction: CallDirection,
        state: CoreCallState,
    ) -> CallSession {
        CallSession {
            id: CallId(1),
            access_hash: 1,
            peer_id: PeerId(2),
            kind: CallMediaKind::Voice,
            direction,
            state,
            created_at: 1,
            started_at: None,
            ended_at: None,
            duration_secs: None,
            discard_reason: None::<CallDiscardReason>,
            p2p_allowed: false,
            connections,
            key_fingerprint: None,
            custom_parameters: None,
        }
    }

    #[test]
    fn connection_servers_prefers_first_stun_and_turn() {
        let session = session_with(
            vec![
                CallConnection::WebRtc {
                    id: 1,
                    ip: "stun.example".into(),
                    ipv6: String::new(),
                    port: 3478,
                    username: String::new(),
                    password: String::new(),
                    turn: false,
                    stun: true,
                },
                CallConnection::WebRtc {
                    id: 2,
                    ip: "2001:db8::1".into(),
                    ipv6: String::new(),
                    port: 443,
                    username: "user".into(),
                    password: "pass".into(),
                    turn: true,
                    stun: false,
                },
            ],
            CallDirection::Outgoing,
            CoreCallState::Requesting,
        );
        let (stun, turn) = connection_servers(&session);
        assert_eq!(stun.as_deref(), Some("stun://stun.example:3478"));
        assert_eq!(turn.as_deref(), Some("turn://user:pass@[2001:db8::1]:443"));
    }

    #[test]
    fn sync_clears_engine_for_terminal_call() {
        let mut calls = CallState::new();
        let mut ended = session_with(Vec::new(), CallDirection::Outgoing, CoreCallState::Ended);
        ended.ended_at = Some(2);
        calls.one_to_one.session = Some(ended);
        let mut bridge = CallRtcBridge::default();
        assert!(bridge.sync(&mut calls).is_empty());
        assert!(bridge.call.is_none());
    }
}
