//! Conversions from raw TL call constructors to normalized call models (TD-405).

use grammers_client::tl;

use crate::model::{
    CallConnection, CallDiscardReason, GroupCallInfo, GroupCallParticipant, GroupCallRef, PeerId,
};

/// Normalized Telegram `PhoneCall` constructor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPhoneCall {
    pub id: i64,
    pub access_hash: i64,
    pub admin_id: i64,
    pub participant_id: i64,
    pub date: i32,
    pub video: bool,
    pub state: RawPhoneCallState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawPhoneCallState {
    Waiting,
    Requested {
        g_a_hash: Vec<u8>,
    },
    Accepted {
        g_b: Vec<u8>,
    },
    Ready {
        g_a_or_b: Vec<u8>,
        key_fingerprint: i64,
        connections: Vec<CallConnection>,
        start_date: i32,
        p2p_allowed: bool,
        custom_parameters: Option<String>,
    },
    Discarded {
        reason: Option<CallDiscardReason>,
        duration: Option<u32>,
        need_rating: bool,
        need_debug: bool,
    },
}

/// Raw group-call connection update extracted from an `Updates` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawGroupCallConnection {
    pub presentation: bool,
    pub params: String,
}

/// Convert an incoming `updatePhoneCall` payload.
pub fn convert_phone_call(call: tl::enums::PhoneCall) -> Option<RawPhoneCall> {
    match call {
        tl::enums::PhoneCall::Empty(_) => None,
        tl::enums::PhoneCall::Waiting(call) => Some(RawPhoneCall {
            id: call.id,
            access_hash: call.access_hash,
            admin_id: call.admin_id,
            participant_id: call.participant_id,
            date: call.date,
            video: call.video,
            state: RawPhoneCallState::Waiting,
        }),
        tl::enums::PhoneCall::Requested(call) => Some(RawPhoneCall {
            id: call.id,
            access_hash: call.access_hash,
            admin_id: call.admin_id,
            participant_id: call.participant_id,
            date: call.date,
            video: call.video,
            state: RawPhoneCallState::Requested {
                g_a_hash: call.g_a_hash,
            },
        }),
        tl::enums::PhoneCall::Accepted(call) => Some(RawPhoneCall {
            id: call.id,
            access_hash: call.access_hash,
            admin_id: call.admin_id,
            participant_id: call.participant_id,
            date: call.date,
            video: call.video,
            state: RawPhoneCallState::Accepted { g_b: call.g_b },
        }),
        tl::enums::PhoneCall::Call(call) => Some(RawPhoneCall {
            id: call.id,
            access_hash: call.access_hash,
            admin_id: call.admin_id,
            participant_id: call.participant_id,
            date: call.date,
            video: call.video,
            state: RawPhoneCallState::Ready {
                g_a_or_b: call.g_a_or_b,
                key_fingerprint: call.key_fingerprint,
                connections: call
                    .connections
                    .into_iter()
                    .map(|connection| match connection {
                        tl::enums::PhoneConnection::Connection(udp) => CallConnection::Udp {
                            id: udp.id,
                            ip: udp.ip,
                            ipv6: udp.ipv6,
                            port: udp.port,
                            tcp: udp.tcp,
                            peer_tag: udp.peer_tag,
                        },
                        tl::enums::PhoneConnection::Webrtc(web_rtc) => CallConnection::WebRtc {
                            id: web_rtc.id,
                            ip: web_rtc.ip,
                            ipv6: web_rtc.ipv6,
                            port: web_rtc.port,
                            username: web_rtc.username,
                            password: web_rtc.password,
                            turn: web_rtc.turn,
                            stun: web_rtc.stun,
                        },
                    })
                    .collect(),
                start_date: call.start_date,
                p2p_allowed: call.p2p_allowed,
                custom_parameters: call.custom_parameters.map(|data| match data {
                    tl::enums::DataJson::Json(data) => data.data,
                }),
            },
        }),
        tl::enums::PhoneCall::Discarded(call) => Some(RawPhoneCall {
            id: call.id,
            access_hash: 0,
            admin_id: 0,
            participant_id: 0,
            date: 0,
            video: call.video,
            state: RawPhoneCallState::Discarded {
                reason: call.reason.map(convert_discard_reason),
                duration: call.duration.map(|duration| duration.max(0) as u32),
                need_rating: call.need_rating,
                need_debug: call.need_debug,
            },
        }),
    }
}

