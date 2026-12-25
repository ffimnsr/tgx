//! Main-shell wiring for [`App`]: cached chat list hydration, chat selection,
//! folder persistence, shortcuts, menu routing, window state, and recovery.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use tgx_core::api::{ApiError, Command, Event, RequestId};
use tgx_core::model::{
    Dialog, Folder, FolderId, Media, Message, MessageEntity, MessageId, Peer, PeerId, PeerKind,
    SendState,
};
use tgx_store::chats::{DialogRecord, FolderRecord, PeerRecord};
use tgx_store::drafts::DraftRecord;
use tgx_store::messages::{MessageRecord, PageDirection};
use tgx_store::outbox::OutboxRecord;

use crate::app::{App, Screen};
use crate::chat_list::{ChatContextAction, ChatSearchTab, ContextActionOutcome};
use crate::composer::{ComposerSendPlan, DraftSnapshot, Outbox, OutboxEntry};
use crate::error_boundary::{RecoveryAction, RecoveryOutcome, RecoveryScreen, StartupFailure};
use crate::i18n::MessageKey;
use crate::main_state::{ShortcutOutcome, HISTORY_PAGE_LIMIT};
use crate::menu::{MenuAction, MenuRoute};
use crate::message_list::{
    HistoryKey, HistoryKeyOutcome, MessageActionOutcome, MessageContextAction,
};
use crate::shortcuts::KeyChord;
use crate::theme::SystemTheme;
use crate::window::{DisplayBounds, WindowState};

pub const ACTIVE_FOLDER_SETTING: &str = "chat_list.active_folder";

impl App {
    /// Commands that populate the main shell after entering `Screen::Main`.
    pub fn initialize_main(&mut self) -> Vec<Command> {
        self.main.folder_id = self.main.chat_list.active_folder();
        vec![
            Command::LoadFolders,
            Command::LoadDialogs {
                folder_id: self.main.folder_id,
            },
        ]
    }

    /// Load the cached chat list/folders/peers from the store so offline
    /// startup shows rows without blocking on the network.
    pub async fn load_cached_chat_list(&mut self) -> Result<(), ApiError> {
        let Some(store) = self.store.clone() else {
            self.main.chat_list.set_loading(false);
            self.main.refresh_screens();
            return Ok(());
        };
        let dialogs = store
            .list_dialogs(None)
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let peers = store
            .list_peers()
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let folders = store
            .list_folders()
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let stored_folder = store
            .get_setting_json(ACTIVE_FOLDER_SETTING)
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        let active_folder = stored_folder
            .and_then(|(value, _)| serde_json::from_str::<Option<i32>>(&value).ok())
            .flatten()
            .map(FolderId);

        let missing_preview_peers: Vec<i64> = dialogs
            .iter()
            .filter(|record| {
                record
                    .last_message_preview
                    .as_deref()
                    .is_none_or(|preview| preview.trim().is_empty())
            })
            .map(|record| record.peer_id)
            .collect();
        let fallback_previews: HashMap<i64, String> = if missing_preview_peers.is_empty() {
            HashMap::new()
        } else {
            store
                .page_messages_batch(missing_preview_peers, 1)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(peer_id, records)| {
                    let message = message_from_record(records.into_iter().next()?, None);
                    message.preview_line().map(|preview| (peer_id, preview))
                })
                .collect()
        };
        let mut previews = Vec::new();
        let mut converted_dialogs = Vec::with_capacity(dialogs.len());
        for record in dialogs {
            if let Some(preview) = record
                .last_message_preview
                .as_ref()
                .filter(|preview| !preview.trim().is_empty())
                .cloned()
                .or_else(|| fallback_previews.get(&record.peer_id).cloned())
            {
                previews.push((PeerId(record.peer_id), preview));
            }
            converted_dialogs.push(dialog_from_record(record));
        }
        let mut converted_peers: Vec<Peer> = peers.into_iter().map(peer_from_record).collect();
        if let Some(cache_root) = &self.cache_root {
            let cached_avatars = tgx_store::avatars::scan_cached_avatars(cache_root);
            for peer in &mut converted_peers {
                if peer.avatar_ref.is_none() {
                    peer.avatar_ref = cached_avatars.get(&peer.id.0).cloned();
                }
            }
        }
        let converted_folders: Vec<Folder> = folders.into_iter().map(folder_from_record).collect();

