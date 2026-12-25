//! Runtime call, group-call, and screen-sharing command/update handling (TD-405).

use super::*;
use crate::backend::{BackendUpdate, GroupCallUpdate};
use tgx_core::model::{GroupCallConnection, GroupCallParticipantEdit};

impl RequestKind {
    pub(super) fn is_call_request(self) -> bool {
        matches!(
            self,
            Self::StartCall
                | Self::AcceptCall
                | Self::DeclineCall
                | Self::EndCall
                | Self::SendCallSignaling
                | Self::LoadGroupCall
                | Self::StartGroupCall
                | Self::JoinGroupCall
                | Self::LeaveGroupCall
                | Self::EndGroupCall
                | Self::InviteToGroupCall
                | Self::EditGroupCallParticipant
                | Self::SetGroupCallScreenShare
                | Self::SetGroupCallJoinMuted
        )
    }
}

impl BackendUpdate {
    pub(super) fn is_call_update(&self) -> bool {
        matches!(
            self,
            Self::CallUpdated(_)
                | Self::CallSignalingData { .. }
                | Self::CallFailed { .. }
                | Self::GroupCallUpdate(_)
        )
    }
}

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) async fn handle_call_command(&mut self, request_id: RequestId, command: Command) {
        match command {
            Command::StartCall { peer_id, video } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::StartCall, async move {
                    let call = backend.start_call(peer_id, video).await?;
                    Ok(ActorReply::Call(call))
                });
            }
            Command::AcceptCall { call_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::AcceptCall, async move {
                    let call = backend.accept_call(call_id).await?;
                    Ok(ActorReply::Call(call))
                });
            }
            Command::DeclineCall { call_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::DeclineCall, async move {
                    let call = backend.decline_call(call_id).await?;
                    Ok(ActorReply::Call(call))
                });
            }
            Command::EndCall { call_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::EndCall, async move {
                    let call = backend.end_call(call_id).await?;
                    Ok(ActorReply::Call(call))
                });
            }
            Command::SendCallSignaling { call_id, data } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SendCallSignaling, async move {
                    backend.send_call_signaling(call_id, data).await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::LoadGroupCall { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LoadGroupCall, async move {
                    let call = backend.load_group_call(peer_id).await?;
                    Ok(ActorReply::GroupCallLoaded { peer_id, call })
                });
            }
            Command::StartGroupCall { peer_id, title } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::StartGroupCall, async move {
                    let call = backend.start_group_call(peer_id, title).await?;
                    Ok(ActorReply::GroupCallStarted { peer_id, call })
                });
            }
            Command::JoinGroupCall {
                peer_id,
                muted,
                params,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::JoinGroupCall, async move {
                    let connection = backend.join_group_call(peer_id, muted, params).await?;
                    Ok(ActorReply::GroupCallJoined {
                        peer_id,
                        connection,
                    })
                });
            }
            Command::LeaveGroupCall { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::LeaveGroupCall, async move {
                    backend.leave_group_call(peer_id).await?;
                    Ok(ActorReply::GroupCallLeft { peer_id })
                });
            }
            Command::EndGroupCall { peer_id } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::EndGroupCall, async move {
                    backend.end_group_call(peer_id).await?;
                    Ok(ActorReply::GroupCallLeft { peer_id })
                });
            }
            Command::InviteToGroupCall {
                peer_id,
                member_ids,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::InviteToGroupCall, async move {
                    backend.invite_to_group_call(peer_id, member_ids).await?;
                    Ok(ActorReply::Unit)
                });
            }
            Command::EditGroupCallParticipant {
                peer_id,
                member_id,
                muted,
                volume,
                raise_hand,
                video_stopped,
                video_paused,
                presentation_paused,
            } => {
                let edit = GroupCallParticipantEdit {
                    muted,
                    volume,
                    raise_hand,
                    video_stopped,
                    video_paused,
                    presentation_paused,
                };
                let backend = self.backend.clone();
                self.spawn_request(
                    request_id,
                    RequestKind::EditGroupCallParticipant,
                    async move {
                        backend
                            .edit_group_call_participant(peer_id, member_id, edit)
                            .await?;
                        Ok(ActorReply::Unit)
                    },
                );
            }
            Command::SetGroupCallScreenShare {
                peer_id,
                enabled,
                params,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(
                    request_id,
                    RequestKind::SetGroupCallScreenShare,
                    async move {
                        let connection = backend
                            .set_group_call_screen_share(peer_id, enabled, params)
                            .await?;
                        Ok(ActorReply::GroupCallScreenShare {
                            peer_id,
                            connection,
                        })
                    },
                );
            }
            Command::SetGroupCallJoinMuted {
                peer_id,
                join_muted,
            } => {
                let backend = self.backend.clone();
                self.spawn_request(request_id, RequestKind::SetGroupCallJoinMuted, async move {
                    backend
                        .set_group_call_join_muted(peer_id, join_muted)
                        .await?;
                    Ok(ActorReply::Unit)
                });
            }
            _ => {
                self.emit_error(
                    Some(request_id),
                    ApiError::Internal("command is not a call command".to_string()),
                )
                .await;
            }
        }
    }

    pub(super) async fn handle_call_reply(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        reply: ActorReply,
    ) {
        match (kind, reply) {
            (
                RequestKind::StartCall
                | RequestKind::AcceptCall
                | RequestKind::DeclineCall
                | RequestKind::EndCall,
                ActorReply::Call(call),
            ) => {
                self.state.upsert_call(call.clone());
                self.emit(Event::CallUpdated { call }).await;
            }
            (RequestKind::SendCallSignaling, ActorReply::Unit) => {}
            (RequestKind::LoadGroupCall, ActorReply::GroupCallLoaded { peer_id, call }) => {
                let (call_info, participants) = match call {
                    Some((mut info, participants)) => {
                        info.peer_id = Some(peer_id);
                        self.state.update_group_call(
                            peer_id,
                            info.clone(),
                            Some(participants.clone()),
                        );
                        (Some(info), participants)
                    }
                    None => {
                        self.state.group_calls.remove(&peer_id);
                        (None, Vec::new())
                    }
                };
                self.emit(Event::GroupCallLoaded {
                    request_id,
                    peer_id,
                    call: call_info,
                    participants,
                })
                .await;
            }
            (RequestKind::StartGroupCall, ActorReply::GroupCallStarted { peer_id, call }) => {
                let (mut info, participants) = call;
                info.peer_id = Some(peer_id);
                self.state
                    .update_group_call(peer_id, info.clone(), Some(participants.clone()));
                self.emit(Event::GroupCallLoaded {
                    request_id,
                    peer_id,
                    call: Some(info),
                    participants,
                })
                .await;
            }
            (
                RequestKind::JoinGroupCall,
                ActorReply::GroupCallJoined {
                    peer_id,
                    connection,
                },
            ) => {
                if let Some(group) = self.state.group_calls.get_mut(&peer_id) {
                    group.joined = true;
                    if let Some(connection) = connection.as_ref() {
                        group.connection = Some(connection.clone());
                    }
                }
                self.state.last_group_call_peer = Some(peer_id);
                let params = connection.as_ref().map(|conn| conn.params.clone());
                self.emit(Event::GroupCallJoined {
                    request_id,
                    peer_id,
                    params,
                })
                .await;
                if let Some(connection) = connection {
                    self.emit(Event::GroupCallConnectionUpdated {
                        peer_id,
                        presentation: connection.presentation,
                        params: connection.params,
                    })
                    .await;
                }
            }
            (
                RequestKind::LeaveGroupCall | RequestKind::EndGroupCall,
                ActorReply::GroupCallLeft { peer_id },
            ) => {
                self.state.group_calls.remove(&peer_id);
                if self.state.last_group_call_peer == Some(peer_id) {
                    self.state.last_group_call_peer = self.state.group_calls.keys().next().copied();
                }
                self.emit(Event::GroupCallLeft {
                    request_id,
                    peer_id,
                })
                .await;
            }
            (
                RequestKind::SetGroupCallScreenShare,
                ActorReply::GroupCallScreenShare {
                    peer_id,
                    connection,
                },
            ) => {
                if let Some(connection) = connection {
                    self.emit(Event::GroupCallConnectionUpdated {
                        peer_id,
                        presentation: connection.presentation,
                        params: connection.params,
                    })
                    .await;
                }
            }
            (
                RequestKind::InviteToGroupCall
                | RequestKind::EditGroupCallParticipant
                | RequestKind::SetGroupCallJoinMuted,
                ActorReply::Unit,
            ) => {}
            _ => {
                self.emit_error(
                    Some(request_id),
                    ApiError::Internal("unexpected call runtime reply".to_string()),
                )
                .await;
            }
        }
    }

    pub(super) async fn handle_call_update(&mut self, payload: BackendUpdate) {
        match payload {
            BackendUpdate::CallUpdated(call) => {
                self.state.upsert_call(call.clone());
                self.emit(Event::CallUpdated { call }).await;
            }
            BackendUpdate::CallSignalingData { call_id, data } => {
                self.emit(Event::CallSignalingData { call_id, data }).await;
            }
            BackendUpdate::CallFailed { call_id, error } => {
                self.emit(Event::CallFailed {
                    request_id: None,
                    call_id: Some(call_id),
                    error,
                })
                .await;
            }
            BackendUpdate::GroupCallUpdate(update) => match update {
                GroupCallUpdate::Call { peer_id, mut call } => {
                    let peer_id = peer_id
                        .or_else(|| self.state.group_call_peer_for_id(call.call.id))
                        .or(self.state.last_group_call_peer)
                        .or(self.state.active_peer);
                    if let Some(peer_id) = peer_id {
                        call.peer_id.get_or_insert(peer_id);
                        self.state.update_group_call(peer_id, call.clone(), None);
                        self.emit(Event::GroupCallUpdated { peer_id, call }).await;
                    }
                }
                GroupCallUpdate::Participants {
                    call_id,
                    participants,
                    version,
                } => {
                    let peer_id = self
                        .state
                        .group_call_peer_for_id(call_id)
                        .or(self.state.last_group_call_peer);
                    if let Some(peer_id) = peer_id {
                        if let Some(group) = self.state.group_calls.get_mut(&peer_id) {
                            group.participants = participants.clone();
                        }
                        self.emit(Event::GroupCallParticipantsUpdated {
                            peer_id,
                            participants,
                            version,
                        })
                        .await;
                    }
                }
                GroupCallUpdate::Connection {
                    presentation,
                    params,
                } => {
                    if let Some(peer_id) = self.state.active_group_call_peer() {
                        let connection = GroupCallConnection {
                            peer_id,
                            presentation,
                            params: params.clone(),
                        };
                        if let Some(group) = self.state.group_calls.get_mut(&peer_id) {
                            group.connection = Some(connection);
                        }
                        self.emit(Event::GroupCallConnectionUpdated {
                            peer_id,
                            presentation,
                            params,
                        })
                        .await;
                    }
                }
            },
            _ => {}
        }
    }

    pub(super) async fn handle_call_request_error(
        &mut self,
        request_id: RequestId,
        kind: RequestKind,
        error: ApiError,
    ) {
        if matches!(
            kind,
            RequestKind::StartCall
                | RequestKind::AcceptCall
                | RequestKind::DeclineCall
                | RequestKind::EndCall
                | RequestKind::SendCallSignaling
        ) {
            self.emit(Event::CallFailed {
                request_id: Some(request_id),
                call_id: None,
                error,
            })
            .await;
        } else {
            self.emit(Event::GroupCallFailed { request_id, error })
                .await;
        }
    }
}
