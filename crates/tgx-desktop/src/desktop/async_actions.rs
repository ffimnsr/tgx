//! Non-blocking async desktop actions and runtime event application.
//!
//! Keeps SQLite queries, cache writes, and runtime commands completely off the
//! iced UI thread (no `block_on` in `Desktop::update`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use iced::Task;

use tgx_core::api::raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE;
use tgx_core::api::{Command, ConnectionState, Event};
use tgx_core::model::{AccountId, FolderId, MediaKind, Message as CoreMessage, MessageId, PeerId};
use tgx_desktop::composer::{ComposerSendPlan, DraftSnapshot, OutboxEntry};
use tgx_desktop::event_sync::EventSyncEffects;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::main_shell::{message_from_record, ACTIVE_FOLDER_SETTING};
use tgx_desktop::main_state::ChatOpenMode;
use tgx_desktop::media::ChunkRequestCallback;
use tgx_desktop::message_list::initial_window_limit;
use tgx_desktop::Screen;
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::StoreHandle;
use tgx_store::drafts::DraftRecord;
use tgx_store::messages::PageDirection;

use super::image_cache::{clear_image_caches, global_image_cache};
use super::{Desktop, Message};

impl Desktop {
    /// Handle a batch of push-delivered runtime events without blocking the UI.
    pub(super) fn handle_runtime_events(&mut self, events: Vec<Event>) -> Task<Message> {
        let manager_events = events.clone();
        let mut effects = EventSyncEffects::default();
        let mut screen_changed = false;
        let mut incoming_chunks = Vec::new();
        let mut store = None;
        let mut active_peer = None;

        if let Some(app) = self.app.as_mut() {
            for event in events {
                effects.extend(app.apply_runtime_event_sync(event));
            }
            incoming_chunks = std::mem::take(&mut app.main.incoming_stream_chunks);
            screen_changed = self.last_screen != Some(app.screen);
            store = app.store.clone();
            active_peer = app.main.chat_pane.peer_id;
        }

        for path in &effects.invalidated_images {
            global_image_cache().invalidate_path(path);
        }
        for path in &effects.retry_failed_images {
            global_image_cache().invalidate_failed_path(path);
        }

        let mut tasks = Vec::new();

        for chunk in incoming_chunks {
            let next_offsets = self.player.on_stream_chunk(
                chunk.peer_id,
                chunk.message_id,
                chunk.offset,
                chunk.bytes,
                chunk.total_size,
                chunk.eof,
            );
            for offset in next_offsets {
                tasks.push(self.dispatch_command(Command::StreamMediaChunk {
                    peer_id: chunk.peer_id,
                    message_id: chunk.message_id,
                    offset,
                    limit: MEDIA_STREAM_CHUNK_SIZE as u32,
                }));
            }
        }

        for command in effects.commands {
            tasks.push(self.dispatch_command(command));
        }

        tasks.push(self.handle_download_manager_runtime_events(&manager_events));

        if let Some(store) = store.clone() {
            if !effects.outbox_upserted.is_empty() || !effects.outbox_removed.is_empty() {
                tasks.push(persist_outbox_task(
                    store.clone(),
                    effects.outbox_upserted,
                    effects.outbox_removed,
                ));
            }
            if let Some((account_id, phone)) = effects.login_account {
                tasks.push(persist_login_account_task(store, account_id, phone));
            }
        }

        if let Some((peer_id, message_id)) = effects.resolved_open_chat {
            tasks.push(self.open_chat_non_blocking_with_mode(
                peer_id,
                message_id,
                ChatOpenMode::Forward,
            ));
        }

        if screen_changed {
            tasks.push(self.after_app_change());
        } else {
            self.sync_message_scroll();
            tasks.push(self.message_scroll_task());
            if self.scroll_thumb_deadline.is_none() {
                tasks.push(self.media_thumbnail_task());
            }
        }

        tasks.push(self.sync_call_bridge());

        if let Some(peer_id) = effects.history_loaded_peer {
            if active_peer == Some(peer_id) {
                if let Some(app) = self.app.as_ref() {
                    if !app.main.chat_pane.messages.is_empty() {
                        self.history_cache
                            .insert(peer_id, app.main.chat_pane.messages.clone());
                    }
                }
                if let Some(task) = self.scan_disk_thumbnails_for_active_chat(peer_id) {
                    tasks.push(task);
                }
            }
        }

        Task::batch(tasks)
    }

