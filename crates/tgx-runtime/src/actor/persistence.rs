use super::support::dialog_record;
use super::*;

impl<B: RuntimeBackend> RuntimeActor<B> {
    pub(super) async fn handle_update(&mut self, envelope: UpdateEnvelope) {
        let UpdateEnvelope { cursor, payload } = envelope;
        let now = Instant::now();

        let gap_peer = match &payload {
            BackendUpdate::MessageUpsert(message) | BackendUpdate::MessageEdited(message) => {
                Some(message.peer_id)
            }
            BackendUpdate::MessageDeleted { peer_id, .. }
            | BackendUpdate::ReadInbox { peer_id, .. }
            | BackendUpdate::Typing { peer_id, .. }
            | BackendUpdate::Presence { peer_id, .. } => Some(*peer_id),
            _ => self.state.active_peer,
        };
        let gap = match (cursor, self.state.last_cursor) {
            (Some(current), Some(last)) => current.pts > last.pts + 1,
            _ => false,
        };
        if let Some(current) = cursor {
            self.state.last_cursor = Some(current);
        }
        if gap {
            if let Some(peer_id) = gap_peer {
                self.emit(Event::HistoryGapDetected {
                    request_id: RequestId(0),
                    peer_id,
                })
                .await;
                self.spawn_reconcile(peer_id);
            }
        }

        match payload {
            BackendUpdate::MessageUpsert(message) => {
                if self.state.upsert_message(message.clone()) {
                    self.persist_message(&message).await;
                    self.emit(Event::MessageUpserted { message }).await;
                }
            }
            BackendUpdate::MessageEdited(message) => {
                if self.state.upsert_message(message.clone()) {
                    self.persist_message(&message).await;
                    self.emit(Event::MessageEdited { message }).await;
                }
            }
            BackendUpdate::MessageDeleted {
                peer_id,
                message_id,
            } => {
                if self.state.delete_message(peer_id, message_id) {
                    if let Some(store) = &self.store {
                        let _ = store.delete_message(peer_id.0, message_id.0 as i64).await;
                    }
                    self.emit(Event::MessageDeleted {
                        peer_id,
                        message_id,
                    })
                    .await;
                }
            }
            BackendUpdate::ReadInbox {
                peer_id,
                max_message_id,
            } => {
                let unread = self
                    .state
                    .dialogs
                    .get(&peer_id)
                    .and_then(|dialog| dialog.last_message_id)
                    .map(|last| {
                        if last.0 > max_message_id.0 {
                            (last.0 - max_message_id.0) as u32
                        } else {
                            0
                        }
                    })
                    .unwrap_or(0);
                if self.state.update_unread(peer_id, unread) {
                    self.emit(Event::UnreadChanged {
                        peer_id,
                        unread_count: unread,
                    })
                    .await;
                    self.persist_unread(peer_id).await;
                }
            }
            BackendUpdate::Typing { peer_id, typing } => {
                if self.state.active_peer == Some(peer_id) {
                    self.emit(Event::TypingChanged { peer_id, typing }).await;
                    if typing {
                        let deadline = now + self.config.typing_ttl;
                        self.state.schedule_typing(peer_id, deadline);
                    } else {
                        self.state.typing.remove(&peer_id);
                    }
                }
            }
            BackendUpdate::Presence { peer_id, online } => {
                if self.state.active_peer == Some(peer_id) {
                    self.state.presence.insert(peer_id, online);
                    self.emit(Event::PresenceChanged { peer_id, online }).await;
                }
            }
            BackendUpdate::Connection(connection) => {
                if self.state.connection != connection {
                    self.state.connection = connection;
                    self.emit(Event::ConnectionChanged { state: connection })
                        .await;
                }
                if connection == ConnectionState::Reconnecting {
                    self.spawn_reconnect(None);
                }
            }
            BackendUpdate::FloodWait { seconds } => {
                self.state.set_flood_wait(now, seconds);
                self.emit(Event::FloodWaitStarted {
                    request_id: RequestId(0),
                    seconds,
                })
                .await;
            }
            BackendUpdate::SessionRevoked(error) => {
                self.state.auth_state = AuthState::LoggedOut;
                self.state.connection = ConnectionState::Disconnected;
                self.emit(Event::SessionRevoked { error }).await;
                self.emit(Event::AuthStateChanged {
                    request_id: RequestId(0),
                    state: AuthState::LoggedOut,
                })
                .await;
            }
            BackendUpdate::PeerUpdated(peer) => {
                self.state.peers.insert(peer.id, peer.clone());
                self.persist_peer(&peer).await;
                self.emit(Event::PeerUpdated { peer }).await;
            }
            BackendUpdate::DialogPreview { peer_id, preview } => {
                if let Some(dialog) = self.state.dialogs.get(&peer_id).cloned() {
                    if let Some(store) = &self.store {
                        let mut record = dialog_record(&dialog);
                        record.last_message_preview = Some(preview.clone());
                        let _ = store.upsert_dialog(record).await;
                    }
                }
                self.emit(Event::DialogPreviewUpdated { peer_id, preview })
                    .await;
            }
            BackendUpdate::MessageMarkup {
                peer_id,
                message_id,
                markup,
            } => {
                self.emit(Event::MessageMarkupUpdated {
                    peer_id,
                    message_id,
                    markup,
                })
                .await;
            }
            BackendUpdate::ReactionsIgnored { .. } => {}
        }
    }

