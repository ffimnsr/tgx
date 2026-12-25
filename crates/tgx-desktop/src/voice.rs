//! Voice-message recording UI state (TD-403).

use tgx_core::model::VoiceWaveform;

use crate::media::RecordingSnapshot;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum VoiceCapturePhase {
    #[default]
    Idle,
    Recording,
    Failed(String),
}

/// Composer state for an active or failed voice recording.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VoiceState {
    pub phase: VoiceCapturePhase,
    pub elapsed_ms: u64,
    pub level: f32,
    pub waveform: VoiceWaveform,
}

impl VoiceState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_recording(&self) -> bool {
        self.phase == VoiceCapturePhase::Recording
    }

    /// True while a housekeeping tick is needed for live wave updates.
    pub fn is_active(&self) -> bool {
        self.is_recording()
    }

    pub fn start(&mut self) {
        self.phase = VoiceCapturePhase::Recording;
        self.elapsed_ms = 0;
        self.level = 0.0;
        self.waveform = VoiceWaveform::default();
    }

    pub fn update(&mut self, snapshot: &RecordingSnapshot) {
        if !self.is_recording() {
            return;
        }
        self.elapsed_ms = snapshot.elapsed_ms;
        self.level = snapshot.level;
        self.waveform = snapshot.waveform.clone();
    }

    pub fn finish(&mut self) {
        self.phase = VoiceCapturePhase::Idle;
        self.elapsed_ms = 0;
        self.level = 0.0;
        self.waveform = VoiceWaveform::default();
    }

    pub fn fail(&mut self, error: impl Into<String>) {
        self.finish();
        self.phase = VoiceCapturePhase::Failed(error.into());
    }

    pub fn clear_error(&mut self) {
        if matches!(self.phase, VoiceCapturePhase::Failed(_)) {
            self.phase = VoiceCapturePhase::Idle;
        }
    }

    pub fn error(&self) -> Option<&str> {
        match &self.phase {
            VoiceCapturePhase::Failed(error) => Some(error),
            _ => None,
        }
    }

    /// `mm:ss` elapsed label used by the recording strip.
    pub fn elapsed_label(&self) -> String {
        let total_secs = self.elapsed_ms / 1000;
        format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
    }

    /// Bars (0..=1) for the live recording strip.
    pub fn display_bars(&self) -> Vec<f32> {
        self.waveform.display_bars(32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_state_tracks_recording_snapshot_and_errors() {
        let mut state = VoiceState::new();
        assert!(!state.is_active());
        state.start();
        assert!(state.is_active());
        state.update(&RecordingSnapshot {
            elapsed_ms: 12_400,
            level: 0.8,
            waveform: VoiceWaveform::new([0, 16, 31]),
            auto_stopped: false,
        });
        assert_eq!(state.elapsed_label(), "00:12");
        assert_eq!(state.waveform.as_bytes(), &[0, 16, 31]);
        assert_eq!(state.display_bars().len(), 32);

        state.finish();
        assert!(!state.is_active());
        assert_eq!(state.elapsed_label(), "00:00");
        state.fail("microphone unavailable");
        assert_eq!(state.error(), Some("microphone unavailable"));
        state.clear_error();
        assert_eq!(state.error(), None);
    }
}
