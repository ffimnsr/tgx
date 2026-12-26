use super::support::{dialog_record, message_from_record};
use super::*;

const PERSIST_QUEUE_CAPACITY: usize = 4096;
const PERSIST_BATCH_LIMIT: usize = 512;

enum PersistJob {
    Message(NewMessage),
    Peer(PeerRecord),
    Dialog(DialogRecord),
}

/// Bounded FIFO writer that keeps SQLite off the update-ingestion path while
/// preserving per-stream write order.
pub(super) struct PersistQueue {
    tx: Option<mpsc::Sender<PersistJob>>,
    join: Option<tokio::task::JoinHandle<()>>,
}

impl PersistQueue {
    pub(super) fn new(store: Option<StoreHandle>) -> Self {
        let Some(store) = store else {
            return Self {
                tx: None,
                join: None,
            };
        };
        let (tx, mut rx) = mpsc::channel::<PersistJob>(PERSIST_QUEUE_CAPACITY);
        let join = tokio::spawn(async move {
            while let Some(first) = rx.recv().await {
                let mut jobs = Vec::with_capacity(32);
                jobs.push(first);
                while jobs.len() < PERSIST_BATCH_LIMIT {
                    match rx.try_recv() {
                        Ok(job) => jobs.push(job),
                        Err(_) => break,
                    }
                }
                let mut batch = tgx_store::actor::PersistBatch::default();
                for job in jobs {
                    match job {
                        PersistJob::Message(message) => batch.messages.push(message),
                        PersistJob::Peer(peer) => batch.peers.push(peer),
                        PersistJob::Dialog(dialog) => batch.dialogs.push(dialog),
                    }
                }
                if let Err(error) = store.persist_batch(batch).await {
                    tracing::warn!(error = %error, "background persistence batch failed");
                }
            }
        });
        Self {
            tx: Some(tx),
            join: Some(join),
        }
    }

    fn send(&self, job: PersistJob) {
        let Some(tx) = &self.tx else {
            return;
        };
        if tx.try_send(job).is_err() {
            tracing::warn!("background persistence queue is full; dropping cache write");
        }
    }

    pub(super) fn enqueue_message(&self, message: &Message) {
        if let Some(record) = message_record(message) {
            self.send(PersistJob::Message(record));
        }
    }

    pub(super) fn enqueue_peer(&self, peer: &Peer) {
        self.send(PersistJob::Peer(peer_record(peer)));
    }

    pub(super) fn enqueue_dialog(&self, dialog: &Dialog, preview: Option<&str>) {
        self.send(PersistJob::Dialog(dialog_record(dialog, preview)));
    }

    pub(super) async fn close(&mut self) {
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.await;
        }
    }
}

fn peer_record(peer: &Peer) -> PeerRecord {
    PeerRecord {
        peer_id: peer.id.0,
        kind: format!("{:?}", peer.kind).to_lowercase(),
        access_hash: None,
        username: peer.username.clone(),
        title: Some(peer.display_name.clone()),
        phone: peer.phone.clone(),
    }
}

fn message_record(message: &Message) -> Option<NewMessage> {
    // Optimistic local messages have id 0 and are persisted by the durable
    // outbox instead; writing them here would collide on the primary key.
    if message.id.0 <= 0 {
        return None;
    }
    let entities_json = serde_json::to_string(&message.entities).unwrap_or_else(|_| "[]".into());
    let media_json = message
        .media
        .as_ref()
        .and_then(|media| serde_json::to_string(media).ok());
    Some(NewMessage {
        peer_id: message.peer_id.0,
        message_id: message.id.0 as i64,
        sender_id: message.sender_id.map(|peer| peer.0),
        date: message.date,
        edited_at: message.edit_date,
        text: message.text.clone(),
        service: message.service.clone(),
        grouped_id: message.grouped_id,
        entities_json,
        media_json,
        reply_to_message_id: message.reply_to_message_id.map(|id| id.0 as i64),
        forward_json: message
            .forward_from
            .as_ref()
            .and_then(|from| serde_json::to_string(from).ok()),
        dedupe_key: None,
        outbound: message.outbound,
    })
}

impl<B: RuntimeBackend> RuntimeActor<B> {
    /// Persist a dialog together with its current cached preview.
    pub(super) fn persist_dialog(&self, dialog: &Dialog) {
        let preview = self
            .state
            .dialog_previews
            .get(&dialog.peer_id)
            .map(String::as_str);
        self.persist.enqueue_dialog(dialog, preview);
    }

