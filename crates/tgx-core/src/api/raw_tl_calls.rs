//! Raw TL adapters for one-to-one calls and group calls (TD-405).

use anyhow::{anyhow, Context, Result};
use grammers_client::peer::Peer as GrammersPeer;
use grammers_client::tl;
use grammers_client::Client;
use grammers_session::types::{PeerKind, PeerRef};
use std::time::Duration;

use crate::model::{
    CallDiscardReason, CallProtocol, GroupCallInfo, GroupCallParticipant, GroupCallParticipantEdit,
    GroupCallRef,
};
use crate::timeout::run_request;

/// Id/access-hash pair for a one-to-one `inputPhoneCall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneCallRef {
    pub id: i64,
    pub access_hash: i64,
}

pub use super::raw_tl_call_convert::{
    convert_group_call, convert_group_call_participants, convert_group_participant,
    convert_phone_call, convert_update_group_call, peer_enum_id, RawGroupCallConnection,
    RawPhoneCall, RawPhoneCallState,
};

/// Ref returned by `phone.getCallConfig` (`DataJSON`).
pub async fn get_call_config(client: &Client, timeout: Option<Duration>) -> Result<String> {
    let response = run_request(
        timeout,
        "Call config request timed out",
        client.invoke(&tl::functions::phone::GetCallConfig {}),
    )
    .await
    .context("Failed to fetch call config")??;
    match response {
        tl::enums::DataJson::Json(data) => Ok(data.data),
    }
}

/// Initiate a one-to-one call with the supplied `g_a_hash`.
pub async fn request_call(
    client: &Client,
    peer_ref: PeerRef,
    video: bool,
    random_id: i32,
    g_a_hash: Vec<u8>,
    protocol: &CallProtocol,
    timeout: Option<Duration>,
) -> Result<RawPhoneCall> {
    let response = run_request(
        timeout,
        "Call request timed out",
        client.invoke(&tl::functions::phone::RequestCall {
            video,
            user_id: peer_ref.into(),
            random_id,
            g_a_hash,
            protocol: protocol_to_tl(protocol),
        }),
    )
    .await
    .context("Failed to request call")??;
    let tl::enums::phone::PhoneCall::Call(wrapper) = response;
    convert_phone_call(wrapper.phone_call)
        .ok_or_else(|| anyhow!("call request returned an empty call"))
}

/// Accept an incoming call with the callee's `g_b`.
pub async fn accept_call(
    client: &Client,
    id: i64,
    access_hash: i64,
    g_b: Vec<u8>,
    protocol: &CallProtocol,
    timeout: Option<Duration>,
) -> Result<RawPhoneCall> {
    let response = run_request(
        timeout,
        "Call accept timed out",
        client.invoke(&tl::functions::phone::AcceptCall {
            peer: input_phone_call(id, access_hash),
            g_b,
            protocol: protocol_to_tl(protocol),
        }),
    )
    .await
    .context("Failed to accept call")??;
    let tl::enums::phone::PhoneCall::Call(wrapper) = response;
    convert_phone_call(wrapper.phone_call).ok_or_else(|| anyhow!("call accept returned empty"))
}

/// Confirm a one-to-one call with our public `g_a` and key fingerprint.
pub async fn confirm_call(
    client: &Client,
    id: i64,
    access_hash: i64,
    g_a: Vec<u8>,
    key_fingerprint: i64,
    protocol: &CallProtocol,
    timeout: Option<Duration>,
) -> Result<RawPhoneCall> {
    let response = run_request(
        timeout,
        "Call confirm timed out",
        client.invoke(&tl::functions::phone::ConfirmCall {
            peer: input_phone_call(id, access_hash),
            g_a,
            key_fingerprint,
            protocol: protocol_to_tl(protocol),
        }),
    )
    .await
    .context("Failed to confirm call")??;
    let tl::enums::phone::PhoneCall::Call(wrapper) = response;
    convert_phone_call(wrapper.phone_call).ok_or_else(|| anyhow!("call confirm returned empty"))
}

/// Notify the server that an incoming call was received.
pub async fn received_call(
    client: &Client,
    id: i64,
    access_hash: i64,
    timeout: Option<Duration>,
) -> Result<bool> {
    let response = run_request(
        timeout,
        "Received call acknowledgment timed out",
        client.invoke(&tl::functions::phone::ReceivedCall {
            peer: input_phone_call(id, access_hash),
        }),
    )
    .await
    .context("Failed to acknowledge incoming call")??;
    Ok(response)
}

