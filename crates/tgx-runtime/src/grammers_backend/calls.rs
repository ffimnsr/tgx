//! Grammers backend call, group-call, WebRTC signaling, and screen-share
//! implementations (TD-405).

use grammers_client::tl;
use grammers_session::types::PeerKind;

use crate::backend::GroupCallSnapshot;
use tgx_core::api::raw_tl_calls::{
    self, PhoneCallRef, RawGroupCallConnection, RawPhoneCall, RawPhoneCallState,
};
use tgx_core::call_crypto::{verify_call_fingerprint, verify_public_hash, CallKeyExchange};
use tgx_core::model::{
    CallDirection, CallDiscardReason, CallId, CallMediaKind, CallProtocol, CallSession, CallState,
    GroupCallConnection, GroupCallParticipantEdit, GroupCallRef, PeerId,
};

use super::*;

#[derive(Debug, Clone)]
pub(super) struct TrackedCall {
    pub session: CallSession,
    pub exchange: Option<CallKeyExchange>,
    pub remote_g_a_hash: Option<Vec<u8>>,
}

macro_rules! grammers_call_methods {
    () => {
        fn start_call(
            &self,
            peer_id: PeerId,
            video: bool,
        ) -> BoxFuture<Result<CallSession, ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.start_call_impl(peer_id, video).await })
        }

        fn accept_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.accept_call_impl(call_id).await })
        }

        fn decline_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .finish_call_impl(call_id, CallDiscardReason::Busy)
                    .await
            })
        }

        fn end_call(&self, call_id: CallId) -> BoxFuture<Result<CallSession, ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .finish_call_impl(call_id, CallDiscardReason::Hangup)
                    .await
            })
        }

        fn send_call_signaling(
            &self,
            call_id: CallId,
            data: Vec<u8>,
        ) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.send_call_signaling_impl(call_id, data).await })
        }

        fn load_group_call(
            &self,
            peer_id: PeerId,
        ) -> BoxFuture<Result<Option<GroupCallSnapshot>, ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.load_group_call_impl(peer_id).await })
        }

        fn start_group_call(
            &self,
            peer_id: PeerId,
            title: Option<String>,
        ) -> BoxFuture<Result<GroupCallSnapshot, ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.start_group_call_impl(peer_id, title).await })
        }

        fn join_group_call(
            &self,
            peer_id: PeerId,
            muted: bool,
            params: String,
        ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.join_group_call_impl(peer_id, muted, params).await })
        }

        fn leave_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.leave_group_call_impl(peer_id).await })
        }

        fn end_group_call(&self, peer_id: PeerId) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.end_group_call_impl(peer_id).await })
        }

        fn invite_to_group_call(
            &self,
            peer_id: PeerId,
            member_ids: Vec<PeerId>,
        ) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move { backend.invite_to_group_call_impl(peer_id, member_ids).await })
        }

        fn edit_group_call_participant(
            &self,
            peer_id: PeerId,
            member_id: PeerId,
            edit: GroupCallParticipantEdit,
        ) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .edit_group_call_participant_impl(peer_id, member_id, edit)
                    .await
            })
        }

        fn set_group_call_screen_share(
            &self,
            peer_id: PeerId,
            enabled: bool,
            params: String,
        ) -> BoxFuture<Result<Option<GroupCallConnection>, ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .set_group_call_screen_share_impl(peer_id, enabled, params)
                    .await
            })
        }

        fn set_group_call_join_muted(
            &self,
            peer_id: PeerId,
            join_muted: bool,
        ) -> BoxFuture<Result<(), ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .set_group_call_join_muted_impl(peer_id, join_muted)
                    .await
            })
        }

        fn load_shared_media(
            &self,
            peer_id: PeerId,
            filter: tgx_core::model::SharedMediaFilter,
            offset_id: Option<MessageId>,
            limit: u32,
        ) -> BoxFuture<Result<tgx_core::model::SharedMediaPage, ApiError>> {
            let backend = self.clone();
            Box::pin(async move {
                backend
                    .load_shared_media_impl(peer_id, filter, offset_id, limit)
                    .await
            })
        }
    };
}

impl GrammersBackend {
    async fn self_user_id(&self, client: &Client) -> Result<i64, ApiError> {
        if let Ok(guard) = self.inner.self_user_id.lock() {
            if let Some(id) = *guard {
                return Ok(id);
            }
        }
        if let Ok(id) = self.account_id.0.parse::<i64>() {
            if id > 0 {
                if let Ok(mut guard) = self.inner.self_user_id.lock() {
                    *guard = Some(id);
                }
                return Ok(id);
            }
        }
        let me = client.get_me().await.map_err(invocation_error)?;
        let id = me.id().bare_id().unwrap_or_default();
        if let Ok(mut guard) = self.inner.self_user_id.lock() {
            *guard = Some(id);
        }
        Ok(id)
    }

