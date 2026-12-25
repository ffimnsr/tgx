mod support;

use support::recv_matching;
use tgx_core::api::{ApiError, Command, Event};
use tgx_core::model::{
    AccountId, CallConnection, CallDirection, CallId, CallMediaKind, CallSession,
    CallState as CoreCallState, GroupCallConnection, GroupCallInfo, GroupCallParticipant,
    GroupCallParticipantEdit, GroupCallRef, PeerId,
};
use tgx_runtime::backend::{BackendUpdate, GroupCallUpdate, UpdateEnvelope};
use tgx_runtime::{spawn_runtime, FakeBackend, FakeCall, RuntimeConfig};

fn config() -> RuntimeConfig {
    RuntimeConfig::new(AccountId("1".into()))
}

fn call(id: i64, state: CoreCallState) -> CallSession {
    CallSession {
        id: CallId(id),
        access_hash: 77,
        peer_id: PeerId(10),
        kind: CallMediaKind::Video,
        direction: CallDirection::Outgoing,
        state,
        created_at: 100,
        started_at: None,
        ended_at: None,
        duration_secs: None,
        discard_reason: None,
        p2p_allowed: true,
        connections: vec![CallConnection::WebRtc {
            id: 1,
            ip: "127.0.0.1".into(),
            ipv6: "::1".into(),
            port: 443,
            username: "user".into(),
            password: "pass".into(),
            turn: true,
            stun: false,
        }],
        key_fingerprint: Some(9),
        custom_parameters: None,
    }
}