        self.main
            .chat_list
            .apply_cached(converted_dialogs, converted_peers, previews);
        self.main.chat_list.apply_folders(converted_folders);
        self.main.folder_id = active_folder;
        self.main.chat_list.set_active_folder(active_folder);
        self.load_outbox().await?;
        self.main.refresh_screens();
        if self.first_cached_paint_at.is_none() {
            self.first_cached_paint_at = Some(std::time::Instant::now());
        }
        Ok(())
    }

    /// Restore durable outbox entries from the store.
    pub async fn load_outbox(&mut self) -> Result<(), ApiError> {
        let Some(store) = self.store.clone() else {
            return Ok(());
        };
        let records: Vec<OutboxRecord> = store
            .list_outbox()
            .await
            .map_err(|error| ApiError::Storage(error.to_string()))?;
        self.main.composer.outbox = Outbox::from_records(records);
        Ok(())
    }

    async fn persist_outbox_entry(&self, entry: &OutboxEntry) -> Result<(), ApiError> {
        if let Some(store) = self.store.clone() {
            store
                .upsert_outbox(entry.to_record())
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        }
        Ok(())
    }

    pub(crate) async fn persist_outbox_reconcile(
        &self,
        upserted: &[OutboxEntry],
        removed: &[String],
    ) -> Result<(), ApiError> {
        for entry in upserted {
            self.persist_outbox_entry(entry).await?;
        }
        if let Some(store) = self.store.clone() {
            for local_id in removed {
                store
                    .delete_outbox(local_id.clone())
                    .await
                    .map_err(|error| ApiError::Storage(error.to_string()))?;
            }
        }
        Ok(())
    }

    async fn persist_draft_snapshot(&self, snapshot: &DraftSnapshot) -> Result<(), ApiError> {
        let Some(store) = self.store.clone() else {
            return Ok(());
        };
        if snapshot.text.is_empty() {
            store
                .delete_draft(snapshot.peer_id.0)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        } else {
            store
                .upsert_draft(DraftRecord {
                    peer_id: snapshot.peer_id.0,
                    text: snapshot.text.clone(),
                    reply_to_message_id: snapshot.reply_to_message_id.map(|id| id.0 as i64),
                    entities_json: "[]".to_string(),
                })
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        }
        Ok(())
    }

    /// Persist the pending composer draft immediately (used on chat switch and
    /// shutdown).
    pub async fn flush_composer_draft(&mut self) -> Result<Option<DraftSnapshot>, ApiError> {
        let Some(snapshot) = self.main.composer.flush_draft() else {
            return Ok(None);
        };
        self.persist_draft_snapshot(&snapshot).await?;
        self.main.composer.mark_draft_saved();
        Ok(Some(snapshot))
    }

    /// Poll the draft debounce timer and persist when due.
    pub async fn tick_composer_draft(
        &mut self,
        now: Instant,
    ) -> Result<Option<DraftSnapshot>, ApiError> {
        let Some(snapshot) = self.main.composer.tick_draft(now) else {
            return Ok(None);
        };
        self.persist_draft_snapshot(&snapshot).await?;
        self.main.composer.mark_draft_saved();
        Ok(Some(snapshot))
    }

    async fn load_draft_for_peer(&mut self, peer_id: PeerId) -> Result<(), ApiError> {
        let draft = if let Some(store) = self.store.clone() {
            store
                .get_draft(peer_id.0)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?
        } else {
            None
        };
        match draft {
            Some(record) => self.main.composer.restore_draft(
                record.text,
                record.reply_to_message_id.map(|id| MessageId(id as i32)),
            ),
            None => self.main.composer.restore_draft(String::new(), None),
        }
        Ok(())
    }

    /// Switch the active folder, filter the cached list, and persist the
    /// selection for the next startup.
    pub async fn select_folder(
        &mut self,
        folder_id: Option<FolderId>,
    ) -> Result<Command, ApiError> {
        self.main.select_folder(folder_id);
        if let Some(store) = self.store.clone() {
            let encoded = serde_json::to_string(&folder_id.map(|id| id.0))
                .unwrap_or_else(|_| "null".to_string());
            store
                .set_setting_json(ACTIVE_FOLDER_SETTING, encoded)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        }
        Ok(Command::LoadDialogs { folder_id })
    }

    /// Select a chat: load cached history immediately, mark it read, focus the
    /// composer, and request the live history page.
    pub async fn select_chat(&mut self, peer_id: PeerId) -> Result<Vec<Command>, MessageKey> {
        self.select_chat_with_mode(peer_id, crate::main_state::ChatOpenMode::Replace)
            .await
    }

    pub async fn select_chat_with_mode(
        &mut self,
        peer_id: PeerId,
        mode: crate::main_state::ChatOpenMode,
    ) -> Result<Vec<Command>, MessageKey> {
        if self.main.chat_list.dialog(peer_id).is_none() {
            return Err(MessageKey::MainChatNotFound);
        }
        if self.main.chat_pane.peer_id.is_some() {
            self.flush_composer_draft()
                .await
                .map_err(|_| MessageKey::MainErrorTitle)?;
        }
        let self_peer_id = self
            .self_peer
            .as_ref()
            .map(|peer| peer.id)
            .or(self.main.chat_pane.self_peer_id)
            .or_else(|| {
                self.active_account
                    .as_ref()
                    .and_then(|id| id.0.parse::<i64>().ok())
                    .map(PeerId)
            });
        self.main.open_chat_with_mode(peer_id, mode);
        if !self.main.chat_pane.cached_loaded {
            if let Some(store) = self.store.clone() {
                if let Ok(records) = store
                    .page_messages(
                        peer_id.0,
                        None,
                        PageDirection::Older,
                        HISTORY_PAGE_LIMIT as usize,
                    )
                    .await
                {
                    let messages: Vec<Message> = records
                        .into_iter()
                        .map(|record| message_from_record(record, self_peer_id))
                        .collect();
                    self.main.apply_cached_history(peer_id, messages);
                }
            }
        }
        self.load_draft_for_peer(peer_id)
            .await
            .map_err(|_| MessageKey::MainErrorTitle)?;
        for entry in self.main.composer.outbox.pending_for_peer(peer_id) {
            self.main
                .chat_pane
                .upsert_message(entry.optimistic_message());
        }
        let mut commands = vec![self.main.load_history_command(peer_id)];
        if let Some(mark_read) = self.main.mark_read_command(peer_id) {
            commands.push(mark_read);
        }
        Ok(commands)
    }

    /// Resolve a key chord against the main shell shortcuts.
    pub fn handle_shortcut(&mut self, chord: KeyChord) -> ShortcutOutcome {
        if self.screen != Screen::Main {
            return ShortcutOutcome::Ignored;
        }
        match self.main.shortcuts.resolve(chord) {
            Some(shortcut) => self.main.apply_shortcut(shortcut),
            None => ShortcutOutcome::Ignored,
        }
    }

    pub fn open_app_menu(&mut self) {
        self.main.open_menu();
    }

    pub fn activate_menu_action(&mut self, action: MenuAction) -> MenuRoute {
        let route = self.main.activate_menu(action);
        if route == MenuRoute::LogoutPrompt {
            self.request_logout();
        }
        route
    }

    pub fn on_os_theme_changed(&mut self, system: SystemTheme) -> bool {
        self.theme.on_os_theme_changed(system)
    }

    /// Clamp restored window geometry to available displays and apply width
    /// breakpoints to the main shell.
    pub fn restore_window(&mut self, displays: &[DisplayBounds]) -> WindowState {
        self.window = self.window.clamp_to_displays(displays);
        self.main.apply_width(self.window.width);
        self.window
    }

    pub fn set_window_state(&mut self, state: WindowState) {
        self.window = state;
        self.main.apply_width(state.width);
    }

    pub fn save_window_state(&mut self) -> std::io::Result<()> {
        self.window.save(&self.window_state_path)
    }

    pub fn set_cache_root(&mut self, path: PathBuf) {
        self.cache_root = Some(path);
        self.init_media_cache();
    }

    pub fn enter_recovery(&mut self, failure: StartupFailure) {
        self.recovery = Some(RecoveryScreen::new(failure));
        self.screen = Screen::Recovery;
    }

    pub async fn recover(&mut self, action: RecoveryAction) -> Result<RecoveryOutcome, ApiError> {
        match action {
            RecoveryAction::Retry => {
                if let Some(recovery) = self.recovery.as_mut() {
                    recovery.attempts += 1;
                }
                self.recovery = None;
                self.screen = Screen::Boot;
                self.boot_status = crate::app::BootStatus::Loading;
                Ok(RecoveryOutcome::Retry)
            }
            RecoveryAction::Quit => {
                self.should_quit = true;
                Ok(RecoveryOutcome::Quit)
            }
            RecoveryAction::ClearCache => {
                if let (Some(store), Some(cache_root)) =
                    (self.store.clone(), self.cache_root.clone())
                {
                    store
                        .clear_cache(cache_root)
                        .await
                        .map_err(|error| ApiError::Storage(error.to_string()))?;
                }
                Ok(RecoveryOutcome::ClearCacheRequested)
            }
        }
    }

    /// Advance the connection banner flood-wait countdown.
    pub fn tick_main(&mut self) {
        self.main.banner.tick();
        self.main.refresh_screens();
    }

    /// Update the chat-list search query (input seam for the UI search field).
    pub fn set_search_query(&mut self, query: impl Into<String>, now: Instant) -> bool {
        self.main.set_search_query(query, now)
    }

    /// Select a chat-list search category tab.
    pub fn set_search_tab(&mut self, tab: ChatSearchTab) -> bool {
        self.main.set_search_tab(tab)
    }

    /// Poll the local search debounce timer. Returns the command to send when
    /// the debounce elapsed; the caller sends it and records the request id
    /// with [`Self::note_search_request`].
    pub fn search_tick_command(&mut self, now: Instant) -> Option<Command> {
        self.main.chat_list.tick_search(now)
    }

    pub fn note_search_request(&mut self, request_id: RequestId) {
        self.main.chat_list.begin_search_request(request_id);
    }

    /// Run the debounced search against the attached runtime.
    pub async fn run_search_tick(&mut self, now: Instant) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.search_tick_command(now) else {
            return Ok(None);
        };
        let request_id = self.send_command(command).await?;
        self.note_search_request(request_id);
        Ok(Some(request_id))
    }

    /// Refresh the chat list through the runtime when online; offline startup
    /// keeps cached rows and reports the retry affordance instead.
    pub async fn refresh_chat_list(&mut self) -> Result<RequestId, MessageKey> {
        let command = self.main.chat_list.refresh_command()?;
        self.send_command(command)
            .await
            .map_err(|_| MessageKey::MainErrorTitle)
    }

    pub async fn perform_context_action(
        &mut self,
        peer_id: PeerId,
        action: ChatContextAction,
    ) -> Result<Option<RequestId>, MessageKey> {
        match self.main.context_action(peer_id, action) {
            ContextActionOutcome::Command(command) => self
                .send_command(command)
                .await
                .map(Some)
                .map_err(|_| MessageKey::MainErrorTitle),
            ContextActionOutcome::Deferred { message, .. }
            | ContextActionOutcome::Error { message } => Err(message),
        }
    }

    /// Request the next older history page when one is not already in flight.
    pub async fn load_older_history(&mut self) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.load_older_history() else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    /// Request the next newer history page when one is not already in flight.
    pub async fn load_newer_history(&mut self) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.load_newer_history() else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    /// Recover from an update cursor gap by reloading the latest page.
    pub async fn recover_history_gap(&mut self) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.recover_history_gap() else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    /// Observe visible messages and flush the bounded mark-read debounce.
    pub async fn poll_read_receipts(
        &mut self,
        now: Instant,
    ) -> Result<Option<RequestId>, ApiError> {
        self.main.update_visible_read(now);
        let Some(command) = self.main.tick_read(now) else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    /// Route a message context action to a runtime command, composer target,
    /// or destructive confirmation. Download requests are tracked by request
    /// id so progress/finished events can update the media placeholder.
    pub async fn perform_message_action(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        action: MessageContextAction,
        forward_to: Option<PeerId>,
    ) -> Result<MessageActionOutcome, ApiError> {
        let outcome = self
            .main
            .perform_message_action(peer_id, message_id, action, forward_to);
        match &outcome {
            MessageActionOutcome::Reply { message_id } => {
                self.main.composer.begin_reply(*message_id);
            }
            MessageActionOutcome::Edit { message_id, text } => {
                self.main.composer.begin_edit(*message_id, text.clone());
            }
            _ => {}
        }
        if let MessageActionOutcome::Command(command) = &outcome {
            let request_id = self.send_command(command.clone()).await?;
            if matches!(action, MessageContextAction::Download) {
                self.main
                    .chat_pane
                    .note_download_request(request_id, message_id);
            }
        }
        Ok(outcome)
    }

    /// Confirm the pending destructive delete and send it to the runtime.
    pub async fn confirm_delete(&mut self) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.confirm_pending_delete() else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    pub fn cancel_delete(&mut self) {
        self.main.cancel_pending_delete();
    }

    pub fn open_message_context_menu(&mut self, message_id: MessageId) -> bool {
        self.main.chat_pane.open_context_menu(message_id).is_some()
    }

    pub fn handle_history_key(&mut self, key: HistoryKey) -> HistoryKeyOutcome {
        self.main.handle_history_key(key)
    }

    pub fn toggle_header_search(&mut self) -> bool {
        self.main.toggle_header_search()
    }

    pub fn toggle_header_menu(&mut self) -> bool {
        self.main.toggle_header_menu()
    }

    pub fn set_message_viewport(&mut self, height: f32) {
        self.main.chat_pane.set_viewport_height(height);
    }

    pub fn scroll_messages(&mut self, delta: f32) {
        self.main.chat_pane.scroll_by(delta);
    }

    pub fn jump_to_bottom(&mut self) -> Option<MessageId> {
        self.main.jump_to_bottom()
    }

    pub fn jump_to_message(&mut self, message_id: MessageId) -> bool {
        self.main.jump_to_message(message_id)
    }

    pub fn jump_to_unread(&mut self) -> Option<MessageId> {
        self.main.jump_to_unread()
    }

    /// Update composer text and return the debounced typing command when due.
    pub fn set_composer_text(&mut self, text: impl Into<String>, now: Instant) -> Option<Command> {
        self.main.composer.set_text(text, now);
        self.main.composer.on_text_changed(now)
    }

    /// Update composer text and send the typing command through the runtime.
    pub async fn update_composer_text(
        &mut self,
        text: impl Into<String>,
        now: Instant,
    ) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.set_composer_text(text, now) else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    /// Validate and send the composer content. Text sends create a durable
    /// optimistic outbox entry and local message before hitting the runtime.
    pub async fn send_composer(
        &mut self,
        online: bool,
        now: Instant,
    ) -> Result<Option<RequestId>, MessageKey> {
        let plan = self.main.composer.build_send_plan(online)?;
        match plan {
            ComposerSendPlan::SendText {
                peer_id,
                text,
                reply_to,
                ..
            } => {
                let entry = self.main.composer.outbox.enqueue(
                    peer_id,
                    text.clone(),
                    reply_to,
                    tgx_core::session::unix_timestamp() as i64,
                );
                self.persist_outbox_entry(&entry)
                    .await
                    .map_err(|_| MessageKey::MainErrorTitle)?;
                if self.main.chat_pane.peer_id == Some(peer_id) {
                    self.main
                        .chat_pane
                        .upsert_message(entry.optimistic_message());
                }
                self.main.composer.sending = true;
                let command = Command::SendText {
                    peer_id,
                    text,
                    reply_to,
                };
                match self.send_command(command).await {
                    Ok(request_id) => {
                        self.main.composer.sending = false;
                        self.main.composer.clear_after_send(now);
                        let _ = self.flush_composer_draft().await;
                        Ok(Some(request_id))
                    }
                    Err(error) => {
                        self.main.composer.sending = false;
                        if let Some(failed) = self
                            .main
                            .composer
                            .outbox
                            .mark_failed_by_local_id(&entry.local_id, error.to_string())
                        {
                            let _ = self.persist_outbox_entry(&failed).await;
                            if self.main.chat_pane.peer_id == Some(peer_id) {
                                self.main
                                    .chat_pane
                                    .upsert_message(failed.optimistic_message());
                            }
                        }
                        self.main.composer.error = Some(MessageKey::ComposerSendFailed);
                        Err(MessageKey::ComposerSendFailed)
                    }
                }
            }
            edit_or_media => {
                let command = edit_or_media.to_command();
                self.main.composer.sending = true;
                match self.send_command(command).await {
                    Ok(request_id) => {
                        self.main.composer.sending = false;
                        self.main.composer.clear_after_send(now);
                        let _ = self.flush_composer_draft().await;
                        Ok(Some(request_id))
                    }
                    Err(_) => {
                        self.main.composer.sending = false;
                        self.main.composer.error = Some(MessageKey::ComposerSendFailed);
                        Err(MessageKey::ComposerSendFailed)
                    }
                }
            }
        }
    }

    /// Retry a failed outbox entry, updating its optimistic message in place.
    pub async fn retry_outbox_entry(
        &mut self,
        local_id: &str,
    ) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.composer.outbox.retry(local_id) else {
            return Ok(None);
        };
        if let Some(entry) = self.main.composer.outbox.entry(local_id).cloned() {
            self.persist_outbox_entry(&entry).await?;
            if self.main.chat_pane.peer_id == Some(entry.peer_id) {
                self.main
                    .chat_pane
                    .upsert_message(entry.optimistic_message());
            }
        }
        match self.send_command(command).await {
            Ok(request_id) => Ok(Some(request_id)),
            Err(error) => {
                if let Some(failed) = self
                    .main
                    .composer
                    .outbox
                    .mark_failed_by_local_id(local_id, error.to_string())
                {
                    let _ = self.persist_outbox_entry(&failed).await;
                    if self.main.chat_pane.peer_id == Some(failed.peer_id) {
                        self.main
                            .chat_pane
                            .upsert_message(failed.optimistic_message());
                    }
                }
                Err(error)
            }
        }
    }

    /// Discard a failed outbox entry and its local message.
    pub async fn discard_outbox_entry(&mut self, local_id: &str) -> Result<bool, ApiError> {
        let Some(entry) = self.main.composer.outbox.discard(local_id) else {
            return Ok(false);
        };
        self.main
            .chat_pane
            .remove_local_id(&tgx_core::model::LocalMessageId(entry.local_id.clone()));
        if let Some(store) = self.store.clone() {
            store
                .delete_outbox(entry.local_id)
                .await
                .map_err(|error| ApiError::Storage(error.to_string()))?;
        }
        Ok(true)
    }

    /// Enqueue and start uploads for the current composer attachments.
    pub async fn start_uploads(&mut self) -> Result<Vec<RequestId>, ApiError> {
        let jobs = self.main.composer.enqueue_uploads();
        let mut request_ids = Vec::new();
        for (id, command) in jobs {
            let request_id = self.send_command(command).await?;
            self.main.composer.uploads.mark_request(id, request_id);
            request_ids.push(request_id);
        }
        Ok(request_ids)
    }

    pub async fn cancel_upload(&mut self, id: u64) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.composer.uploads.cancel(id) else {
            return Ok(None);
        };
        self.send_command(command).await.map(Some)
    }

    pub async fn retry_upload(&mut self, id: u64) -> Result<Option<RequestId>, ApiError> {
        let Some(command) = self.main.composer.uploads.retry(id) else {
            return Ok(None);
        };
        let request_id = self.send_command(command).await?;
        self.main.composer.uploads.mark_request(id, request_id);
        Ok(Some(request_id))
    }

    pub(crate) fn reconcile_outbox_event(
        &mut self,
        event: Event,
    ) -> (Event, Vec<Command>, Vec<OutboxEntry>, Vec<String>) {
        let mut commands = Vec::new();
        let mut upserted = Vec::new();
        let mut removed = Vec::new();
        let reconciled = match event {
            Event::MessageUpserted { mut message } => {
                if let Some(desktop_id) = self.main.composer.outbox.on_message_upserted(&message) {
                    message.local_id = Some(desktop_id.clone());
                    if let Some(entry) = self.main.composer.outbox.entry(&desktop_id.0).cloned() {
                        upserted.push(entry.clone());
                        if self.main.chat_pane.peer_id == Some(entry.peer_id) {
                            self.main
                                .chat_pane
                                .upsert_message(entry.optimistic_message());
                        }
                    }
                }
                Event::MessageUpserted { message }
            }
            Event::MessageSendAcked {
                local_id,
                mut message,
            } => {
                if let Some(entry) = self.main.composer.outbox.on_acked(&local_id) {
                    let desktop_id = tgx_core::model::LocalMessageId(entry.local_id.clone());
                    message.local_id = Some(desktop_id.clone());
                    removed.push(entry.local_id);
                    Event::MessageSendAcked {
                        local_id: desktop_id,
                        message,
                    }
                } else {
                    Event::MessageSendAcked { local_id, message }
                }
            }
            Event::MessageSendFailed { local_id, error } => {
                if let Some(entry) = self
                    .main
                    .composer
                    .outbox
                    .on_failed(&local_id, &error.to_string())
                {
                    upserted.push(entry.clone());
                    Event::MessageSendFailed {
                        local_id: tgx_core::model::LocalMessageId(entry.local_id),
                        error,
                    }
                } else {
                    Event::MessageSendFailed { local_id, error }
                }
            }
            Event::Reconnected { request_id } => {
                let retries = self.main.composer.outbox.retry_all_on_reconnect();
                for (local_id, command) in retries {
                    if let Some(entry) = self.main.composer.outbox.entry(&local_id).cloned() {
                        upserted.push(entry.clone());
                        if self.main.chat_pane.peer_id == Some(entry.peer_id) {
                            self.main
                                .chat_pane
                                .upsert_message(entry.optimistic_message());
                        }
                    }
                    commands.push(command);
                }
                Event::Reconnected { request_id }
            }
            other => other,
        };
        (reconciled, commands, upserted, removed)
    }
}