    /// Switch active chat instantaneously on the UI thread, hydrating cached
    /// SQLite messages, draft, and disk thumbnails asynchronously.
    pub(super) fn open_chat_non_blocking(
        &mut self,
        peer_id: PeerId,
        jump_message: Option<MessageId>,
    ) -> Task<Message> {
        self.open_chat_non_blocking_with_mode(peer_id, jump_message, ChatOpenMode::Replace)
    }

    pub(super) fn open_chat_non_blocking_with_mode(
        &mut self,
        peer_id: PeerId,
        jump_message: Option<MessageId>,
        mode: ChatOpenMode,
    ) -> Task<Message> {
        // Re-clicking the currently open chat must not wipe its loaded messages.
        let already_open = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.chat_pane.peer_id == Some(peer_id));
        if already_open {
            let mut jump_cmd = None;
            if let Some(app) = self.app.as_mut() {
                if mode == ChatOpenMode::Replace {
                    app.main.clear_chat_back_stack();
                }
                app.main.news.close();
                app.main.close_chat_list_menu();
                if let Some(message_id) = jump_message {
                    if !app.main.request_jump_to_message(peer_id, message_id) {
                        jump_cmd = Some(Command::LoadMessage {
                            peer_id,
                            message_id,
                        });
                    }
                }
            }
            self.sync_message_scroll();
            let mut tasks = vec![self.message_scroll_task()];
            if let Some(cmd) = jump_cmd {
                tasks.push(self.dispatch_command(cmd));
            }
            return Task::batch(tasks);
        }

        // Cancel an in-progress voice recording when leaving its originating chat.
        self.voice_recorder.cancel();
        if let Some(app) = self.app.as_mut() {
            app.main.voice.finish();
        }

        // Snapshot outgoing chat messages into the 64-chat LRU cache before switching.
        self.cancel_all_thumbnail_requests();
        if let Some(app) = self.app.as_ref() {
            if let Some(prev_peer) = app.main.chat_pane.peer_id {
                if !app.main.chat_pane.messages.is_empty() {
                    self.history_cache
                        .insert(prev_peer, app.main.chat_pane.messages.clone());
                }
            }
        }

