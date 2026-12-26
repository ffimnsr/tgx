//! Fake backend call/group-call method implementations and trait macro.

use super::*;
use crate::backend::GroupCallSnapshot;

macro_rules! fake_call_methods {
    () => {
        fn start_call(
            &self,
            peer_id: PeerId,
            video: bool,
        ) -> BoxFuture<Result<CallSession, ApiError>> {
            self.start_call_impl(peer_id, video)
        }

        fn accept_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            self.accept_call_impl(call_id)
        }

        fn decline_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            self.decline_call_impl(call_id)
        }

        fn end_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            self.end_call_impl(call_id)
        }

        fn send_call_signaling(
            &self,
            call_id: CallId,
            data: Vec<u8>,
        ) -> BoxFuture<Result<(), ApiError>> {
            self.send_call_signaling_impl(call_id, data)
        }

        fn load_group_call(
            &self,
            peer_id: PeerId,
        ) -> BoxFuture<Result<Option<GroupCallSnapshot>, ApiError>> {
            self.load_group_call_impl(peer_id)
        }

        fn start_group_call(
            &self,
            peer_id: PeerId,
            title: Option<String>,
        ) -> BoxFuture<Result<GroupCallSnapshot, ApiError>> {
            self.start_group_call_impl(peer_id, title)
        }

        fn join_group_call(
            &self,
            peer_id: PeerId,
            muted: bool,
            params: String,
        ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
            self.join_group_call_impl(peer_id, muted, params)
        }

        fn leave_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
            self.leave_group_call_impl(peer_id)
        }

        fn end_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
            self.end_group_call_impl(peer_id)
        }

        fn invite_to_group_call(
            &self,
            peer_id: PeerId,
            member_ids: Vec<PeerId>,
        ) -> BoxFuture<Result<(), ApiError>> {
            self.invite_to_group_call_impl(peer_id, member_ids)
        }

        fn edit_group_call_participant(
            &self,
            peer_id: PeerId,
            member_id: PeerId,
            edit: GroupCallParticipantEdit,
        ) -> BoxFuture<Result<(), ApiError>> {
            self.edit_group_call_participant_impl(peer_id, member_id, edit)
        }

        fn set_group_call_screen_share(
            &self,
            peer_id: PeerId,
            enabled: bool,
            params: String,
        ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
            self.set_group_call_screen_share_impl(peer_id, enabled, params)
        }

        fn set_group_call_join_muted(
            &self,
            peer_id: PeerId,
            join_muted: bool,
        ) -> BoxFuture<Result<(), ApiError>> {
            self.set_group_call_join_muted_impl(peer_id, join_muted)
        }

        fn load_shared_media(
            &self,
            peer_id: PeerId,
            filter: tgx_core::model::SharedMediaFilter,
            offset_id: Option<MessageId>,
            limit: u32,
        ) -> BoxFuture<Result<tgx_core::model::SharedMediaPage, ApiError>> {
            self.load_shared_media_impl(peer_id, filter, offset_id, limit)
        }
    };
}