fn dialog_from_record(record: DialogRecord) -> Dialog {
    Dialog {
        peer_id: PeerId(record.peer_id),
        folder_id: (record.folder_id != 0).then_some(FolderId(record.folder_id as i32)),
        pinned: record.pinned,
        unread_count: record.unread_count.max(0) as u32,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        last_message_id: record.last_message_id.map(|id| MessageId(id as i32)),
        last_message_date: None,
        mute_until: None,
        sort_key: record.order_key,
    }
}

fn peer_from_record(record: PeerRecord) -> Peer {
    let kind = match record.kind.as_str() {
        "user" => PeerKind::User,
        "bot" => PeerKind::Bot,
        "group" => PeerKind::Group,
        "supergroup" => PeerKind::Supergroup,
        "channel" => PeerKind::Channel,
        _ => PeerKind::Unknown,
    };
    let display_name = record
        .title
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| record.username.clone())
        .unwrap_or_else(|| format!("Chat {}", record.peer_id));
    Peer {
        id: PeerId(record.peer_id),
        kind,
        username: record.username,
        display_name,
        phone: record.phone,
        avatar_ref: None,
        send_permissions: None,
    }
}

fn folder_from_record(record: FolderRecord) -> Folder {
    let rules = serde_json::from_str(&record.rules_json).unwrap_or_default();
    Folder {
        id: FolderId(record.folder_id as i32),
        title: record.title,
        emoticon: None,
        order: record.sort_order as i32,
        rules,
    }
}