    /// Resolve the next newest known message after deleting `deleted_id`.
    async fn previous_message_after_delete(
        &self,
        peer: PeerId,
        deleted_id: MessageId,
    ) -> Option<Message> {
        if let Some(message) = self
            .state
            .messages
            .values()
            .filter(|message| message.peer_id == peer && message.id < deleted_id)
            .max_by_key(|message| message.id)
            .cloned()
        {
            return Some(message);
        }
        let store = self.store.as_ref()?;
        let records = store
            .page_messages(
                peer.0,
                Some(deleted_id.0 as i64),
                tgx_store::messages::PageDirection::Older,
                1,
            )
            .await
            .ok()?;
        records.into_iter().next().map(message_from_record)
    }

    /// After deleting a dialog's top message, fall back to the previous
    /// non-deleted message and persist the refreshed preview. Returns the
    /// fallback dialog/preview pair for event emission.
    pub(super) async fn update_dialog_after_message_deleted(
        &mut self,
        peer: PeerId,
        message_id: MessageId,
    ) -> Option<(Dialog, Option<String>)> {
        if self
            .state
            .dialogs
            .get(&peer)
            .and_then(|dialog| dialog.last_message_id)
            != Some(message_id)
        {
            return None;
        }
        let fallback = self.previous_message_after_delete(peer, message_id).await;
        if let Some(message) = fallback {
            let preview = message.preview_line();
            let dialog = self.state.dialogs.get_mut(&peer)?;
            dialog.last_message_id = Some(message.id);
            dialog.last_message_date = Some(message.date);
            dialog.sort_key = message.date;
            let dialog = dialog.clone();
            self.state.set_dialog_preview(peer, preview.clone());
            self.persist_dialog(&dialog);
            return Some((dialog, preview));
        }
        let dialog = self.state.dialogs.get_mut(&peer)?;
        dialog.last_message_id = None;
        let dialog = dialog.clone();
        self.state.set_dialog_preview(peer, None);
        self.persist_dialog(&dialog);
        None
    }

    /// Emit a message deletion and refresh chat-list preview/dialog state when
    /// the deleted message was the dialog's latest message.
    pub(super) async fn emit_deleted_message(&mut self, peer: PeerId, message_id: MessageId) {
        let fallback = self
            .update_dialog_after_message_deleted(peer, message_id)
            .await;
        self.emit(Event::MessageDeleted {
            peer_id: peer,
            message_id,
        })
        .await;
        if let Some((dialog, preview)) = fallback {
            if let Some(preview) = preview {
                self.emit(Event::DialogPreviewUpdated {
                    peer_id: peer,
                    preview,
                })
                .await;
            }
            self.emit(Event::DialogsLoaded {
                request_id: RequestId(0),
                dialogs: vec![dialog],
                peers: Vec::new(),
            })
            .await;
        }
    }

    fn dialog_from_message(&self, message: &Message) -> Option<(Dialog, Peer)> {
        let peer = self.state.peers.get(&message.peer_id)?.clone();
        let unread = if message.outbound || self.state.active_peer == Some(message.peer_id) {
            0
        } else {
            1
        };
        Some((
            Dialog {
                peer_id: message.peer_id,
                folder_id: None,
                pinned: false,
                unread_count: unread,
                read_inbox_max_id: 0,
                read_outbox_max_id: 0,
                last_message_id: Some(message.id),
                last_message_date: Some(message.date),
                mute_until: None,
                sort_key: message.date,
            },
            peer,
        ))
    }

    /// Persist forwarded messages and materialize/refresh their destination
    /// dialog so destinations without a loaded dialog (for example Saved
    /// Messages) appear in the chat list.
    pub(super) async fn handle_forwarded_messages(&mut self, messages: Vec<Message>) {
        for message in messages {
            if self.state.upsert_message(message.clone()) {
                self.persist_message(&message).await;
            }
            if message.id.0 > 0 {
                if !self.state.dialogs.contains_key(&message.peer_id) {
                    if let Some((dialog, peer)) = self.dialog_from_message(&message) {
                        self.state.dialogs.insert(dialog.peer_id, dialog.clone());
                        self.state
                            .unread
                            .insert(dialog.peer_id, dialog.unread_count);
                        self.state
                            .set_dialog_preview(dialog.peer_id, message.preview_line());
                        self.persist.enqueue_peer(&peer);
                        self.persist_dialog(&dialog);
                        self.emit(Event::DialogsLoaded {
                            request_id: RequestId(0),
                            dialogs: vec![dialog],
                            peers: vec![peer],
                        })
                        .await;
                    }
                } else {
                    let updated = self
                        .state
                        .dialogs
                        .get_mut(&message.peer_id)
                        .and_then(|dialog| {
                            let advanced = dialog
                                .last_message_id
                                .map(|id| message.id > id)
                                .unwrap_or(true);
                            if !advanced {
                                return None;
                            }
                            dialog.last_message_id = Some(message.id);
                            dialog.last_message_date = Some(message.date);
                            dialog.sort_key = message.date;
                            Some(dialog.clone())
                        });
                    if let Some(dialog) = updated {
                        self.state
                            .set_dialog_preview(message.peer_id, message.preview_line());
                        self.persist_dialog(&dialog);
                    }
                }
            }
            self.emit(Event::MessageUpserted { message }).await;
        }
    }