/// Hang up or decline a call.
pub async fn discard_call(
    client: &Client,
    call: PhoneCallRef,
    video: bool,
    duration: i32,
    reason: CallDiscardReason,
    connection_id: i64,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Call discard timed out",
        client.invoke(&tl::functions::phone::DiscardCall {
            video,
            peer: input_phone_call(call.id, call.access_hash),
            duration,
            reason: discard_reason_to_tl(reason),
            connection_id,
        }),
    )
    .await
    .context("Failed to discard call")??;
    Ok(())
}

/// Send opaque WebRTC offer/answer/ICE signaling to the call peer.
pub async fn send_signaling_data(
    client: &Client,
    id: i64,
    access_hash: i64,
    data: Vec<u8>,
    timeout: Option<Duration>,
) -> Result<bool> {
    let accepted = run_request(
        timeout,
        "Call signaling request timed out",
        client.invoke(&tl::functions::phone::SendSignalingData {
            peer: input_phone_call(id, access_hash),
            data,
        }),
    )
    .await
    .context("Failed to send call signaling data")??;
    Ok(accepted)
}

/// Resolve the active group call attached to a chat, if any.
pub async fn get_chat_call_ref(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<Option<GroupCallRef>> {
    let response = match peer_ref.id.kind() {
        PeerKind::Channel => run_request(
            timeout,
            "Full channel request timed out",
            client.invoke(&tl::functions::channels::GetFullChannel {
                channel: peer_ref.into(),
            }),
        )
        .await
        .context("Failed to fetch full channel")??,
        _ => run_request(
            timeout,
            "Full chat request timed out",
            client.invoke(&tl::functions::messages::GetFullChat {
                chat_id: peer_ref.id.bare_id().unwrap_or_default(),
            }),
        )
        .await
        .context("Failed to fetch full chat")??,
    };
    let tl::enums::messages::ChatFull::Full(wrapper) = response;
    let call = match wrapper.full_chat {
        tl::enums::ChatFull::Full(full) => full.call,
        tl::enums::ChatFull::ChannelFull(full) => full.call,
        tl::enums::ChatFull::CommunityFull(_) => None,
    };
    Ok(call.and_then(|call| match call {
        tl::enums::InputGroupCall::Call(call) => Some(GroupCallRef {
            id: call.id,
            access_hash: call.access_hash,
        }),
        _ => None,
    }))
}

/// Fetch group-call metadata and the first page of participants.
pub async fn get_group_call(
    client: &Client,
    peer_ref: PeerRef,
    timeout: Option<Duration>,
) -> Result<Option<(GroupCallInfo, Vec<GroupCallParticipant>)>> {
    let Some(call_ref) = get_chat_call_ref(client, peer_ref, timeout).await? else {
        return Ok(None);
    };
    let response = run_request(
        timeout,
        "Group call request timed out",
        client.invoke(&tl::functions::phone::GetGroupCall {
            call: input_group_call(call_ref),
            limit: 100,
        }),
    )
    .await
    .context("Failed to fetch group call")??;
    let tl::enums::phone::GroupCall::Call(wrapper) = response;
    let info =
        convert_group_call(wrapper.call).ok_or_else(|| anyhow!("group call response was empty"))?;
    let participants = wrapper
        .participants
        .into_iter()
        .filter_map(convert_group_participant)
        .collect();
    Ok(Some((info, participants)))
}

/// Start a group call in a group/supergroup chat.
pub async fn create_group_call(
    client: &Client,
    peer_ref: PeerRef,
    random_id: i32,
    title: Option<String>,
    timeout: Option<Duration>,
) -> Result<Option<(GroupCallInfo, Vec<GroupCallParticipant>)>> {
    let response = run_request(
        timeout,
        "Create group call timed out",
        client.invoke(&tl::functions::phone::CreateGroupCall {
            rtmp_stream: false,
            peer: peer_ref.into(),
            random_id,
            title,
            schedule_date: None,
        }),
    )
    .await
    .context("Failed to start group call")??;
    let (call, _connection) = extract_group_call_updates(response);
    let Some(call) = call else {
        return get_group_call(client, peer_ref, timeout).await;
    };
    let path_ref = GroupCallRef {
        id: call.call.id,
        access_hash: call.call.access_hash,
    };
    let response = run_request(
        timeout,
        "Group call request timed out",
        client.invoke(&tl::functions::phone::GetGroupCall {
            call: input_group_call(path_ref),
            limit: 100,
        }),
    )
    .await
    .context("Failed to fetch created group call")??;
    let tl::enums::phone::GroupCall::Call(wrapper) = response;
    let info = convert_group_call(wrapper.call).unwrap_or(call);
    let participants = wrapper
        .participants
        .into_iter()
        .filter_map(convert_group_participant)
        .collect();
    Ok(Some((info, participants)))
}

/// Join a group call with initial WebRTC params generated locally.
pub async fn join_group_call(
    client: &Client,
    call_ref: GroupCallRef,
    muted: bool,
    params: String,
    timeout: Option<Duration>,
) -> Result<Option<RawGroupCallConnection>> {
    let response = run_request(
        timeout,
        "Join group call timed out",
        client.invoke(&tl::functions::phone::JoinGroupCall {
            muted,
            video_stopped: false,
            call: input_group_call(call_ref),
            join_as: tl::enums::InputPeer::PeerSelf,
            invite_hash: None,
            public_key: None,
            block: None,
            params: data_json(params),
        }),
    )
    .await
    .context("Failed to join group call")??;
    let (_call, connection) = extract_group_call_updates(response);
    Ok(connection)
}

pub async fn leave_group_call(
    client: &Client,
    call_ref: GroupCallRef,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Leave group call timed out",
        client.invoke(&tl::functions::phone::LeaveGroupCall {
            call: input_group_call(call_ref),
            source: 0,
        }),
    )
    .await
    .context("Failed to leave group call")??;
    Ok(())
}

