//! Desktop housekeeping tick: runtime timers, playback polling, and call
//! bridge synchronization.

use super::*;

impl Desktop {
    pub(super) fn tick(&mut self) -> Task<Message> {
        let now = Instant::now();
        let now_unix = tgx_core::session::unix_timestamp() as i64;
        let mut screen_changed = false;
        let mut qr_command = None;
        let mut draft_persist = None;
        let mut search_command = None;
        let mut chat_list_search_command = None;
        let mut global_search_commands = Vec::new();
        let mut tasks = Vec::new();

        if let Some(app) = self.app.as_mut() {
            app.tick_main();
            app.auth.tick_flood();
            app.tick_passcode(now);
            let _ = app.tick_toasts(now);
            if app.screen == Screen::Auth && app.runtime.is_some() {
                match app.auth.tick_qr(now_unix) {
                    tgx_desktop::auth::QrTickAction::Poll => {
                        qr_command = Some(Command::PollQrLogin);
                    }
                    tgx_desktop::auth::QrTickAction::RefreshExpired => {
                        qr_command = Some(Command::RequestQrLogin);
                    }
                    tgx_desktop::auth::QrTickAction::None => {}
                }
            }
            if let Some(snapshot) = app.main.composer.tick_draft(now) {
                app.main.composer.mark_draft_saved();
                if let Some(store) = app.store.clone() {
                    draft_persist = Some((store, snapshot));
                }
            }
            search_command = app.message_search_tick_command(now);
            chat_list_search_command = app.search_tick_command(now);
            if app.runtime.is_some() {
                global_search_commands = app.main.chat_list.global_search_commands();
            }
            screen_changed = self.last_screen != Some(app.screen);
        }

        self.player.poll();
        self.sync_video_frame_handle();
        tasks.push(self.poll_voice_recording());

        for (peer_id, message_id, offset) in self.player.take_stream_requests() {
            tasks.push(self.dispatch_command(Command::StreamMediaChunk {
                peer_id,
                message_id,
                offset,
                limit: tgx_core::api::raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE as u32,
            }));
        }
        if let Some((store, snapshot)) = draft_persist {
            tasks.push(async_actions::persist_draft_task(store, snapshot));
        }
        if let Some(command) = search_command {
            if let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) {
                tasks.push(Task::perform(
                    async move { runtime.send(command).await },
                    Message::ChatSearchStarted,
                ));
            }
        }
        if let Some(command) = chat_list_search_command {
            if let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) {
                tasks.push(Task::perform(
                    async move { runtime.send(command).await },
                    Message::ChatListSearchStarted,
                ));
            }
        }
        for command in global_search_commands {
            if let Some(runtime) = self.app.as_ref().and_then(|app| app.runtime.clone()) {
                tasks.push(Task::perform(
                    async move { runtime.send(command).await },
                    Message::ChatGlobalSearchStarted,
                ));
            }
        }
        if let Some(command) = qr_command {
            tasks.push(self.launch_auth_command(command));
        }
        let thumb_scan_ready = self
            .scroll_thumb_deadline
            .is_some_and(|deadline| now >= deadline);
        if thumb_scan_ready {
            self.scroll_thumb_deadline = None;
        }

        tasks.push(self.sync_call_bridge());

        if screen_changed {
            tasks.push(self.after_app_change());
        } else {
            self.sync_message_scroll();
            tasks.push(self.message_scroll_task());
            if self.scroll_thumb_deadline.is_none() {
                tasks.push(self.media_thumbnail_task());
            }
        }

        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }
}