        let cached_ram = self.history_cache.get(peer_id);
        let mut tasks = Vec::new();
        let initial_limit = initial_window_limit(self.message_scroll.viewport_height());
        self.info_tab = super::InfoTab::Overview;
        let info_tab = self.info_tab;
        let (store, self_peer_id, needs_store_history, prev_draft, outbox_cmds) = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.main.news.close();
            let local_only = app.main.chat_list.is_local_only_peer(peer_id);
            if app.main.chat_list.dialog(peer_id).is_none() && !local_only {
                if let Some(peer) = app.main.chat_list.peer(peer_id).cloned() {
                    app.ensure_chat_peer(peer);
                }
            }
            if app.main.chat_list.dialog(peer_id).is_none()
                && app.main.chat_list.peer(peer_id).is_none()
            {
                self.status_error = Some(MessageKey::MainChatNotFound);
                return Task::none();
            }
            let prev_draft = if app.main.chat_pane.peer_id.is_some() {
                let draft = app.main.composer.flush_draft();
                if draft.is_some() {
                    app.main.composer.mark_draft_saved();
                }
                draft
            } else {
                None
            };
            let self_peer_id = super::chat_cache::resolve_self_peer_id(app);
            app.main.open_chat_with_mode(peer_id, mode);
            if !app.main.chat_pane.cached_loaded {
                if let Some(messages) = cached_ram {
                    app.main.apply_cached_history(peer_id, messages);
                }
            }
            for entry in app.main.composer.outbox.pending_for_peer(peer_id) {
                app.main
                    .chat_pane
                    .upsert_message(entry.optimistic_message());
            }
            let mut commands = vec![Command::LoadHistory {
                peer_id,
                anchor: None,
                limit: initial_limit,
                direction: tgx_core::api::HistoryDirection::Older,
            }];
            if let Some(mark_read) = app.main.mark_read_command(peer_id) {
                commands.push(mark_read);
            }
            if let Some(message_id) = jump_message {
                if !app.main.request_jump_to_message(peer_id, message_id) {
                    commands.push(Command::LoadMessage {
                        peer_id,
                        message_id,
                    });
                }
            }
            if app.main.info_panel.is_some() {
                if let Some(command) =
                    super::community_actions::load_info_tab_command(app, peer_id, info_tab)
                {
                    commands.push(command);
                }
            }
            if app.main.info_panel == Some(tgx_desktop::main_state::InfoPanel::ChatInfo) {
                if let Some(command) = app.main.shared_media.load_command(peer_id) {
                    commands.push(command);
                }
            }
            (
                app.store.clone(),
                self_peer_id,
                !app.main.chat_pane.cached_loaded,
                prev_draft,
                commands,
            )
        };

        self.status_error = None;
        tasks.push(self.after_app_change());

        for command in outbox_cmds {
            tasks.push(self.dispatch_command(command));
        }

        if !needs_store_history {
            if let Some(task) = self.scan_disk_thumbnails_for_active_chat(peer_id) {
                tasks.push(task);
            }
        }

        if let Some(store) = store {
            if let Some(snapshot) = prev_draft {
                tasks.push(persist_draft_task(store.clone(), snapshot));
            }
            let cache_root = self.paths.cache_root.clone();
            tasks.push(Task::perform(
                async move {
                    let messages = if needs_store_history {
                        store
                            .page_messages(
                                peer_id.0,
                                None,
                                PageDirection::Older,
                                initial_limit as usize,
                            )
                            .await
                            .ok()
                            .map(|records| {
                                records
                                    .into_iter()
                                    .map(|record| message_from_record(record, self_peer_id))
                                    .collect::<Vec<CoreMessage>>()
                            })
                    } else {
                        None
                    };
                    let draft = store.get_draft(peer_id.0).await.ok().flatten();
                    let thumbs = match (cache_root, messages.as_ref()) {
                        (Some(root), Some(msgs)) => {
                            let ids: Vec<MessageId> = msgs
                                .iter()
                                .filter(|msg| msg.media.is_some())
                                .map(|msg| msg.id)
                                .collect();
                            tokio::task::spawn_blocking(move || {
                                scan_cached_thumb_ids(&root, peer_id, &ids)
                            })
                            .await
                            .unwrap_or_default()
                        }
                        _ => Vec::new(),
                    };
                    (peer_id, messages, draft, thumbs)
                },
                |(peer_id, messages, draft, cached_thumbs)| Message::ChatCacheHydrated {
                    peer_id,
                    messages,
                    draft,
                    cached_thumbs,
                },
            ));
        } else if needs_store_history {
            if let Some(task) = self.scan_disk_thumbnails_for_active_chat(peer_id) {
                tasks.push(task);
            }
        }

        Task::batch(tasks)
    }

    pub(super) fn handle_chat_history_prewarmed(
        &mut self,
        entries: Vec<(PeerId, Vec<CoreMessage>)>,
    ) -> Task<Message> {
        let mut active_hydrated = None;
        for (peer_id, messages) in entries {
            self.history_cache
                .insert_if_absent(peer_id, messages.clone());
            if let Some(app) = self.app.as_mut() {
                if app.main.chat_pane.peer_id == Some(peer_id)
                    && !app.main.chat_pane.cached_loaded
                    && !app.main.chat_pane.history_loaded
                    && !messages.is_empty()
                {
                    app.main.apply_cached_history(peer_id, messages);
                    if let Some((pending_peer, pending_message)) = app.main.pending_search_jump {
                        let _ = app
                            .main
                            .request_jump_to_message(pending_peer, pending_message);
                    }
                    for entry in app.main.composer.outbox.pending_for_peer(peer_id) {
                        app.main
                            .chat_pane
                            .upsert_message(entry.optimistic_message());
                    }
                    active_hydrated = Some(peer_id);
                }
            }
        }
        if let Some(peer_id) = active_hydrated {
            self.sync_message_scroll();
            let mut tasks = vec![self.message_scroll_task()];
            if let Some(task) = self.scan_disk_thumbnails_for_active_chat(peer_id) {
                tasks.push(task);
            }
            tasks.push(self.media_thumbnail_task());
            return Task::batch(tasks);
        }
        Task::none()
    }

    pub(super) fn handle_chat_cache_hydrated(
        &mut self,
        peer_id: PeerId,
        messages: Option<Vec<CoreMessage>>,
        draft: Option<DraftRecord>,
        cached_thumbs: Vec<(MessageId, String)>,
    ) -> Task<Message> {
        let mut synced = false;
        if let Some(app) = self.app.as_mut() {
            if app.main.chat_pane.peer_id != Some(peer_id) {
                return Task::none();
            }
            if let Some(messages) = messages {
                if !messages.is_empty() {
                    self.history_cache.insert(peer_id, messages.clone());
                }
                if !app.main.chat_pane.cached_loaded && !app.main.chat_pane.history_loaded {
                    app.main.apply_cached_history(peer_id, messages);
                    if let Some((pending_peer, pending_message)) = app.main.pending_search_jump {
                        let _ = app
                            .main
                            .request_jump_to_message(pending_peer, pending_message);
                    }
                    for entry in app.main.composer.outbox.pending_for_peer(peer_id) {
                        app.main
                            .chat_pane
                            .upsert_message(entry.optimistic_message());
                    }
                    synced = true;
                }
            }
            if app.main.composer.text.is_empty() && !app.main.composer.draft.is_dirty() {
                match draft {
                    Some(record) => app.main.composer.restore_draft(
                        record.text,
                        record.reply_to_message_id.map(|id| MessageId(id as i32)),
                    ),
                    None => app.main.composer.restore_draft(String::new(), None),
                }
            }
            for (msg_id, path) in cached_thumbs {
                app.main.chat_pane.apply_event(&Event::ThumbnailReady {
                    request_id: tgx_core::api::RequestId(0),
                    peer_id,
                    message_id: msg_id,
                    path,
                });
                synced = true;
            }
        }
        if synced {
            self.sync_message_scroll();
            let mut tasks = vec![self.message_scroll_task()];
            tasks.push(self.media_thumbnail_task());
            return Task::batch(tasks);
        }
        Task::none()
    }

    pub(super) fn scan_disk_thumbnails_for_active_chat(
        &self,
        peer_id: PeerId,
    ) -> Option<Task<Message>> {
        let cache_root = self.paths.cache_root.clone()?;
        let app = self.app.as_ref()?;
        if app.main.chat_pane.peer_id != Some(peer_id) {
            return None;
        }
        let missing: Vec<MessageId> = app
            .main
            .chat_pane
            .messages
            .iter()
            .filter(|msg| {
                msg.media.as_ref().is_some_and(|m| {
                    matches!(
                        m.kind,
                        MediaKind::Photo
                            | MediaKind::Document
                            | MediaKind::Video
                            | MediaKind::Animation
                            | MediaKind::VideoNote
                            | MediaKind::Sticker
                    )
                }) && app
                    .main
                    .chat_pane
                    .media
                    .get(msg.id)
                    .is_none_or(|state| state.thumbnail_path().is_none())
            })
            .map(|msg| msg.id)
            .collect();
        if missing.is_empty() {
            return None;
        }
        Some(Task::perform(
            async move {
                let found = tokio::task::spawn_blocking(move || {
                    scan_cached_thumb_ids(&cache_root, peer_id, &missing)
                })
                .await
                .unwrap_or_default();
                (peer_id, found)
            },
            |(peer_id, thumbs)| Message::DiskThumbnailsReady { peer_id, thumbs },
        ))
    }

    pub(super) fn handle_disk_thumbnails_ready(
        &mut self,
        peer_id: PeerId,
        thumbs: Vec<(MessageId, String)>,
    ) -> Task<Message> {
        if thumbs.is_empty() {
            return Task::none();
        }
        let mut any = false;
        if let Some(app) = self.app.as_mut() {
            if app.main.chat_pane.peer_id != Some(peer_id) {
                return Task::none();
            }
            for (message_id, path) in thumbs {
                app.main.chat_pane.apply_event(&Event::ThumbnailReady {
                    request_id: tgx_core::api::RequestId(0),
                    peer_id,
                    message_id,
                    path,
                });
                any = true;
            }
        }
        if any {
            self.sync_message_scroll();
        }
        Task::none()
    }

    pub(super) fn choose_folder_non_blocking(
        &mut self,
        folder_id: Option<FolderId>,
    ) -> Task<Message> {
        let (changed, store) = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            let changed = app.main.select_folder(folder_id);
            (changed, app.store.clone())
        };
        self.status_error = None;
        let mut tasks = vec![
            self.after_app_change(),
            self.dispatch_command(Command::LoadDialogs { folder_id }),
        ];
        if changed {
            tasks.push(super::views_chat_list::scroll_to_top());
        }
        if let Some(store) = store {
            let encoded = serde_json::to_string(&folder_id.map(|id| id.0))
                .unwrap_or_else(|_| "null".to_string());
            tasks.push(
                Task::future(async move {
                    let _ = store.set_setting_json(ACTIVE_FOLDER_SETTING, encoded).await;
                })
                .discard(),
            );
        }
        Task::batch(tasks)
    }

    pub(super) fn refresh_chats_non_blocking(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_ref() else {
                return Task::none();
            };
            match app.main.chat_list.refresh_command() {
                Ok(cmd) => cmd,
                Err(key) => {
                    self.status_error = Some(key);
                    return Task::none();
                }
            }
        };
        self.status_error = None;
        self.dispatch_command(command)
    }

    pub(super) fn jump_to_live_bottom_non_blocking(&mut self) -> Task<Message> {
        let limit = initial_window_limit(self.message_scroll.viewport_height());
        let (peer_id, command, store, self_peer_id) = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            let Some((peer_id, command)) = app.main.chat_pane.reset_to_live_bottom(limit) else {
                return Task::none();
            };
            let self_peer_id = app
                .self_peer
                .as_ref()
                .map(|peer| peer.id)
                .or(app.main.chat_pane.self_peer_id);
            (peer_id, command, app.store.clone(), self_peer_id)
        };
        self.sync_message_scroll();
        let mut tasks = vec![self.dispatch_command(command)];
        if let Some(store) = store {
            let cache_root = self.paths.cache_root.clone();
            tasks.push(Task::perform(
                async move {
                    let messages = store
                        .page_messages(peer_id.0, None, PageDirection::Older, limit as usize)
                        .await
                        .ok()
                        .map(|records| {
                            records
                                .into_iter()
                                .map(|r| message_from_record(r, self_peer_id))
                                .collect::<Vec<CoreMessage>>()
                        });
                    let thumbs = match (&cache_root, &messages) {
                        (Some(root), Some(msgs)) => scan_cached_thumbs(root, peer_id, msgs),
                        _ => Vec::new(),
                    };
                    (peer_id, messages, thumbs)
                },
                |(peer_id, messages, cached_thumbs)| Message::ChatCacheHydrated {
                    peer_id,
                    messages,
                    draft: None,
                    cached_thumbs,
                },
            ));
        }
        Task::batch(tasks)
    }

    pub(super) fn load_older_non_blocking(&mut self) -> Task<Message> {
        let command = {
            let Some(app) = self.app.as_mut() else {
                return Task::none();
            };
            app.main.load_older_history()
        };
        match command {
            Some(cmd) => self.dispatch_command(cmd),
            None => Task::none(),
        }
    }

    pub(super) fn send_composer_non_blocking(&mut self) -> Task<Message> {
        let now = Instant::now();
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        let online = app.main.chat_list.connection() == ConnectionState::Connected;
        let plan = match app.main.composer.build_send_plan(online) {
            Ok(plan) => plan,
            Err(key) => {
                self.status_error = Some(key);
                return Task::none();
            }
        };
        let store = app.store.clone();
        let mut tasks = Vec::new();
        let command = match plan {
            ComposerSendPlan::SendText {
                peer_id,
                text,
                reply_to,
                ..
            } => {
                let entry = app.main.composer.outbox.enqueue(
                    peer_id,
                    text.clone(),
                    reply_to,
                    tgx_core::session::unix_timestamp() as i64,
                );
                if app.main.chat_pane.peer_id == Some(peer_id) {
                    app.main
                        .chat_pane
                        .upsert_message(entry.optimistic_message());
                }
                if let Some(store) = store.clone() {
                    tasks.push(persist_outbox_task(store, vec![entry], Vec::new()));
                }
                Command::SendText {
                    peer_id,
                    text,
                    reply_to,
                }
            }
            edit_or_media => edit_or_media.to_command(),
        };
        app.main.composer.clear_after_send(now);
        if let Some(snapshot) = app.main.composer.flush_draft() {
            app.main.composer.mark_draft_saved();
            if let Some(store) = store {
                tasks.push(persist_draft_task(store, snapshot));
            }
        }
        self.status_error = None;
        tasks.push(self.after_app_change());
        tasks.push(self.dispatch_command(command));
        Task::batch(tasks)
    }

    pub(super) fn download_media_non_blocking(&mut self, message_id: MessageId) -> Task<Message> {
        self.enqueue_download_for_active_message(message_id, true)
    }

    pub(super) fn prefetch_media_non_blocking(&mut self, message_id: MessageId) -> Task<Message> {
        self.enqueue_download_for_active_message(message_id, false)
    }

    pub(super) fn confirm_clear_cache_non_blocking(&mut self) -> Task<Message> {
        clear_image_caches();
        self.history_cache.clear();
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        app.cancel_clear_cache();
        let Some(store) = app.store.clone() else {
            app.push_toast(MessageKey::SettingsCacheCleared, None, Instant::now());
            return Task::none();
        };
        let cache_root = app
            .cache_root
            .clone()
            .or_else(|| self.paths.cache_root.clone())
            .unwrap_or_else(|| std::env::temp_dir().join("tgx-media"));
        Task::perform(
            async move { store.clear_cache(cache_root).await.is_ok() },
            Message::CacheCleared,
        )
    }

    pub(super) fn confirm_logout_non_blocking(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        if !app.logout.visible {
            return Task::none();
        }
        let clear_local_data = app.logout.clear_local_data;
        let active_id = app.active_account.clone();
        let store = app.store.clone();
        let runtime = app.runtime.clone();
        let session_path = app.session_path.clone();
        app.logout.visible = false;
        app.screen = Screen::Intro;
        app.auth.reset_for_relogin();
        clear_image_caches();
        self.history_cache.clear();
        self.player.stop();
        self.video_frame_handle = None;
        self.media_viewer_open = false;
        self.voice_recorder.cancel();
        self.call_rtc.leave_group();
        self.call_rtc.clear_one_to_one();
        if let Some(app) = self.app.as_mut() {
            app.main.voice.finish();
            app.main.calls = tgx_desktop::calls::CallState::new();
        }

        let cleanup = Task::future(async move {
            if clear_local_data {
                if let Some(store) = store.clone() {
                    let _ = store.delete_local_data(true).await;
                }
            }
            if let Some(runtime) = runtime {
                if let Some(account_id) = active_id {
                    let _ = runtime.send(Command::LogoutAccount { account_id }).await;
                }
                let _ = runtime.shutdown().await;
            }
            if let Some(path) = session_path {
                let _ = tgx_core::session::clear_session(&path);
            }
        })
        .discard();
        Task::batch([self.after_app_change(), cleanup])
    }

    pub(super) fn switch_existing_account_non_blocking(&mut self) -> Task<Message> {
        let mut commands = Vec::new();
        if let Some(app) = self.app.as_mut() {
            if let Some(cmd) = app.switch_to_existing_account() {
                commands.push(cmd);
            }
            commands.extend(app.initialize_main());
            commands.push(Command::LoadSelf);
        }
        let mut tasks = vec![self.after_app_change()];
        for cmd in commands {
            tasks.push(self.dispatch_command(cmd));
        }
        Task::batch(tasks)
    }

    /// Build a zero-latency callback invoked from `SharedMediaStream` whenever
    /// GStreamer's HTTP reader needs byte ranges — pushes directly into
    /// `RuntimeHandle` without waiting for a UI tick.
    pub(super) fn stream_chunk_notifier(
        &self,
        peer_id: PeerId,
        message_id: MessageId,
    ) -> Option<ChunkRequestCallback> {
        let runtime = self.app.as_ref()?.runtime.clone()?;
        Some(Arc::new(move |offsets: Vec<u64>| {
            for offset in offsets {
                let cmd = Command::StreamMediaChunk {
                    peer_id,
                    message_id,
                    offset,
                    limit: MEDIA_STREAM_CHUNK_SIZE as u32,
                };
                if runtime.try_send(cmd.clone()).is_err() {
                    let rt = runtime.clone();
                    if let Ok(handle) = tokio::runtime::Handle::try_current() {
                        handle.spawn(async move {
                            let _ = rt.send(cmd).await;
                        });
                    }
                }
            }
        }))
    }
}

