use super::*;
use tgx_core::model::{
    CallConnection, CallDirection, CallId, CallMediaKind, CallSession, CallState as CoreCallState,
    GroupCallInfo, GroupCallParticipant, GroupCallRef, Peer, PeerId, PeerKind,
};

fn desktop_with_app() -> (tempfile::TempDir, Desktop) {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = App::new_booting(dir.path().join("config.toml"));
    app.screen = Screen::Main;
    let desktop = Desktop {
        app: Some(app),
        paths: DesktopPaths {
            config_path: dir.path().join("config.toml"),
            db_path: dir.path().join("store.db"),
            session_path: dir.path().join("session"),
            cache_root: None,
        },
        message_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        message_items: Vec::new(),
        message_index: HashMap::new(),
        comment_scroll: VirtualList::estimated(
            0,
            DEFAULT_MESSAGE_ESTIMATE,
            520.0,
            MESSAGE_OVERSCAN,
        ),
        comment_items: Vec::new(),
        last_comment_revision: 0,
        last_comment_origin: None,
        last_comment_peers_revision: 0,
        applied_comment_scroll_offset: 0.0,
        comment_scroll_targets: Vec::new(),
        comment_stick_bottom: true,
        last_render_revision: 0,
        last_non_append_revision: 0,
        last_peers_revision: 0,
        cached_message_count: 0,
        applied_scroll_offset: 0.0,
        programmatic_scroll_targets: Vec::new(),
        scroll_thumb_deadline: None,
        shimmer_frame: 0,
        last_chat: None,
        last_first_message: None,
        last_screen: Some(Screen::Main),
        window_height: INITIAL_WINDOW_HEIGHT,
        runtime_starting: false,
        status_error: None,
        closing: false,
        drawer_accounts_open: false,
        settings_home: false,
        info_tab: InfoTab::Media,
        player: tgx_desktop::media::MediaPlaybackController::new(),
        voice_recorder: tgx_desktop::media::VoiceRecorder::new(),
        call_rtc: Default::default(),
        media_viewer_open: false,
        video_frame_handle: None,
        selectable_text: Default::default(),
        forward_message_ids: None,
        history_cache: crate::desktop::chat_cache::DesktopHistoryCache::default(),
    };
    (dir, desktop)
}

fn incoming_call() -> CallSession {
    CallSession {
        id: CallId(11),
        access_hash: 22,
        peer_id: PeerId(10),
        kind: CallMediaKind::Voice,
        direction: CallDirection::Incoming,
        state: CoreCallState::Ringing,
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
            password: "secret".into(),
            turn: true,
            stun: false,
        }],
        key_fingerprint: None,
        custom_parameters: None,
    }
}

fn group_info(peer_id: PeerId) -> GroupCallInfo {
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
        creator: true,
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

fn participant(peer_id: PeerId, is_self: bool) -> GroupCallParticipant {
    GroupCallParticipant {
        peer_id,
        muted: false,
        left: false,
        can_self_unmute: true,
        muted_by_you: false,
        self_participant: is_self,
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

#[test]
fn incoming_call_ui_toggles_flags_and_dismisses_terminal_session() {
    let (_dir, mut desktop) = desktop_with_app();
    {
        let app = desktop.app.as_mut().unwrap();
        app.main.calls.one_to_one.session = Some(incoming_call());
        app.main.chat_list.set_peers(vec![Peer {
            id: PeerId(10),
            kind: PeerKind::User,
            username: None,
            display_name: "Alice".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }]);
    }
    let _ = desktop.update(Message::ToggleCallMute);
    assert!(desktop.app.as_ref().unwrap().main.calls.one_to_one.muted);
    let _ = desktop.update(Message::ToggleCallVideo);
    {
        let state = &desktop.app.as_ref().unwrap().main.calls.one_to_one;
        assert!(state.video_enabled);
        assert!(!state.screen_sharing);
    }
    let _ = desktop.update(Message::ToggleCallScreenShare);
    {
        let state = &desktop.app.as_ref().unwrap().main.calls.one_to_one;
        assert!(state.screen_sharing);
        assert!(!state.video_enabled);
    }
    {
        let app = desktop.app.as_mut().unwrap();
        app.main.calls.one_to_one.session.as_mut().unwrap().state = CoreCallState::Ended;
    }
    let _ = desktop.update(Message::DismissCall);
    let calls = &desktop.app.as_ref().unwrap().main.calls.one_to_one;
    assert!(calls.session.is_none());
    assert!(!calls.screen_sharing);
}

#[test]
fn group_call_ui_actions_update_room_participants_and_controls() {
    let (_dir, mut desktop) = desktop_with_app();
    let peer = PeerId(20);
    {
        let app = desktop.app.as_mut().unwrap();
        let room = app.main.calls.room_mut(peer);
        room.info = Some(group_info(peer));
        room.participants = vec![
            participant(PeerId(21), true),
            participant(PeerId(22), false),
        ];
        room.joined = true;
        app.self_peer = Some(Peer {
            id: PeerId(21),
            kind: PeerKind::User,
            username: None,
            display_name: "Me".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        });
    }
    let _ = desktop.update(Message::ToggleGroupCallMute(peer));
    {
        let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
        assert!(room.muted);
        assert!(room.participants[0].muted);
    }
    let _ = desktop.update(Message::ToggleGroupCallVideo(peer));
    let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
    assert!(room.video_enabled);
    let _ = desktop.update(Message::ToggleGroupJoinMuted(peer));
    let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
    assert!(!room.join_muted());
    let _ = desktop.update(Message::AdjustGroupCallParticipantVolume {
        peer_id: peer,
        member_id: PeerId(22),
        delta: 20,
    });
    let _ = desktop.update(Message::SetGroupCallParticipantMuted {
        peer_id: peer,
        member_id: PeerId(22),
        muted: true,
    });
    let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
    assert_eq!(room.participants[1].volume, Some(120));
    assert!(room.participants[1].muted);
    let _ = desktop.update(Message::ToggleGroupCallExpanded(peer));
    assert_eq!(
        desktop.app.as_ref().unwrap().main.calls.expanded_group,
        Some(peer)
    );
    let _ = desktop.update(Message::LeaveGroupCall(peer));
    let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
    assert!(!room.joined);
    assert!(!room.video_enabled);
    let _ = desktop.update(Message::ToggleGroupCallScreenShare(peer));
    let room = desktop.app.as_ref().unwrap().main.calls.room(peer).unwrap();
    assert_eq!(
        room.error.as_deref(),
        Some("Join the voice chat before sharing")
    );
}