pub async fn discard_group_call(
    client: &Client,
    call_ref: GroupCallRef,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Discard group call timed out",
        client.invoke(&tl::functions::phone::DiscardGroupCall {
            call: input_group_call(call_ref),
        }),
    )
    .await
    .context("Failed to end group call")??;
    Ok(())
}

pub async fn invite_to_group_call(
    client: &Client,
    call_ref: GroupCallRef,
    members: Vec<PeerRef>,
    timeout: Option<Duration>,
) -> Result<()> {
    let users: Vec<tl::enums::InputUser> = members
        .into_iter()
        .map(tl::enums::InputUser::from)
        .filter(|user| !matches!(user, tl::enums::InputUser::Empty))
        .collect();
    if users.is_empty() {
        return Ok(());
    }
    run_request(
        timeout,
        "Invite to group call timed out",
        client.invoke(&tl::functions::phone::InviteToGroupCall {
            call: input_group_call(call_ref),
            users,
        }),
    )
    .await
    .context("Failed to invite members to group call")??;
    Ok(())
}

pub async fn edit_group_call_participant(
    client: &Client,
    call_ref: GroupCallRef,
    participant: PeerRef,
    edit: GroupCallParticipantEdit,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Edit group call participant timed out",
        client.invoke(&tl::functions::phone::EditGroupCallParticipant {
            call: input_group_call(call_ref),
            participant: participant.into(),
            muted: edit.muted,
            volume: edit.volume,
            raise_hand: edit.raise_hand,
            video_stopped: edit.video_stopped,
            video_paused: edit.video_paused,
            presentation_paused: edit.presentation_paused,
        }),
    )
    .await
    .context("Failed to update group call participant")??;
    Ok(())
}

pub async fn toggle_group_call_settings(
    client: &Client,
    call_ref: GroupCallRef,
    join_muted: Option<bool>,
    messages_enabled: Option<bool>,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Toggle group call settings timed out",
        client.invoke(&tl::functions::phone::ToggleGroupCallSettings {
            reset_invite_hash: false,
            call: input_group_call(call_ref),
            join_muted,
            messages_enabled,
            send_paid_messages_stars: None,
        }),
    )
    .await
    .context("Failed to update group call settings")??;
    Ok(())
}

pub async fn join_group_call_presentation(
    client: &Client,
    call_ref: GroupCallRef,
    params: String,
    timeout: Option<Duration>,
) -> Result<Option<RawGroupCallConnection>> {
    let response = run_request(
        timeout,
        "Join group call presentation timed out",
        client.invoke(&tl::functions::phone::JoinGroupCallPresentation {
            call: input_group_call(call_ref),
            params: data_json(params),
        }),
    )
    .await
    .context("Failed to join group call presentation")??;
    let (_call, connection) = extract_group_call_updates(response);
    Ok(connection)
}