pub(super) fn persist_draft_task(store: StoreHandle, snapshot: DraftSnapshot) -> Task<Message> {
    Task::future(async move {
        if snapshot.text.is_empty() {
            let _ = store.delete_draft(snapshot.peer_id.0).await;
        } else {
            let _ = store
                .upsert_draft(DraftRecord {
                    peer_id: snapshot.peer_id.0,
                    text: snapshot.text,
                    reply_to_message_id: snapshot.reply_to_message_id.map(|id| id.0 as i64),
                    entities_json: "[]".to_string(),
                })
                .await;
        }
    })
    .discard()
}

fn persist_outbox_task(
    store: StoreHandle,
    upserted: Vec<OutboxEntry>,
    removed: Vec<String>,
) -> Task<Message> {
    Task::future(async move {
        for entry in upserted {
            let _ = store.upsert_outbox(entry.to_record()).await;
        }
        for local_id in removed {
            let _ = store.delete_outbox(local_id).await;
        }
    })
    .discard()
}

fn persist_login_account_task(
    store: StoreHandle,
    account_id: AccountId,
    phone: Option<String>,
) -> Task<Message> {
    Task::perform(
        async move {
            let numeric_id = account_id.0.parse::<i64>().unwrap_or(1);
            let record = AccountRecord {
                account_id: numeric_id,
                label: format!("Account {}", numeric_id),
                phone,
                user_id: None,
                is_active: true,
                sort_order: numeric_id,
            };
            let exists = store
                .list_accounts()
                .await
                .map(|accounts| accounts.iter().any(|a| a.account_id == numeric_id))
                .unwrap_or(false);
            if !exists {
                let _ = store.add_account(record).await;
            }
            let _ = store.activate_account(numeric_id).await;
            store.list_accounts().await.ok()
        },
        |accounts| match accounts {
            Some(accounts) => Message::AccountsSynced(accounts),
            None => Message::Noop,
        },
    )
}