impl FakeBackend {
    pub(super) fn start_call_impl(
        &self,
        peer_id: PeerId,
        video: bool,
    ) -> BoxFuture<Result<CallSession, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::StartCall { peer_id, video });
            pop(&mut guard.call_start_results, "StartCall")
        })
    }

    pub(super) fn accept_call_impl(
        &self,
        call_id: CallId,
    ) -> BoxFuture<Result<CallSession, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::AcceptCall { call_id });
            pop(&mut guard.call_accept_results, "AcceptCall")
        })
    }

    pub(super) fn decline_call_impl(
        &self,
        call_id: CallId,
    ) -> BoxFuture<Result<CallSession, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::DeclineCall { call_id });
            pop(&mut guard.call_decline_results, "DeclineCall")
        })
    }

    pub(super) fn end_call_impl(
        &self,
        call_id: CallId,
    ) -> BoxFuture<Result<CallSession, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EndCall { call_id });
            pop(&mut guard.call_end_results, "EndCall")
        })
    }

    pub(super) fn send_call_signaling_impl(
        &self,
        call_id: CallId,
        data: Vec<u8>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard
                .calls
                .push(FakeCall::SendCallSignaling { call_id, data });
            pop_or_ok(&mut guard.call_signaling_results)
        })
    }

    pub(super) fn load_group_call_impl(
        &self,
        peer_id: PeerId,
    ) -> BoxFuture<Result<Option<GroupCallSnapshot>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LoadGroupCall { peer_id });
            pop(&mut guard.group_call_load_results, "LoadGroupCall")
        })
    }

    pub(super) fn start_group_call_impl(
        &self,
        peer_id: PeerId,
        title: Option<String>,
    ) -> BoxFuture<Result<GroupCallSnapshot, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard
                .calls
                .push(FakeCall::StartGroupCall { peer_id, title });
            pop(&mut guard.group_call_start_results, "StartGroupCall")
        })
    }

    pub(super) fn join_group_call_impl(
        &self,
        peer_id: PeerId,
        muted: bool,
        params: String,
    ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::JoinGroupCall {
                peer_id,
                muted,
                params,
            });
            pop(&mut guard.group_call_join_results, "JoinGroupCall")
        })
    }

    pub(super) fn leave_group_call_impl(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::LeaveGroupCall { peer_id });
            pop_or_ok(&mut guard.group_call_leave_results)
        })
    }

    pub(super) fn end_group_call_impl(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EndGroupCall { peer_id });
            pop_or_ok(&mut guard.group_call_end_results)
        })
    }

    pub(super) fn invite_to_group_call_impl(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::InviteToGroupCall {
                peer_id,
                member_ids,
            });
            pop_or_ok(&mut guard.group_call_invite_results)
        })
    }

    pub(super) fn edit_group_call_participant_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        edit: GroupCallParticipantEdit,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::EditGroupCallParticipant {
                peer_id,
                member_id,
                edit,
            });
            pop_or_ok(&mut guard.group_call_edit_results)
        })
    }

    pub(super) fn set_group_call_screen_share_impl(
        &self,
        peer_id: PeerId,
        enabled: bool,
        params: String,
    ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SetGroupCallScreenShare {
                peer_id,
                enabled,
                params,
            });
            pop(
                &mut guard.group_call_screen_results,
                "SetGroupCallScreenShare",
            )
        })
    }

    pub(super) fn set_group_call_join_muted_impl(
        &self,
        peer_id: PeerId,
        join_muted: bool,
    ) -> BoxFuture<Result<(), ApiError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = state
                .lock()
                .map_err(|_| ApiError::Internal("fake lock".into()))?;
            guard.calls.push(FakeCall::SetGroupCallJoinMuted {
                peer_id,
                join_muted,
            });
            pop_or_ok(&mut guard.group_call_join_muted_results)
        })
    }

    pub fn push_call_start(&self, result: Result<CallSession, ApiError>) {
        lock_push(&self.state, |state| {
            state.call_start_results.push_back(result)
        });
    }

    pub fn push_call_accept(&self, result: Result<CallSession, ApiError>) {
        lock_push(&self.state, |state| {
            state.call_accept_results.push_back(result)
        });
    }

    pub fn push_call_decline(&self, result: Result<CallSession, ApiError>) {
        lock_push(&self.state, |state| {
            state.call_decline_results.push_back(result)
        });
    }

    pub fn push_call_end(&self, result: Result<CallSession, ApiError>) {
        lock_push(&self.state, |state| {
            state.call_end_results.push_back(result)
        });
    }

    pub fn push_call_signaling(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.call_signaling_results.push_back(result)
        });
    }

    pub fn push_group_call_load(&self, result: Result<Option<GroupCallSnapshot>, ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_load_results.push_back(result)
        });
    }

    pub fn push_group_call_start(&self, result: Result<GroupCallSnapshot, ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_start_results.push_back(result)
        });
    }

    pub fn push_group_call_join(&self, result: Result<Option<GroupCallConnection>, ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_join_results.push_back(result)
        });
    }

    pub fn push_group_call_leave(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_leave_results.push_back(result)
        });
    }

    pub fn push_group_call_end(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_end_results.push_back(result)
        });
    }

    pub fn push_group_call_invite(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_invite_results.push_back(result)
        });
    }

    pub fn push_group_call_edit(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_edit_results.push_back(result)
        });
    }

    pub fn push_group_call_screen(&self, result: Result<Option<GroupCallConnection>, ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_screen_results.push_back(result)
        });
    }

    pub fn push_group_call_join_muted(&self, result: Result<(), ApiError>) {
        lock_push(&self.state, |state| {
            state.group_call_join_muted_results.push_back(result)
        });
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.state
            .lock()
            .map(|state| state.calls.clone())
            .unwrap_or_default()
    }
}