pub async fn leave_group_call_presentation(
    client: &Client,
    call_ref: GroupCallRef,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Leave group call presentation timed out",
        client.invoke(&tl::functions::phone::LeaveGroupCallPresentation {
            call: input_group_call(call_ref),
        }),
    )
    .await
    .context("Failed to leave group call presentation")??;
    Ok(())
}

pub async fn toggle_group_call_record(
    client: &Client,
    call_ref: GroupCallRef,
    start: bool,
    video: bool,
    title: Option<String>,
    timeout: Option<Duration>,
) -> Result<()> {
    run_request(
        timeout,
        "Toggle group call recording timed out",
        client.invoke(&tl::functions::phone::ToggleGroupCallRecord {
            start,
            video,
            call: input_group_call(call_ref),
            title,
            video_portrait: None,
        }),
    )
    .await
    .context("Failed to toggle group call recording")??;
    Ok(())
}

fn extract_group_call_updates(
    updates: tl::enums::Updates,
) -> (Option<GroupCallInfo>, Option<RawGroupCallConnection>) {
    let mut call = None;
    let mut connection = None;
    for update in updates_updates_list(updates) {
        match update {
            tl::enums::Update::GroupCall(update) => {
                call = convert_update_group_call(update);
            }
            tl::enums::Update::GroupCallConnection(update) => {
                let tl::enums::DataJson::Json(data) = update.params;
                connection = Some(RawGroupCallConnection {
                    presentation: update.presentation,
                    params: data.data,
                });
            }
            _ => {}
        }
    }
    (call, connection)
}

fn updates_updates_list(updates: tl::enums::Updates) -> Vec<tl::enums::Update> {
    match updates {
        tl::enums::Updates::Updates(updates) => updates.updates,
        tl::enums::Updates::Combined(updates) => updates.updates,
        tl::enums::Updates::UpdateShort(update) => vec![update.update],
        _ => Vec::new(),
    }
}

fn input_phone_call(id: i64, access_hash: i64) -> tl::enums::InputPhoneCall {
    tl::enums::InputPhoneCall::Call(tl::types::InputPhoneCall { id, access_hash })
}

fn input_group_call(call: GroupCallRef) -> tl::enums::InputGroupCall {
    tl::enums::InputGroupCall::Call(tl::types::InputGroupCall {
        id: call.id,
        access_hash: call.access_hash,
    })
}

fn data_json(data: String) -> tl::enums::DataJson {
    tl::enums::DataJson::Json(tl::types::DataJson { data })
}

fn protocol_to_tl(protocol: &CallProtocol) -> tl::enums::PhoneCallProtocol {
    tl::enums::PhoneCallProtocol::Protocol(tl::types::PhoneCallProtocol {
        udp_p2p: protocol.udp_p2p,
        udp_reflector: protocol.udp_reflector,
        min_layer: protocol.min_layer,
        max_layer: protocol.max_layer,
        library_versions: protocol.library_versions.clone(),
    })
}

fn discard_reason_to_tl(reason: CallDiscardReason) -> tl::enums::PhoneCallDiscardReason {
    use tl::enums::PhoneCallDiscardReason as R;
    match reason {
        CallDiscardReason::Missed => R::Missed,
        CallDiscardReason::Disconnect => R::Disconnect,
        CallDiscardReason::Hangup => R::Hangup,
        CallDiscardReason::Busy => R::Busy,
        CallDiscardReason::Migrate => {
            R::MigrateConferenceCall(tl::types::PhoneCallDiscardReasonMigrateConferenceCall {
                slug: String::new(),
            })
        }
    }
}