fn scan_cached_thumbs(
    cache_root: &std::path::Path,
    peer_id: PeerId,
    messages: &[CoreMessage],
) -> Vec<(MessageId, String)> {
    let ids: Vec<MessageId> = messages
        .iter()
        .filter(|msg| msg.media.is_some())
        .map(|msg| msg.id)
        .collect();
    scan_cached_thumb_ids(cache_root, peer_id, &ids)
}

fn cached_thumbnail_is_usable(path: &std::path::Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if meta.len() == 0 {
        return false;
    }
    if meta.len() > tgx_core::thumbnail::THUMBNAIL_HEADER_SCAN_MAX_BYTES as u64 {
        return true;
    }
    std::fs::read(path)
        .map(|bytes| !tgx_core::thumbnail::thumbnail_bytes_are_stale(&bytes))
        .unwrap_or(false)
}

fn scan_cached_thumb_ids(
    cache_root: &std::path::Path,
    peer_id: PeerId,
    ids: &[MessageId],
) -> Vec<(MessageId, String)> {
    let dir = cache_root.join("thumbs");
    let mut found = Vec::new();
    for &msg_id in ids {
        let path: PathBuf = dir.join(format!("peer_{}_msg_{}.jpg", peer_id.0, msg_id.0));
        if cached_thumbnail_is_usable(&path) {
            found.push((msg_id, path.to_string_lossy().into_owned()));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_with_sof(width: u16, height: u16) -> Vec<u8> {
        vec![
            0xFF,
            0xD8,
            0xFF,
            0xC0,
            0x00,
            0x11,
            0x08,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            0x03,
            0x01,
            0x22,
            0x00,
            0x02,
            0x11,
            0x01,
            0x03,
            0x11,
            0x01,
            0xFF,
            0xD9,
        ]
    }

    #[test]
    fn scan_cached_thumb_ids_skips_low_resolution_lqip_cache() {
        let dir = tempfile::TempDir::new().unwrap();
        let thumbs = dir.path().join("thumbs");
        std::fs::create_dir_all(&thumbs).unwrap();
        std::fs::write(thumbs.join("peer_10_msg_1.jpg"), jpeg_with_sof(30, 40)).unwrap();
        std::fs::write(thumbs.join("peer_10_msg_2.jpg"), jpeg_with_sof(240, 320)).unwrap();

        let found = scan_cached_thumb_ids(dir.path(), PeerId(10), &[MessageId(1), MessageId(2)]);
        assert_eq!(
            found,
            vec![(
                MessageId(2),
                thumbs
                    .join("peer_10_msg_2.jpg")
                    .to_string_lossy()
                    .into_owned(),
            )]
        );
    }
}
