//! Desktop call, group-call, and screen-sharing actions (TD-405).

use iced::Task;

use super::{Desktop, Message};
use tgx_core::api::Command;

impl Desktop {
    pub(super) fn handle_call_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::StartCall { peer_id, video } => {
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.clear_call_error();
                    if app
                        .main
                        .calls
                        .one_to_one
                        .session
                        .as_ref()
                        .is_some_and(|session| session.is_terminal())
                    {
                        app.main.calls.one_to_one.session = None;
                    }
                }
                self.dispatch_command(Command::StartCall { peer_id, video })
            }
            Message::AcceptCall(call_id) => {
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.clear_call_error();
                }
                self.dispatch_command(Command::AcceptCall { call_id })
            }
            Message::DeclineCall(call_id) => {
                self.call_rtc.clear_one_to_one();
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.clear_call_error();
                }
                self.dispatch_command(Command::DeclineCall { call_id })
            }
            Message::EndCall(call_id) => {
                self.call_rtc.clear_one_to_one();
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.one_to_one.screen_sharing = false;
                    app.main.calls.one_to_one.video_enabled = false;
                }
                self.dispatch_command(Command::EndCall { call_id })
            }
            Message::DismissCall => {
                self.call_rtc.clear_one_to_one();
                if let Some(app) = self.app.as_mut() {
                    let dismissible = app.main.calls.one_to_one.error.is_some()
                        || app
                            .main
                            .calls
                            .one_to_one
                            .session
                            .as_ref()
                            .is_none_or(|session| session.is_terminal());
                    if dismissible {
                        let state = &mut app.main.calls.one_to_one;
                        state.session = None;
                        state.error = None;
                        state.muted = false;
                        state.video_enabled = false;
                        state.screen_sharing = false;
                        state.incoming_signals.clear();
                    }
                }
                Task::none()
            }
            Message::ToggleCallMute => {
                if let Some(app) = self.app.as_mut() {
                    if app.main.calls.one_to_one.is_open() {
                        app.main.calls.one_to_one.muted = !app.main.calls.one_to_one.muted;
                    }
                }
                self.sync_call_bridge()
            }
            Message::ToggleCallVideo => {
                if let Some(app) = self.app.as_mut() {
                    if app.main.calls.one_to_one.is_open() {
                        let state = &mut app.main.calls.one_to_one;
                        state.video_enabled = !state.video_enabled;
                        if state.video_enabled {
                            state.screen_sharing = false;
                        }
                    }
                }
                self.sync_call_bridge()
            }
            Message::ToggleCallScreenShare => {
                if let Some(app) = self.app.as_mut() {
                    if app.main.calls.one_to_one.is_open() {
                        let state = &mut app.main.calls.one_to_one;
                        state.screen_sharing = !state.screen_sharing;
                        if state.screen_sharing {
                            state.video_enabled = false;
                        }
                    }
                }
                self.sync_call_bridge()
            }
            Message::LoadGroupCall(peer_id) => {
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    room.loading = true;
                    room.error = None;
                    app.main.calls.pending_group = Some(peer_id);
                }
                self.dispatch_command(Command::LoadGroupCall { peer_id })
            }
            Message::StartGroupCall(peer_id) => {
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    room.loading = true;
                    room.error = None;
                    app.main.calls.pending_group = Some(peer_id);
                    app.main.calls.pending_auto_join = Some(peer_id);
                }
                self.dispatch_command(Command::StartGroupCall {
                    peer_id,
                    title: None,
                })
            }
            Message::JoinGroupCall { peer_id, muted } => {
                let mut error = None;
                {
                    let Self { app, call_rtc, .. } = self;
                    if let Some(app) = app.as_mut() {
                        if let Err(reason) =
                            call_rtc.begin_group_join(&mut app.main.calls, peer_id, muted)
                        {
                            error = Some(reason);
                        }
                    }
                }
                if let Some(error) = error {
                    if let Some(app) = self.app.as_mut() {
                        app.main.calls.set_group_error(peer_id, error);
                    }
                }
                self.sync_call_bridge()
            }
            Message::LeaveGroupCall(peer_id) => {
                self.call_rtc.leave_group();
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    room.joined = false;
                    room.video_enabled = false;
                    room.screen_sharing = false;
                    room.connection_params = None;
                    room.presentation_params = None;
                    if app.main.calls.pending_auto_join == Some(peer_id) {
                        app.main.calls.pending_auto_join = None;
                    }
                }
                self.dispatch_command(Command::LeaveGroupCall { peer_id })
            }
            Message::EndGroupCall(peer_id) => {
                self.call_rtc.leave_group();
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    room.joined = false;
                    room.video_enabled = false;
                    room.screen_sharing = false;
                    room.connection_params = None;
                    room.presentation_params = None;
                    if let Some(info) = room.info.as_mut() {
                        info.active = false;
                    }
                    if app.main.calls.pending_auto_join == Some(peer_id) {
                        app.main.calls.pending_auto_join = None;
                    }
                }
                self.dispatch_command(Command::EndGroupCall { peer_id })
            }
            Message::ToggleGroupCallExpanded(peer_id) => {
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.expanded_group =
                        if app.main.calls.expanded_group == Some(peer_id) {
                            None
                        } else {
                            Some(peer_id)
                        };
                }
                Task::none()
            }
            Message::ToggleGroupCallMute(peer_id) => {
                let mut command = None;
                {
                    let Self { app, call_rtc, .. } = self;
                    if let Some(app) = app.as_mut() {
                        let self_id = app.self_peer.as_ref().map(|peer| peer.id).or_else(|| {
                            app.main
                                .calls
                                .room(peer_id)
                                .and_then(|room| room.self_participant())
                                .map(|participant| participant.peer_id)
                        });
                        let room = app.main.calls.room_mut(peer_id);
                        if room.joined {
                            let muted = !room.muted;
                            room.muted = muted;
                            call_rtc.set_group_muted(muted);
                            if let Some(self_id) = self_id {
                                room.apply_participant_edit(self_id, Some(muted), None);
                                command = Some(Command::EditGroupCallParticipant {
                                    peer_id,
                                    member_id: self_id,
                                    muted: Some(muted),
                                    volume: None,
                                    raise_hand: None,
                                    video_stopped: None,
                                    video_paused: None,
                                    presentation_paused: None,
                                });
                            }
                        }
                    }
                }
                match command {
                    Some(command) => {
                        Task::batch([self.dispatch_command(command), self.sync_call_bridge()])
                    }
                    None => self.sync_call_bridge(),
                }
            }
            Message::ToggleGroupCallVideo(peer_id) => {
                let mut command = None;
                if let Some(app) = self.app.as_mut() {
                    let self_id = app.self_peer.as_ref().map(|peer| peer.id).or_else(|| {
                        app.main
                            .calls
                            .room(peer_id)
                            .and_then(|room| room.self_participant())
                            .map(|participant| participant.peer_id)
                    });
                    let room = app.main.calls.room_mut(peer_id);
                    if room.joined {
                        room.video_enabled = !room.video_enabled;
                        let enabled = room.video_enabled;
                        if let Some(self_id) = self_id {
                            command = Some(Command::EditGroupCallParticipant {
                                peer_id,
                                member_id: self_id,
                                muted: None,
                                volume: None,
                                raise_hand: None,
                                video_stopped: Some(!enabled),
                                video_paused: None,
                                presentation_paused: None,
                            });
                        }
                    }
                }
                let sync = self.sync_call_bridge();
                match command {
                    Some(command) => Task::batch([self.dispatch_command(command), sync]),
                    None => sync,
                }
            }
            Message::ToggleGroupCallScreenShare(peer_id) => {
                let mut commands = Vec::new();
                let mut error = None;
                {
                    let Self { app, call_rtc, .. } = self;
                    if let Some(app) = app.as_mut() {
                        let room = app.main.calls.room_mut(peer_id);
                        if !room.joined {
                            room.error = Some("Join the voice chat before sharing".to_string());
                        } else if room.screen_sharing {
                            call_rtc.stop_presentation();
                            room.screen_sharing = false;
                            room.presentation_params = None;
                            commands.push(Command::SetGroupCallScreenShare {
                                peer_id,
                                enabled: false,
                                params: String::new(),
                            });
                        } else if let Err(reason) =
                            call_rtc.begin_presentation(&mut app.main.calls, peer_id)
                        {
                            error = Some(reason);
                        }
                    }
                }
                if let Some(error) = error {
                    if let Some(app) = self.app.as_mut() {
                        app.main.calls.set_group_error(peer_id, error);
                    }
                }
                let sync = self.sync_call_bridge();
                let tasks = commands
                    .into_iter()
                    .map(|command| self.dispatch_command(command))
                    .chain(std::iter::once(sync));
                Task::batch(tasks.collect::<Vec<_>>())
            }
            Message::ToggleGroupJoinMuted(peer_id) => {
                let mut command = None;
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    if room.can_change_join_muted() {
                        let join_muted = !room.join_muted();
                        if let Some(info) = room.info.as_mut() {
                            info.join_muted = join_muted;
                        }
                        command = Some(Command::SetGroupCallJoinMuted {
                            peer_id,
                            join_muted,
                        });
                    }
                }
                match command {
                    Some(command) => self.dispatch_command(command),
                    None => Task::none(),
                }
            }
            Message::SetGroupCallParticipantMuted {
                peer_id,
                member_id,
                muted,
            } => {
                if let Some(app) = self.app.as_mut() {
                    app.main.calls.room_mut(peer_id).apply_participant_edit(
                        member_id,
                        Some(muted),
                        None,
                    );
                }
                self.dispatch_command(Command::EditGroupCallParticipant {
                    peer_id,
                    member_id,
                    muted: Some(muted),
                    volume: None,
                    raise_hand: None,
                    video_stopped: None,
                    video_paused: None,
                    presentation_paused: None,
                })
            }
            Message::AdjustGroupCallParticipantVolume {
                peer_id,
                member_id,
                delta,
            } => {
                let mut volume = None;
                if let Some(app) = self.app.as_mut() {
                    let room = app.main.calls.room_mut(peer_id);
                    let current = room
                        .participants
                        .iter()
                        .find(|participant| participant.peer_id == member_id)
                        .and_then(|participant| participant.volume)
                        .map(|value| value as i32)
                        .unwrap_or(100);
                    let next = (current + delta).clamp(0, 200);
                    room.apply_participant_edit(member_id, None, Some(next));
                    volume = Some(next);
                }
                match volume {
                    Some(volume) => self.dispatch_command(Command::EditGroupCallParticipant {
                        peer_id,
                        member_id,
                        muted: None,
                        volume: Some(volume),
                        raise_hand: None,
                        video_stopped: None,
                        video_paused: None,
                        presentation_paused: None,
                    }),
                    None => Task::none(),
                }
            }
            _ => Task::none(),
        }
    }

    /// Apply runtime events to the WebRTC bridge, dispatch any queued
    /// signaling/join commands, and return their tasks.
    pub(super) fn sync_call_bridge(&mut self) -> Task<Message> {
        let mut commands = Vec::new();
        {
            let Self { app, call_rtc, .. } = self;
            if let Some(app) = app.as_mut() {
                commands = call_rtc.sync(&mut app.main.calls);
            }
        }
        Task::batch(
            commands
                .into_iter()
                .map(|command| self.dispatch_command(command))
                .collect::<Vec<_>>(),
        )
    }
}