fn group_call(peer_id: PeerId) -> GroupCallInfo {
    GroupCallInfo {
        call: GroupCallRef {
            id: 500,
            access_hash: 600,
        },
        peer_id: Some(peer_id),
        title: Some("Standup".into()),
        participants_count: 2,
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

fn participant(peer_id: PeerId) -> GroupCallParticipant {
    GroupCallParticipant {
        peer_id,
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
    }
}

#[tokio::test]
async fn start_call_emits_call_updated_and_signaling_roundtrips() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let started = call(41, CoreCallState::Requesting);
    fake.push_call_start(Ok(started.clone()));
    handle
        .send(Command::StartCall {
            peer_id: PeerId(10),
            video: true,
        })
        .await
        .unwrap();
    let event = recv_matching(
        &handle,
        |event| matches!(event, Event::CallUpdated { call } if call.id == CallId(41)),
    )
    .await;
    assert!(matches!(event, Event::CallUpdated { call } if call == started));

    fake.push_call_signaling(Ok(()));
    handle
        .send(Command::SendCallSignaling {
            call_id: CallId(41),
            data: vec![1, 2, 3],
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SendCallSignaling { call_id, data }
            if *call_id == CallId(41) && data == &vec![1, 2, 3]
    )));

    let active = call(41, CoreCallState::Active);
    fake.push_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::CallUpdated(active.clone()),
    })
    .unwrap();
    let updated = recv_matching(
        &handle,
        |event| matches!(event, Event::CallUpdated { call } if call.state == CoreCallState::Active),
    )
    .await;
    assert!(matches!(updated, Event::CallUpdated { call } if call == active));

    fake.push_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::CallSignalingData {
            call_id: CallId(41),
            data: b"offer".to_vec(),
        },
    })
    .unwrap();
    let signaling = recv_matching(
        &handle,
        |event| matches!(event, Event::CallSignalingData { call_id, .. } if *call_id == CallId(41)),
    )
    .await;
    assert!(matches!(
        signaling,
        Event::CallSignalingData { data, .. } if data == b"offer"
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn call_request_failure_emits_call_failed() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    fake.push_call_accept(Err(ApiError::Network("call missing".into())));
    handle
        .send(Command::AcceptCall {
            call_id: CallId(77),
        })
        .await
        .unwrap();
    let event = recv_matching(&handle, |event| matches!(event, Event::CallFailed { .. })).await;
    assert!(matches!(
        event,
        Event::CallFailed {
            request_id: Some(_),
            call_id: None,
            error,
        } if error.to_string().contains("call missing")
    ));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn group_call_load_join_updates_and_screen_share() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let peer = PeerId(20);
    let info = group_call(peer);
    fake.push_group_call_load(Ok(Some((info.clone(), vec![participant(PeerId(30))]))));
    handle
        .send(Command::LoadGroupCall { peer_id: peer })
        .await
        .unwrap();
    let loaded = recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallLoaded { .. })
    })
    .await;
    assert!(matches!(
        loaded,
        Event::GroupCallLoaded { peer_id, call: Some(ref call), ref participants, .. }
            if peer_id == peer && call.call.id == 500 && participants.len() == 1
    ));

    fake.push_group_call_join(Ok(Some(GroupCallConnection {
        peer_id: peer,
        presentation: false,
        params: "server-params".into(),
    })));
    handle
        .send(Command::JoinGroupCall {
            peer_id: peer,
            muted: true,
            params: "client-params".into(),
        })
        .await
        .unwrap();
    let joined = recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallJoined { .. })
    })
    .await;
    assert!(matches!(
        joined,
        Event::GroupCallJoined { peer_id, params: Some(ref params), .. }
            if peer_id == peer && params == "server-params"
    ));
    recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallConnectionUpdated { peer_id, presentation: false, .. } if *peer_id == peer)
    })
    .await;

    fake.push_group_call_edit(Ok(()));
    handle
        .send(Command::EditGroupCallParticipant {
            peer_id: peer,
            member_id: PeerId(30),
            muted: Some(true),
            volume: Some(40),
            raise_hand: None,
            video_stopped: None,
            video_paused: None,
            presentation_paused: None,
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::EditGroupCallParticipant { peer_id, member_id, edit }
            if *peer_id == peer
                && *member_id == PeerId(30)
                && edit
                    == &GroupCallParticipantEdit {
                        muted: Some(true),
                        volume: Some(40),
                        raise_hand: None,
                        video_stopped: None,
                        video_paused: None,
                        presentation_paused: None,
                    }
    )));

    fake.push_group_call_screen(Ok(Some(GroupCallConnection {
        peer_id: peer,
        presentation: true,
        params: "presentation-params".into(),
    })));
    handle
        .send(Command::SetGroupCallScreenShare {
            peer_id: peer,
            enabled: true,
            params: "local-presentation".into(),
        })
        .await
        .unwrap();
    let presentation = recv_matching(&handle, |event| {
        matches!(
            event,
            Event::GroupCallConnectionUpdated {
                presentation: true,
                ..
            }
        )
    })
    .await;
    assert!(matches!(
        presentation,
        Event::GroupCallConnectionUpdated { peer_id, params, .. }
            if peer_id == peer && params == "presentation-params"
    ));

    fake.push_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::GroupCallUpdate(GroupCallUpdate::Participants {
            call_id: 500,
            participants: vec![participant(PeerId(31))],
            version: 2,
        }),
    })
    .unwrap();
    let participants = recv_matching(&handle, |event| {
        matches!(
            event,
            Event::GroupCallParticipantsUpdated { version: 2, .. }
        )
    })
    .await;
    assert!(matches!(
        participants,
        Event::GroupCallParticipantsUpdated { ref participants, .. } if participants.len() == 1
    ));

    fake.push_update(UpdateEnvelope {
        cursor: None,
        payload: BackendUpdate::GroupCallUpdate(GroupCallUpdate::Call {
            peer_id: Some(peer),
            call: group_call(peer),
        }),
    })
    .unwrap();
    recv_matching(
        &handle,
        |event| matches!(event, Event::GroupCallUpdated { peer_id, .. } if *peer_id == peer),
    )
    .await;

    fake.push_group_call_leave(Ok(()));
    handle
        .send(Command::LeaveGroupCall { peer_id: peer })
        .await
        .unwrap();
    let left = recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallLeft { .. })
    })
    .await;
    assert!(matches!(left, Event::GroupCallLeft { peer_id, .. } if peer_id == peer));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn group_call_failure_and_start_emit_expected_events() {
    let fake = FakeBackend::new("1");
    let handle = spawn_runtime(fake.clone(), None, config());
    handle.barrier().await.unwrap();
    let peer = PeerId(21);
    fake.push_group_call_start(Ok((group_call(peer), Vec::new())));
    handle
        .send(Command::StartGroupCall {
            peer_id: peer,
            title: Some("Daily".into()),
        })
        .await
        .unwrap();
    let loaded = recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallLoaded { .. })
    })
    .await;
    assert!(matches!(
        &loaded,
        Event::GroupCallLoaded {
            peer_id,
            call: Some(call),
            ..
        } if *peer_id == peer && call.call.id == 500
    ));

    fake.push_group_call_join(Err(ApiError::Network("join denied".into())));
    handle
        .send(Command::JoinGroupCall {
            peer_id: peer,
            muted: false,
            params: "local".into(),
        })
        .await
        .unwrap();
    let failed = recv_matching(&handle, |event| {
        matches!(event, Event::GroupCallFailed { .. })
    })
    .await;
    assert!(matches!(
        failed,
        Event::GroupCallFailed { error, .. } if error.to_string().contains("join denied")
    ));

    fake.push_group_call_join_muted(Ok(()));
    handle
        .send(Command::SetGroupCallJoinMuted {
            peer_id: peer,
            join_muted: false,
        })
        .await
        .unwrap();
    handle.barrier().await.unwrap();
    assert!(fake.calls().iter().any(|call| matches!(
        call,
        FakeCall::SetGroupCallJoinMuted { peer_id: p, join_muted: false } if *p == peer
    )));
    handle.shutdown().await.unwrap();
}