pub fn message_from_record(record: MessageRecord, self_peer_id: Option<PeerId>) -> Message {
    let entities: Vec<MessageEntity> =
        serde_json::from_str(&record.entities_json).unwrap_or_default();
    let media: Option<Media> = record
        .media_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok());
    let outbound = record.outbound
        || record.sender_id == Some(0)
        || (self_peer_id.is_some() && record.sender_id.map(PeerId) == self_peer_id);
    Message {
        id: MessageId(record.message_id as i32),
        peer_id: PeerId(record.peer_id),
        sender_id: record.sender_id.map(PeerId),
        date: record.date,
        edit_date: record.edited_at,
        text: record.text,
        entities,
        media,
        reply_to_message_id: record.reply_to_message_id.map(|id| MessageId(id as i32)),
        grouped_id: record.grouped_id,
        forward_from: record
            .forward_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok()),
        outbound,
        service: record.service,
        reactions: Vec::new(),
        comments: None,
        send_state: SendState::Sent,
        local_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_conversions_preserve_ids_and_names() {
        let dialog = dialog_from_record(DialogRecord {
            peer_id: 7,
            folder_id: 2,
            pinned: true,
            order_key: 55,
            unread_count: 3,
            unread_mention_count: 0,
            unread_reactions_count: 0,
            last_message_id: Some(99),
            last_message_preview: Some("hi".into()),
        });
        assert_eq!(dialog.peer_id, PeerId(7));
        assert_eq!(dialog.folder_id, Some(FolderId(2)));
        assert_eq!(dialog.last_message_id, Some(MessageId(99)));
        assert_eq!(dialog.unread_count, 3);

        let peer = peer_from_record(PeerRecord {
            peer_id: 7,
            kind: "user".into(),
            access_hash: None,
            username: Some("ada".into()),
            title: None,
            phone: None,
        });
        assert_eq!(peer.display_name, "ada");
        assert_eq!(peer.kind, PeerKind::User);

        let folder = folder_from_record(FolderRecord {
            folder_id: 2,
            title: "Work".into(),
            kind: "custom".into(),
            sort_order: 1,
            rules_json: "[{\"kind\":\"peer\",\"value\":\"7\",\"include\":true}]".into(),
        });
        assert_eq!(folder.id, FolderId(2));
        assert_eq!(folder.rules.len(), 1);

        let message = message_from_record(
            MessageRecord {
                peer_id: 7,
                message_id: 99,
                sender_id: Some(7),
                date: 100,
                edited_at: None,
                text: "hello".into(),
                service: None,
                grouped_id: None,
                entities_json: "[]".into(),
                media_json: None,
                reply_to_message_id: None,
                forward_json: None,
                dedupe_key: None,
                outbound: false,
                deleted: false,
            },
            Some(PeerId(1)),
        );
        assert_eq!(message.id, MessageId(99));
        assert!(!message.outbound);

        let outbound_msg = message_from_record(
            MessageRecord {
                peer_id: 7,
                message_id: 100,
                sender_id: Some(1),
                date: 101,
                edited_at: None,
                text: "my reply".into(),
                service: None,
                grouped_id: None,
                entities_json: "[]".into(),
                media_json: None,
                reply_to_message_id: None,
                forward_json: None,
                dedupe_key: None,
                outbound: true,
                deleted: false,
            },
            Some(PeerId(1)),
        );
        assert!(outbound_msg.outbound);
        assert_eq!(message.text, "hello");
    }
}