/// Best-effort resolution used by tests and runtime presentation helpers.
pub fn peer_ref_user_id(peer: &GrammersPeer) -> Option<i64> {
    match peer {
        GrammersPeer::User(user) => Some(user.id().bare_id().unwrap_or_default()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CallConnection, PeerId};

    #[test]
    fn phone_call_conversion_maps_connections_and_reason() {
        let raw = tl::enums::PhoneCall::Call(tl::types::PhoneCall {
            p2p_allowed: true,
            video: true,
            conference_supported: true,
            id: 9,
            access_hash: 11,
            date: 100,
            admin_id: 1,
            participant_id: 2,
            g_a_or_b: vec![1, 2, 3],
            key_fingerprint: 77,
            protocol: protocol_to_tl(&CallProtocol::default()),
            connections: vec![tl::enums::PhoneConnection::Webrtc(
                tl::types::PhoneConnectionWebrtc {
                    turn: true,
                    stun: false,
                    id: 3,
                    ip: "127.0.0.1".into(),
                    ipv6: "::1".into(),
                    port: 443,
                    username: "u".into(),
                    password: "p".into(),
                },
            )],
            start_date: 120,
            custom_parameters: Some(data_json("{}".into())),
        });
        let converted = convert_phone_call(raw).unwrap();
        assert_eq!(converted.id, 9);
        assert!(converted.video);
        match converted.state {
            RawPhoneCallState::Ready {
                connections,
                key_fingerprint,
                p2p_allowed,
                ..
            } => {
                assert_eq!(key_fingerprint, 77);
                assert!(p2p_allowed);
                assert!(matches!(connections[0], CallConnection::WebRtc { .. }));
            }
            _ => panic!("expected ready state"),
        }

        let discarded = convert_phone_call(tl::enums::PhoneCall::Discarded(
            tl::types::PhoneCallDiscarded {
                need_rating: false,
                need_debug: false,
                video: false,
                id: 9,
                reason: Some(tl::enums::PhoneCallDiscardReason::Hangup),
                duration: Some(30),
            },
        ))
        .unwrap();
        assert!(matches!(
            discarded.state,
            RawPhoneCallState::Discarded {
                reason: Some(CallDiscardReason::Hangup),
                duration: Some(30),
                ..
            }
        ));
    }

    #[test]
    fn group_call_and_participant_conversion() {
        let raw_call = tl::enums::GroupCall::Call(tl::types::GroupCall {
            join_muted: true,
            can_change_join_muted: true,
            join_date_asc: false,
            schedule_start_subscribed: false,
            can_start_video: true,
            record_video_active: false,
            rtmp_stream: false,
            listeners_hidden: false,
            conference: false,
            creator: true,
            messages_enabled: true,
            can_change_messages_enabled: true,
            min: false,
            id: 50,
            access_hash: 60,
            participants_count: 3,
            title: Some("Standup".into()),
            stream_dc_id: None,
            record_start_date: None,
            schedule_date: None,
            unmuted_video_count: Some(1),
            unmuted_video_limit: 4,
            version: 5,
            invite_link: None,
            send_paid_messages_stars: None,
            default_send_as: None,
        });
        let converted = convert_group_call(raw_call).unwrap();
        assert_eq!(converted.call.id, 50);
        assert_eq!(converted.participants_count, 3);
        assert_eq!(converted.title.as_deref(), Some("Standup"));
        assert!(converted.active);

        let raw_participant =
            tl::enums::GroupCallParticipant::Participant(tl::types::GroupCallParticipant {
                muted: false,
                left: false,
                can_self_unmute: true,
                just_joined: false,
                versioned: false,
                min: false,
                muted_by_you: false,
                volume_by_admin: false,
                is_self: true,
                video_joined: true,
                peer: tl::enums::Peer::User(tl::types::PeerUser { user_id: 7 }),
                date: 10,
                active_date: Some(11),
                source: 1,
                volume: Some(100),
                about: None,
                raise_hand_rating: None,
                video: Some(tl::enums::GroupCallParticipantVideo::Video(
                    tl::types::GroupCallParticipantVideo {
                        paused: false,
                        endpoint: "ep".into(),
                        source_groups: Vec::new(),
                        audio_source: None,
                    },
                )),
                presentation: Some(tl::enums::GroupCallParticipantVideo::Video(
                    tl::types::GroupCallParticipantVideo {
                        paused: true,
                        endpoint: "ep2".into(),
                        source_groups: Vec::new(),
                        audio_source: None,
                    },
                )),
                paid_stars_total: None,
            });
        let participant = convert_group_participant(raw_participant).unwrap();
        assert_eq!(participant.peer_id, PeerId(7));
        assert!(participant.self_participant);
        assert!(participant.video_joined);
        assert!(participant.screen_sharing);
        assert!(participant.screen_paused);
    }
}
