//! Desktop actions for voice-message recording and upload (TD-403).

use iced::Task;

use tgx_core::api::Command;

use super::{Desktop, Message};

impl Desktop {
    pub(super) fn handle_voice_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleVoiceRecording => {
                if self
                    .app
                    .as_ref()
                    .is_some_and(|app| app.main.voice.is_recording())
                {
                    self.finish_voice_recording()
                } else {
                    self.start_voice_recording()
                }
            }
            Message::CancelVoiceRecording => {
                self.voice_recorder.cancel();
                if let Some(app) = self.app.as_mut() {
                    app.main.voice.finish();
                }
                Task::none()
            }
            Message::FinishVoiceRecording => self.finish_voice_recording(),
            _ => Task::none(),
        }
    }

    fn start_voice_recording(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            return Task::none();
        };
        app.main.voice.clear_error();
        let Some(peer_id) = app.main.chat_pane.peer_id else {
            app.main
                .voice
                .fail("Open a chat before recording a voice message");
            return Task::none();
        };
        if !app.main.active_send_permissions().can_send_media {
            app.main
                .voice
                .fail("You cannot send voice messages in this chat");
            return Task::none();
        }
        let dir = self
            .paths
            .cache_root
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("tgx-media"))
            .join("voice-recordings");
        match self.voice_recorder.start(&dir) {
            Ok(()) => {
                let _ = peer_id;
                app.main.voice.start();
            }
            Err(error) => app.main.voice.fail(error),
        }
        Task::none()
    }

    fn finish_voice_recording(&mut self) -> Task<Message> {
        let Some(app) = self.app.as_mut() else {
            self.voice_recorder.cancel();
            return Task::none();
        };
        let Some(peer_id) = app.main.chat_pane.peer_id else {
            self.voice_recorder.cancel();
            app.main.voice.finish();
            return Task::none();
        };
        match self.voice_recorder.stop() {
            Ok(recorded) => {
                let path = recorded.path.to_string_lossy().into_owned();
                let waveform = recorded.waveform.to_telegram_bytes();
                app.main.voice.finish();
                self.dispatch_command(Command::SendVoice {
                    peer_id,
                    path,
                    duration_secs: recorded.duration_secs,
                    waveform,
                })
            }
            Err(error) => {
                app.main.voice.fail(error);
                Task::none()
            }
        }
    }

    /// Poll the live capture pipeline; called from the housekeeping tick while
    /// a recording is active.
    pub(super) fn poll_voice_recording(&mut self) -> Task<Message> {
        let active = self
            .app
            .as_ref()
            .is_some_and(|app| app.main.voice.is_recording());
        if !active {
            return Task::none();
        }
        match self.voice_recorder.poll() {
            Some(Ok(snapshot)) => {
                let auto_stopped = snapshot.auto_stopped;
                if let Some(app) = self.app.as_mut() {
                    app.main.voice.update(&snapshot);
                }
                if auto_stopped {
                    return self.finish_voice_recording();
                }
            }
            Some(Err(error)) => {
                self.voice_recorder.cancel();
                if let Some(app) = self.app.as_mut() {
                    app.main.voice.fail(error);
                }
            }
            None => {
                if let Some(app) = self.app.as_mut() {
                    app.main.voice.finish();
                }
            }
        }
        Task::none()
    }
}