/// Convert a `GroupCall` constructor into normalized model data.
pub fn convert_group_call(call: tl::enums::GroupCall) -> Option<GroupCallInfo> {
    match call {
        tl::enums::GroupCall::Call(call) => Some(GroupCallInfo {
            call: GroupCallRef {
                id: call.id,
                access_hash: call.access_hash,
            },
            peer_id: None,
            title: call.title,
            participants_count: call.participants_count.max(0) as u32,
            join_muted: call.join_muted,
            can_change_join_muted: call.can_change_join_muted,
            can_start_video: call.can_start_video,
            record_video_active: call.record_video_active,
            rtmp_stream: call.rtmp_stream,
            listeners_hidden: call.listeners_hidden,
            conference: call.conference,
            creator: call.creator,
            messages_enabled: call.messages_enabled,
            schedule_date: call.schedule_date.map(i64::from),
            record_start_date: call.record_start_date.map(i64::from),
            active: true,
            duration_secs: None,
            version: call.version,
            invite_link: call.invite_link,
            unmuted_video_count: call.unmuted_video_count.map(|v| v.max(0) as u32),
            unmuted_video_limit: Some(call.unmuted_video_limit.max(0) as u32),
        }),
        tl::enums::GroupCall::Discarded(call) => Some(GroupCallInfo {
            call: GroupCallRef {
                id: call.id,
                access_hash: call.access_hash,
            },
            peer_id: None,
            title: None,
            participants_count: 0,
            join_muted: false,
            can_change_join_muted: false,
            can_start_video: false,
            record_video_active: false,
            rtmp_stream: false,
            listeners_hidden: false,
            conference: false,
            creator: false,
            messages_enabled: false,
            schedule_date: None,
            record_start_date: None,
            active: false,
            duration_secs: Some(call.duration.max(0) as u32),
            version: 0,
            invite_link: None,
            unmuted_video_count: None,
            unmuted_video_limit: None,
        }),
    }
}

/// Convert a raw group-call participant into the normalized model.
pub fn convert_group_participant(
    participant: tl::enums::GroupCallParticipant,
) -> Option<GroupCallParticipant> {
    let tl::enums::GroupCallParticipant::Participant(participant) = participant;
    let peer_id = peer_enum_id(participant.peer)?;
    let (video_paused, video_joined) = match participant.video {
        Some(tl::enums::GroupCallParticipantVideo::Video(video)) => (video.paused, true),
        None => (false, false),
    };
    let (screen_paused, screen_sharing) = match participant.presentation {
        Some(tl::enums::GroupCallParticipantVideo::Video(video)) => (video.paused, true),
        None => (false, false),
    };
    Some(GroupCallParticipant {
        peer_id,
        muted: participant.muted,
        left: participant.left,
        can_self_unmute: participant.can_self_unmute,
        muted_by_you: participant.muted_by_you,
        self_participant: participant.is_self,
        video_joined: participant.video_joined || video_joined,
        video_paused,
        screen_sharing,
        screen_paused,
        raised_hand: participant.raise_hand_rating.is_some(),
        volume: participant.volume.map(|volume| volume.max(0) as u32),
        source: participant.source,
        date: i64::from(participant.date),
        active_date: participant.active_date.map(i64::from),
        about: participant.about,
    })
}

/// Convert a raw `UpdateGroupCall` into the normalized model.
pub fn convert_update_group_call(update: tl::types::UpdateGroupCall) -> Option<GroupCallInfo> {
    convert_group_call(update.call)
}

/// Convert a raw `UpdateGroupCallParticipants` into normalized participants.
pub fn convert_group_call_participants(
    update: tl::types::UpdateGroupCallParticipants,
) -> (GroupCallRef, Vec<GroupCallParticipant>, i32) {
    let call = match update.call {
        tl::enums::InputGroupCall::Call(call) => GroupCallRef {
            id: call.id,
            access_hash: call.access_hash,
        },
        tl::enums::InputGroupCall::Slug(_) => GroupCallRef {
            id: 0,
            access_hash: 0,
        },
        tl::enums::InputGroupCall::InviteMessage(message) => GroupCallRef {
            id: i64::from(message.msg_id),
            access_hash: 0,
        },
    };
    let participants = update
        .participants
        .into_iter()
        .filter_map(convert_group_participant)
        .collect();
    (call, participants, update.version)
}

fn convert_discard_reason(reason: tl::enums::PhoneCallDiscardReason) -> CallDiscardReason {
    match reason {
        tl::enums::PhoneCallDiscardReason::Missed => CallDiscardReason::Missed,
        tl::enums::PhoneCallDiscardReason::Disconnect => CallDiscardReason::Disconnect,
        tl::enums::PhoneCallDiscardReason::Hangup => CallDiscardReason::Hangup,
        tl::enums::PhoneCallDiscardReason::Busy => CallDiscardReason::Busy,
        tl::enums::PhoneCallDiscardReason::MigrateConferenceCall(_) => CallDiscardReason::Migrate,
    }
}

pub fn peer_enum_id(peer: tl::enums::Peer) -> Option<PeerId> {
    match peer {
        tl::enums::Peer::User(peer) => Some(PeerId(peer.user_id)),
        tl::enums::Peer::Chat(peer) => Some(PeerId(peer.chat_id)),
        tl::enums::Peer::Channel(peer) => Some(PeerId(peer.channel_id)),
    }
}