    pub(super) fn spawn_reconcile(&mut self, peer_id: PeerId) {
        let backend = self.backend.clone();
        let limit = self.config.history_reconcile_limit;
        let request_id = RequestId(0);
        let span = tracing::info_span!(
            "runtime.reconcile",
            account = %self.config.account_id,
            peer_id = %peer_id
        );
        self.tasks.spawn(
            async move {
                let result = backend
                    .load_history(peer_id, None, limit, HistoryDirection::Older)
                    .await;
                Completion::UpdateReconcile {
                    request_id,
                    peer_id,
                    result,
                }
            }
            .instrument(span),
        );
    }

    pub(super) async fn flush_deadlines(&mut self) {
        let now = Instant::now();
        for (peer_id, up_to) in self.state.take_due_reads(now) {
            let backend = self.backend.clone();
            self.tasks.spawn(async move {
                let result = backend.mark_read(peer_id, up_to).await;
                Completion::ReadFlush {
                    peer_id,
                    up_to,
                    result,
                }
            });
        }
        for peer_id in self.state.expire_typing(now) {
            self.emit(Event::TypingChanged {
                peer_id,
                typing: false,
            })
            .await;
        }
    }

    pub(super) async fn persist_message(&self, message: &Message) {
        let Some(store) = &self.store else {
            return;
        };
        // Optimistic local messages have id 0 and are persisted by the
        // durable outbox instead; writing them here would collide on the
        // (peer_id, message_id) primary key.
        if message.id.0 <= 0 {
            return;
        }
        let entities_json =
            serde_json::to_string(&message.entities).unwrap_or_else(|_| "[]".into());
        let media_json = message
            .media
            .as_ref()
            .and_then(|media| serde_json::to_string(media).ok());
        let record = NewMessage {
            peer_id: message.peer_id.0,
            message_id: message.id.0 as i64,
            sender_id: message.sender_id.map(|peer| peer.0),
            date: message.date,
            edited_at: message.edit_date,
            text: message.text.clone(),
            entities_json,
            media_json,
            reply_to_message_id: message.reply_to_message_id.map(|id| id.0 as i64),
            forward_json: message
                .forward_from
                .as_ref()
                .and_then(|from| serde_json::to_string(from).ok()),
            dedupe_key: None,
            outbound: message.outbound,
        };
        if let Err(error) = store.upsert_message(record).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_peer(&self, peer: &Peer) {
        let Some(store) = &self.store else {
            return;
        };
        let record = PeerRecord {
            peer_id: peer.id.0,
            kind: format!("{:?}", peer.kind).to_lowercase(),
            access_hash: None,
            username: peer.username.clone(),
            title: Some(peer.display_name.clone()),
            phone: peer.phone.clone(),
        };
        if let Err(error) = store.upsert_peer(record).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_dialog(&self, dialog: &Dialog) {
        let Some(store) = &self.store else {
            return;
        };
        let record = dialog_record(dialog);
        if let Err(error) = store.upsert_dialog(record).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_folder(&self, folder: &Folder) {
        let Some(store) = &self.store else {
            return;
        };
        let rules_json = serde_json::to_string(&folder.rules).unwrap_or_else(|_| "[]".into());
        let record = FolderRecord {
            folder_id: folder.id.0 as i64,
            title: folder.title.clone(),
            kind: "custom".to_string(),
            sort_order: folder.order as i64,
            rules_json,
        };
        if let Err(error) = store.upsert_folder(record).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_unread(&self, peer_id: PeerId) {
        let Some(store) = &self.store else {
            return;
        };
        let Some(dialog) = self.state.dialogs.get(&peer_id) else {
            return;
        };
        let unread = self.state.unread.get(&peer_id).copied().unwrap_or(0);
        let mut updated = dialog.clone();
        updated.unread_count = unread;
        if let Err(error) = store.upsert_dialog(dialog_record(&updated)).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }
}