    fn track_call(&self, tracked: TrackedCall) -> Result<(), ApiError> {
        let mut guard = self
            .inner
            .tracked_calls
            .lock()
            .map_err(|_| ApiError::Internal("call state lock poisoned".into()))?;
        guard.insert(tracked.session.id.0, tracked);
        Ok(())
    }

    fn tracked_call(&self, call_id: CallId) -> Result<Option<TrackedCall>, ApiError> {
        let guard = self
            .inner
            .tracked_calls
            .lock()
            .map_err(|_| ApiError::Internal("call state lock poisoned".into()))?;
        Ok(guard.get(&call_id.0).cloned())
    }

    fn remove_tracked_call(&self, call_id: CallId) {
        if let Ok(mut guard) = self.inner.tracked_calls.lock() {
            guard.remove(&call_id.0);
        }
    }

    pub(super) async fn start_call_impl(
        &self,
        peer_id: PeerId,
        video: bool,
    ) -> Result<CallSession, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        if peer_ref.id.kind() != PeerKind::User {
            return Err(ApiError::Unsupported(
                "one-to-one calls require a direct user chat".into(),
            ));
        }
        let _config = raw_tl_calls::get_call_config(&client, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        let exchange = CallKeyExchange::generate().map_err(ApiError::Internal)?;
        let raw = raw_tl_calls::request_call(
            &client,
            peer_ref,
            video,
            tgx_core::call_crypto::random_i32().map_err(ApiError::Internal)?,
            exchange.public_hash(),
            &CallProtocol::default(),
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?;
        let now = tgx_core::session::unix_timestamp() as i64;
        let mut session = CallSession {
            id: CallId(raw.id),
            access_hash: raw.access_hash,
            peer_id,
            kind: if video {
                CallMediaKind::Video
            } else {
                CallMediaKind::Voice
            },
            direction: CallDirection::Outgoing,
            state: CallState::Requesting,
            created_at: now,
            started_at: None,
            ended_at: None,
            duration_secs: None,
            discard_reason: None,
            p2p_allowed: false,
            connections: Vec::new(),
            key_fingerprint: None,
            custom_parameters: None,
        };
        apply_raw_call(&mut session, &raw);
        let tracked = TrackedCall {
            session: session.clone(),
            exchange: Some(exchange),
            remote_g_a_hash: None,
        };
        self.track_call(tracked)?;
        Ok(session)
    }

    pub(super) async fn accept_call_impl(&self, call_id: CallId) -> Result<CallSession, ApiError> {
        let client = self.client().await?;
        let mut tracked = self
            .tracked_call(call_id)?
            .ok_or_else(|| ApiError::NotFound(format!("call {} not found", call_id.0)))?;
        let exchange = CallKeyExchange::generate().map_err(ApiError::Internal)?;
        let raw = raw_tl_calls::accept_call(
            &client,
            call_id.0,
            tracked.session.access_hash,
            exchange.public_bytes().to_vec(),
            &CallProtocol::default(),
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?;
        tracked.exchange = Some(exchange);
        apply_raw_call(&mut tracked.session, &raw);
        if matches!(raw.state, RawPhoneCallState::Ready { .. }) {
            if let RawPhoneCallState::Ready {
                g_a_or_b,
                key_fingerprint,
                ..
            } = &raw.state
            {
                if let Some(exchange) = tracked.exchange.as_ref() {
                    let shared = exchange.complete(g_a_or_b);
                    if !verify_call_fingerprint(&shared, *key_fingerprint) {
                        return Err(ApiError::Auth("call key fingerprint mismatch".to_string()));
                    }
                    tracked.session.key_fingerprint = Some(shared.fingerprint);
                }
            }
            tracked.session.started_at = Some(tgx_core::session::unix_timestamp() as i64);
        }
        let session = tracked.session.clone();
        self.track_call(tracked)?;
        Ok(session)
    }

    pub(super) async fn finish_call_impl(
        &self,
        call_id: CallId,
        reason: CallDiscardReason,
    ) -> Result<CallSession, ApiError> {
        let client = self.client().await?;
        let tracked = self
            .tracked_call(call_id)?
            .ok_or_else(|| ApiError::NotFound(format!("call {} not found", call_id.0)))?;
        let now = tgx_core::session::unix_timestamp() as i64;
        let duration = tracked
            .session
            .started_at
            .map(|started| (now - started).max(0) as i32)
            .unwrap_or(0);
        raw_tl_calls::discard_call(
            &client,
            PhoneCallRef {
                id: call_id.0,
                access_hash: tracked.session.access_hash,
            },
            tracked.session.kind == CallMediaKind::Video,
            duration,
            reason,
            0,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?;
        let mut session = tracked.session;
        session.state = CallState::Ended;
        session.ended_at = Some(now);
        session.discard_reason = Some(reason);
        session.duration_secs = Some(duration.max(0) as u32);
        self.remove_tracked_call(call_id);
        Ok(session)
    }

    pub(super) async fn send_call_signaling_impl(
        &self,
        call_id: CallId,
        data: Vec<u8>,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        let tracked = self
            .tracked_call(call_id)?
            .ok_or_else(|| ApiError::NotFound(format!("call {} not found", call_id.0)))?;
        let accepted = raw_tl_calls::send_signaling_data(
            &client,
            call_id.0,
            tracked.session.access_hash,
            data,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?;
        if !accepted {
            return Err(ApiError::Network(
                "Telegram rejected call signaling data".into(),
            ));
        }
        Ok(())
    }

    /// Process a raw `updatePhoneCall` inside the update stream.
    pub(super) async fn handle_phone_call_update(
        &self,
        client: &Client,
        call: tl::enums::PhoneCall,
    ) -> Vec<BackendUpdate> {
        let Some(raw) = raw_tl_calls::convert_phone_call(call) else {
            return Vec::new();
        };
        let self_id = match self.self_user_id(client).await {
            Ok(id) => id,
            Err(error) => {
                return vec![BackendUpdate::CallFailed {
                    call_id: CallId(raw.id),
                    error,
                }];
            }
        };
        let now = tgx_core::session::unix_timestamp() as i64;
        let mut tracked = match self.tracked_call(CallId(raw.id)) {
            Ok(Some(tracked)) => tracked,
            Ok(None) => {
                let outgoing = raw.admin_id == self_id;
                let peer_id = if outgoing {
                    PeerId(raw.participant_id)
                } else {
                    PeerId(raw.admin_id)
                };
                TrackedCall {
                    session: CallSession {
                        id: CallId(raw.id),
                        access_hash: raw.access_hash,
                        peer_id,
                        kind: if raw.video {
                            CallMediaKind::Video
                        } else {
                            CallMediaKind::Voice
                        },
                        direction: if outgoing {
                            CallDirection::Outgoing
                        } else {
                            CallDirection::Incoming
                        },
                        state: if outgoing {
                            CallState::Waiting
                        } else {
                            CallState::Ringing
                        },
                        created_at: if raw.date > 0 {
                            i64::from(raw.date)
                        } else {
                            now
                        },
                        started_at: None,
                        ended_at: None,
                        duration_secs: None,
                        discard_reason: None,
                        p2p_allowed: false,
                        connections: Vec::new(),
                        key_fingerprint: None,
                        custom_parameters: None,
                    },
                    exchange: None,
                    remote_g_a_hash: None,
                }
            }
            Err(error) => {
                return vec![BackendUpdate::CallFailed {
                    call_id: CallId(raw.id),
                    error,
                }];
            }
        };

        match &raw.state {
            RawPhoneCallState::Requested { g_a_hash } => {
                if tracked.remote_g_a_hash.is_none() {
                    tracked.remote_g_a_hash = Some(g_a_hash.clone());
                    let _ = raw_tl_calls::received_call(
                        client,
                        raw.id,
                        raw.access_hash,
                        REQUEST_TIMEOUT,
                    )
                    .await;
                }
                apply_raw_call(&mut tracked.session, &raw);
            }
            RawPhoneCallState::Accepted { g_b } => {
                if let Some(exchange) = tracked.exchange.as_ref() {
                    let shared = exchange.complete(g_b);
                    let g_a = exchange.public_bytes().to_vec();
                    match raw_tl_calls::confirm_call(
                        client,
                        raw.id,
                        tracked.session.access_hash,
                        g_a,
                        shared.fingerprint,
                        &CallProtocol::default(),
                        REQUEST_TIMEOUT,
                    )
                    .await
                    {
                        Ok(confirmed) => {
                            if let RawPhoneCallState::Ready {
                                key_fingerprint, ..
                            } = &confirmed.state
                            {
                                if !verify_call_fingerprint(&shared, *key_fingerprint) {
                                    return vec![BackendUpdate::CallFailed {
                                        call_id: CallId(raw.id),
                                        error: ApiError::Auth(
                                            "call key fingerprint mismatch".to_string(),
                                        ),
                                    }];
                                }
                                tracked.session.key_fingerprint = Some(shared.fingerprint);
                            } else {
                                tracked.session.key_fingerprint = Some(shared.fingerprint);
                            }
                            apply_raw_call(&mut tracked.session, &confirmed);
                            if matches!(confirmed.state, RawPhoneCallState::Ready { .. }) {
                                tracked.session.started_at = Some(now);
                            }
                        }
                        Err(error) => {
                            return vec![BackendUpdate::CallFailed {
                                call_id: CallId(raw.id),
                                error: anyhow_error(error),
                            }];
                        }
                    }
                } else {
                    apply_raw_call(&mut tracked.session, &raw);
                }
            }
            RawPhoneCallState::Ready {
                g_a_or_b,
                key_fingerprint,
                ..
            } => {
                if let Some(expected) = tracked.remote_g_a_hash.as_deref() {
                    if !verify_public_hash(g_a_or_b, expected) {
                        return vec![BackendUpdate::CallFailed {
                            call_id: CallId(raw.id),
                            error: ApiError::Auth("call public hash mismatch".to_string()),
                        }];
                    }
                }
                if tracked.session.key_fingerprint.is_none() {
                    match tracked.exchange.as_ref() {
                        Some(exchange) => {
                            let shared = exchange.complete(g_a_or_b);
                            if !verify_call_fingerprint(&shared, *key_fingerprint) {
                                return vec![BackendUpdate::CallFailed {
                                    call_id: CallId(raw.id),
                                    error: ApiError::Auth(
                                        "call key fingerprint mismatch".to_string(),
                                    ),
                                }];
                            }
                            tracked.session.key_fingerprint = Some(shared.fingerprint);
                        }
                        None => {
                            tracked.session.key_fingerprint = Some(*key_fingerprint);
                        }
                    }
                }
                apply_raw_call(&mut tracked.session, &raw);
                if tracked.session.started_at.is_none() {
                    tracked.session.started_at = Some(now);
                }
            }
            RawPhoneCallState::Waiting | RawPhoneCallState::Discarded { .. } => {
                apply_raw_call(&mut tracked.session, &raw);
            }
        }

        let terminal = tracked.session.is_terminal();
        let session = tracked.session.clone();
        if terminal {
            self.remove_tracked_call(session.id);
        } else {
            let _ = self.track_call(tracked);
        }
        vec![BackendUpdate::CallUpdated(session)]
    }

    pub(super) async fn load_group_call_impl(
        &self,
        peer_id: PeerId,
    ) -> Result<Option<GroupCallSnapshot>, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let result = raw_tl_calls::get_group_call(&client, peer_ref, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        if let Some((mut info, participants)) = result {
            info.peer_id = Some(peer_id);
            self.remember_group_call(peer_id, info.call)?;
            Ok(Some((info, participants)))
        } else {
            Ok(None)
        }
    }

    pub(super) async fn start_group_call_impl(
        &self,
        peer_id: PeerId,
        title: Option<String>,
    ) -> Result<GroupCallSnapshot, ApiError> {
        let client = self.client().await?;
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let result = raw_tl_calls::create_group_call(
            &client,
            peer_ref,
            tgx_core::call_crypto::random_i32().map_err(ApiError::Internal)?,
            title,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)?
        .ok_or_else(|| ApiError::NotFound("group call was not created".into()))?;
        let (mut info, participants) = result;
        info.peer_id = Some(peer_id);
        self.remember_group_call(peer_id, info.call)?;
        Ok((info, participants))
    }

    pub(super) async fn join_group_call_impl(
        &self,
        peer_id: PeerId,
        muted: bool,
        params: String,
    ) -> Result<Option<GroupCallConnection>, ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        let connection =
            raw_tl_calls::join_group_call(&client, call_ref, muted, params, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
        Ok(connection.map(|connection| GroupCallConnection {
            peer_id,
            presentation: connection.presentation,
            params: connection.params,
        }))
    }

    pub(super) async fn leave_group_call_impl(&self, peer_id: PeerId) -> Result<(), ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        raw_tl_calls::leave_group_call(&client, call_ref, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        self.forget_group_call(peer_id);
        Ok(())
    }

    pub(super) async fn end_group_call_impl(&self, peer_id: PeerId) -> Result<(), ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        raw_tl_calls::discard_group_call(&client, call_ref, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?;
        self.forget_group_call(peer_id);
        Ok(())
    }

    pub(super) async fn invite_to_group_call_impl(
        &self,
        peer_id: PeerId,
        member_ids: Vec<PeerId>,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        let mut members = Vec::new();
        for member_id in member_ids {
            members.push(self.resolve_peer_ref(member_id).await?);
        }
        raw_tl_calls::invite_to_group_call(&client, call_ref, members, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)
    }

    pub(super) async fn edit_group_call_participant_impl(
        &self,
        peer_id: PeerId,
        member_id: PeerId,
        edit: GroupCallParticipantEdit,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        let participant = self.resolve_peer_ref(member_id).await?;
        raw_tl_calls::edit_group_call_participant(
            &client,
            call_ref,
            participant,
            edit,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)
    }

    pub(super) async fn set_group_call_screen_share_impl(
        &self,
        peer_id: PeerId,
        enabled: bool,
        params: String,
    ) -> Result<Option<GroupCallConnection>, ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        if enabled {
            let connection = raw_tl_calls::join_group_call_presentation(
                &client,
                call_ref,
                params,
                REQUEST_TIMEOUT,
            )
            .await
            .map_err(anyhow_error)?;
            Ok(connection.map(
                |RawGroupCallConnection {
                     presentation,
                     params,
                 }| {
                    GroupCallConnection {
                        peer_id,
                        presentation,
                        params,
                    }
                },
            ))
        } else {
            raw_tl_calls::leave_group_call_presentation(&client, call_ref, REQUEST_TIMEOUT)
                .await
                .map_err(anyhow_error)?;
            Ok(None)
        }
    }

    pub(super) async fn set_group_call_join_muted_impl(
        &self,
        peer_id: PeerId,
        join_muted: bool,
    ) -> Result<(), ApiError> {
        let client = self.client().await?;
        let call_ref = self.group_call_ref(&client, peer_id).await?;
        raw_tl_calls::toggle_group_call_settings(
            &client,
            call_ref,
            Some(join_muted),
            None,
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(anyhow_error)
    }

    async fn group_call_ref(
        &self,
        client: &Client,
        peer_id: PeerId,
    ) -> Result<GroupCallRef, ApiError> {
        if let Ok(guard) = self.inner.group_calls.lock() {
            if let Some(call) = guard.get(&peer_id.0) {
                return Ok(*call);
            }
        }
        let peer_ref = self.resolve_peer_ref(peer_id).await?;
        let call = raw_tl_calls::get_chat_call_ref(client, peer_ref, REQUEST_TIMEOUT)
            .await
            .map_err(anyhow_error)?
            .ok_or_else(|| ApiError::NotFound("chat has no active group call".into()))?;
        self.remember_group_call(peer_id, call)?;
        Ok(call)
    }

    fn remember_group_call(&self, peer_id: PeerId, call: GroupCallRef) -> Result<(), ApiError> {
        let mut guard = self
            .inner
            .group_calls
            .lock()
            .map_err(|_| ApiError::Internal("group call cache lock poisoned".into()))?;
        guard.insert(peer_id.0, call);
        Ok(())
    }

    fn forget_group_call(&self, peer_id: PeerId) {
        if let Ok(mut guard) = self.inner.group_calls.lock() {
            guard.remove(&peer_id.0);
        }
    }
}

fn apply_raw_call(session: &mut CallSession, raw: &RawPhoneCall) {
    if raw.access_hash != 0 {
        session.access_hash = raw.access_hash;
    }
    match &raw.state {
        RawPhoneCallState::Waiting => {
            session.state = if session.direction == CallDirection::Outgoing {
                CallState::Waiting
            } else {
                CallState::Ringing
            };
        }
        RawPhoneCallState::Requested { .. } => {
            session.state = CallState::Ringing;
        }
        RawPhoneCallState::Accepted { .. } => {
            session.state = CallState::ExchangingKeys;
        }
        RawPhoneCallState::Ready {
            connections,
            p2p_allowed,
            custom_parameters,
            key_fingerprint,
            ..
        } => {
            session.state = CallState::Active;
            session.connections = connections.clone();
            session.p2p_allowed = *p2p_allowed;
            session.custom_parameters = custom_parameters.clone();
            if session.key_fingerprint.is_none() {
                session.key_fingerprint = Some(*key_fingerprint);
            }
        }
        RawPhoneCallState::Discarded {
            reason, duration, ..
        } => {
            session.state = CallState::Ended;
            session.discard_reason = *reason;
            session.duration_secs = *duration;
            if session.ended_at.is_none() {
                session.ended_at = Some(tgx_core::session::unix_timestamp() as i64);
            }
        }
    }
}