    pub(super) async fn handle_update(&mut self, envelope: UpdateEnvelope) {
        let UpdateEnvelope { cursor, payload } = envelope;
        let now = Instant::now();
        if payload.is_call_update() {
            self.handle_call_update(payload).await;
            return;
        }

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
                    if message.id.0 > 0 && !self.state.dialogs.contains_key(&message.peer_id) {
                        if let Some((dialog, peer)) = self.dialog_from_message(&message) {
                            self.state.dialogs.insert(dialog.peer_id, dialog.clone());
                            self.state
                                .unread
                                .insert(dialog.peer_id, dialog.unread_count);
                            self.state
                                .set_dialog_preview(dialog.peer_id, message.preview_line());
                            self.persist.enqueue_peer(&peer);
                            self.persist_dialog(&dialog);
                            self.emit(Event::DialogsLoaded {
                                request_id: RequestId(0),
                                dialogs: vec![dialog],
                                peers: vec![peer],
                            })
                            .await;
                        }
                    }
                    let mut updated_dialog = None;
                    let mut unread_changed = None;
                    if message.id.0 > 0 {
                        let active = self.state.active_peer == Some(message.peer_id);
                        if let Some(dialog) = self.state.dialogs.get_mut(&message.peer_id) {
                            let previous_last = dialog.last_message_id;
                            let advanced = previous_last
                                .map(|id| message.id > id)
                                .unwrap_or(message.id.0 > 0);
                            if advanced {
                                dialog.last_message_id = Some(message.id);
                                dialog.last_message_date = Some(message.date);
                                dialog.sort_key = message.date;
                                if previous_last.is_some() && !message.outbound && !active {
                                    dialog.unread_count = dialog.unread_count.saturating_add(1);
                                    unread_changed = Some(dialog.unread_count);
                                }
                                updated_dialog = Some(dialog.clone());
                            }
                        }
                    }
                    if updated_dialog.is_some() {
                        self.state
                            .set_dialog_preview(message.peer_id, message.preview_line());
                    }
                    if let Some(count) = unread_changed {
                        self.state.update_unread(message.peer_id, count);
                    }
                    if let Some(dialog) = &updated_dialog {
                        self.persist_dialog(dialog);
                    }
                    if let Some(unread_count) = unread_changed {
                        self.emit(Event::UnreadChanged {
                            peer_id: message.peer_id,
                            unread_count,
                        })
                        .await;
                    }
                    self.persist.enqueue_message(&message);
                    self.emit(Event::MessageUpserted { message }).await;
                }
            }
            BackendUpdate::MessageEdited(message) => {
                if self.state.upsert_message(message.clone()) {
                    self.persist.enqueue_message(&message);
                    let is_last = self
                        .state
                        .dialogs
                        .get(&message.peer_id)
                        .and_then(|dialog| dialog.last_message_id)
                        == Some(message.id);
                    if is_last
                        && self
                            .state
                            .set_dialog_preview(message.peer_id, message.preview_line())
                    {
                        if let Some(dialog) = self.state.dialogs.get(&message.peer_id).cloned() {
                            self.persist_dialog(&dialog);
                        }
                    }
                    self.emit(Event::MessageEdited { message }).await;
                }
            }
            BackendUpdate::MessageDeleted {
                peer_id,
                message_id,
            } => {
                let mut targets = Vec::new();
                if peer_id.0 != 0 {
                    targets.push(peer_id);
                } else {
                    targets.extend(
                        self.state
                            .messages
                            .keys()
                            .filter(|(_, id)| *id == message_id)
                            .map(|(peer, _)| *peer),
                    );
                    targets.sort();
                    targets.dedup();
                }
                for peer in targets {
                    let removed_state = self.state.delete_message(peer, message_id);
                    let removed_store = match &self.store {
                        Some(store) => store
                            .delete_message(peer.0, message_id.0 as i64)
                            .await
                            .unwrap_or(false),
                        None => false,
                    };
                    if !removed_state && !removed_store {
                        continue;
                    }
                    self.emit_deleted_message(peer, message_id).await;
                }
            }
            BackendUpdate::ReadInbox {
                peer_id,
                max_message_id,
                unread_count,
            } => {
                let unread = unread_count.unwrap_or_else(|| {
                    self.state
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
                        .unwrap_or(0)
                });
                let max_changed = self.state.dialogs.get_mut(&peer_id).is_some_and(|dialog| {
                    let previous = dialog.read_inbox_max_id;
                    dialog.read_inbox_max_id = previous.max(max_message_id.0);
                    dialog.read_inbox_max_id != previous
                });
                let unread_changed = self.state.update_unread(peer_id, unread);
                if unread_changed || max_changed {
                    if let Some(dialog) = self.state.dialogs.get(&peer_id).cloned() {
                        self.persist_dialog(&dialog);
                    }
                }
                if unread_changed {
                    self.emit(Event::UnreadChanged {
                        peer_id,
                        unread_count: unread,
                    })
                    .await;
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
                for peer in self.state.merge_peers(std::slice::from_ref(&peer)) {
                    self.persist.enqueue_peer(&peer);
                    self.emit(Event::PeerUpdated { peer }).await;
                }
            }
            BackendUpdate::DialogPreview { peer_id, preview } => {
                self.state
                    .set_dialog_preview(peer_id, Some(preview.clone()));
                if let Some(dialog) = self.state.dialogs.get(&peer_id).cloned() {
                    self.persist_dialog(&dialog);
                }
                self.emit(Event::DialogPreviewUpdated { peer_id, preview })
                    .await;
            }
            BackendUpdate::DialogsChunk {
                dialogs,
                peers,
                previews,
            } => {
                let changed_peers = self.state.merge_peers(&peers);
                let changed_dialogs = self.state.merge_dialogs(&dialogs);
                for (peer_id, preview) in &previews {
                    self.state
                        .set_dialog_preview(*peer_id, Some(preview.clone()));
                }
                for peer in &changed_peers {
                    self.persist.enqueue_peer(peer);
                }
                for dialog in &changed_dialogs {
                    self.persist_dialog(dialog);
                }
                for (peer_id, preview) in previews {
                    self.emit(Event::DialogPreviewUpdated { peer_id, preview })
                        .await;
                }
                if !changed_dialogs.is_empty() || !changed_peers.is_empty() {
                    self.emit(Event::DialogsLoaded {
                        request_id: RequestId(0),
                        dialogs: changed_dialogs,
                        peers: changed_peers,
                    })
                    .await;
                }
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
            BackendUpdate::MessageReactions {
                peer_id,
                message_id,
                reactions,
            } => {
                let changed = self
                    .state
                    .messages
                    .get_mut(&(peer_id, message_id))
                    .is_some_and(|message| {
                        if message.reactions == reactions {
                            false
                        } else {
                            message.reactions = reactions.clone();
                            true
                        }
                    });
                if changed {
                    self.emit(Event::MessageReactionsUpdated {
                        peer_id,
                        message_id,
                        reactions,
                    })
                    .await;
                }
            }
            _ => {}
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
        let Some(record) = message_record(message) else {
            return;
        };
        if let Err(error) = store.upsert_message(record).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_messages_batch(&self, messages: &[Message]) {
        let Some(store) = &self.store else {
            return;
        };
        let records: Vec<NewMessage> = messages.iter().filter_map(message_record).collect();
        if records.is_empty() {
            return;
        }
        let batch = tgx_store::actor::PersistBatch {
            messages: records,
            ..Default::default()
        };
        if let Err(error) = store.persist_batch(batch).await {
            self.emit_error(None, ApiError::Storage(error.to_string()))
                .await;
        }
    }

    pub(super) async fn persist_dialogs_and_peers(&self, peers: &[Peer], dialogs: &[Dialog]) {
        let Some(store) = &self.store else {
            return;
        };
        if peers.is_empty() && dialogs.is_empty() {
            return;
        }
        let batch = tgx_store::actor::PersistBatch {
            peers: peers.iter().map(peer_record).collect(),
            dialogs: dialogs
                .iter()
                .map(|dialog| {
                    let preview = self
                        .state
                        .dialog_previews
                        .get(&dialog.peer_id)
                        .map(String::as_str);
                    dialog_record(dialog, preview)
                })
                .collect(),
            ..Default::default()
        };
        if let Err(error) = store.persist_batch(batch).await {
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

    pub(super) fn enqueue_unread_persist(&self, peer_id: PeerId) {
        let Some(dialog) = self.state.dialogs.get(&peer_id) else {
            return;
        };
        let unread = self.state.unread.get(&peer_id).copied().unwrap_or(0);
        let mut updated = dialog.clone();
        updated.unread_count = unread;
        self.persist_dialog(&updated);
    }
}
