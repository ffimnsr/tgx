//! Native GStreamer voice-message recorder (TD-403).
//!
//! Captures the default microphone into Ogg Opus (`opusenc ! oggmux`) while a
//! parallel `appsink` branch computes peak buckets for live waveform rendering
//! and the final Telegram `documentAttributeAudio.waveform` metadata.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use tgx_core::model::VoiceWaveform;

/// Maximum voice-message recording duration (5 minutes).
pub const MAX_VOICE_RECORDING_SECS: u32 = 300;
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: i32 = 1;
/// One waveform peak bucket every 50 ms.
const BUCKET_SAMPLES: u32 = SAMPLE_RATE / 20;
const MAX_PEAKS: usize = MAX_VOICE_RECORDING_SECS as usize * 20;

static GST_INIT: OnceLock<Result<(), String>> = OnceLock::new();
static NEXT_RECORDING_ID: AtomicU64 = AtomicU64::new(1);

fn ensure_gst_initialized() -> Result<(), String> {
    GST_INIT
        .get_or_init(|| gst::init().map_err(|error| format!("GStreamer init failed: {error}")))
        .clone()
}

/// Result of a completed recording ready to upload via `Command::SendVoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedVoice {
    pub path: PathBuf,
    pub duration_secs: u32,
    pub waveform: VoiceWaveform,
}

/// Live recording progress consumed by the composer UI.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingSnapshot {
    pub elapsed_ms: u64,
    pub level: f32,
    pub waveform: VoiceWaveform,
    pub auto_stopped: bool,
}

#[derive(Debug, Clone, Default)]
struct CaptureStats {
    samples: u64,
    peaks: Vec<f32>,
    bucket_peak: f32,
    bucket_count: u32,
    level: f32,
    auto_stopped: bool,
}

impl CaptureStats {
    fn push_s16_le(&mut self, bytes: &[u8]) {
        if self.auto_stopped {
            return;
        }
        for chunk in bytes.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes(*chunk);
            let magnitude = (sample as f32 / i16::MAX as f32).abs();
            self.samples = self.samples.saturating_add(1);
            self.bucket_peak = self.bucket_peak.max(magnitude);
            self.level = self.level.max(magnitude);
            self.bucket_count = self.bucket_count.saturating_add(1);
            if self.bucket_count >= BUCKET_SAMPLES {
                self.flush_bucket();
            }
            if self.samples >= MAX_VOICE_RECORDING_SECS as u64 * SAMPLE_RATE as u64 {
                self.flush_bucket();
                self.auto_stopped = true;
                break;
            }
        }
    }

    fn flush_bucket(&mut self) {
        if self.peaks.len() < MAX_PEAKS {
            self.peaks.push(self.bucket_peak);
        }
        self.bucket_peak = 0.0;
        self.bucket_count = 0;
    }

    fn elapsed_ms(&self) -> u64 {
        self.samples.saturating_mul(1000) / SAMPLE_RATE as u64
    }

    fn waveform(&self) -> VoiceWaveform {
        let mut peaks = self.peaks.clone();
        if self.bucket_count > 0 {
            peaks.push(self.bucket_peak);
        }
        VoiceWaveform::from_peaks(&peaks, tgx_core::model::MAX_WAVEFORM_BARS)
    }

    fn duration_secs(&self) -> u32 {
        if self.samples == 0 {
            return 0;
        }
        self.samples.div_ceil(SAMPLE_RATE as u64) as u32
    }

    fn snapshot(&self) -> RecordingSnapshot {
        RecordingSnapshot {
            elapsed_ms: self.elapsed_ms(),
            level: self.level,
            waveform: self.waveform(),
            auto_stopped: self.auto_stopped,
        }
    }
}

struct ActiveRecording {
    pipeline: gst::Pipeline,
    stats: Arc<Mutex<CaptureStats>>,
    path: PathBuf,
}

/// Stateful microphone recorder. Only one recording can be active at a time.
#[derive(Default)]
pub struct VoiceRecorder {
    active: Option<ActiveRecording>,
}

impl VoiceRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Start capturing into a unique Ogg Opus file under `output_dir`.
    pub fn start(&mut self, output_dir: &Path) -> Result<(), String> {
        self.start_with_source(output_dir, "autoaudiosrc")
    }

    fn start_with_source(&mut self, output_dir: &Path, source: &str) -> Result<(), String> {
        if self.active.is_some() {
            self.cancel();
        }
        ensure_gst_initialized()?;
        std::fs::create_dir_all(output_dir)
            .map_err(|error| format!("Failed to create voice directory: {error}"))?;
        let id = NEXT_RECORDING_ID.fetch_add(1, Ordering::Relaxed);
        let path = output_dir.join(format!("voice-{}-{}.ogg", std::process::id(), id));
        let stats = Arc::new(Mutex::new(CaptureStats::default()));
        let pipeline = build_recording_pipeline(&path, source, Arc::clone(&stats))?;
        if let Err(error) = pipeline.set_state(gst::State::Playing) {
            let _ = pipeline.set_state(gst::State::Null);
            let _ = std::fs::remove_file(&path);
            return Err(format!("Failed to start voice recording: {error:?}"));
        }
        self.active = Some(ActiveRecording {
            pipeline,
            stats,
            path,
        });
        Ok(())
    }

    /// Poll live capture state and pipeline errors.
    pub fn poll(&mut self) -> Option<Result<RecordingSnapshot, String>> {
        let active = self.active.as_mut()?;
        if let Some(bus) = active.pipeline.bus() {
            while let Some(message) = bus.pop() {
                if let gst::MessageView::Error(error) = message.view() {
                    let detail = format!("Voice recording error: {}", error.error());
                    let _ = active.pipeline.set_state(gst::State::Null);
                    active.pipeline = gst::Pipeline::new();
                    return Some(Err(detail));
                }
            }
        }
        let snapshot = active
            .stats
            .lock()
            .map_err(|_| "Voice recorder state lock poisoned".to_string())
            .map(|stats| stats.snapshot());
        Some(snapshot)
    }

    /// Stop capture and return the finalized Ogg Opus file with waveform.
    pub fn stop(&mut self) -> Result<RecordedVoice, String> {
        let Some(active) = self.active.take() else {
            return Err("No active voice recording".to_string());
        };
        let _ = active.pipeline.set_state(gst::State::Null);
        let stats = active
            .stats
            .lock()
            .map_err(|_| "Voice recorder state lock poisoned".to_string())?
            .clone();
        let duration_secs = stats.duration_secs();
        if duration_secs == 0 {
            let _ = std::fs::remove_file(&active.path);
            return Err("Recording was too short".to_string());
        }
        let file_size = std::fs::metadata(&active.path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        if file_size == 0 {
            let _ = std::fs::remove_file(&active.path);
            return Err("Recording produced no audio data".to_string());
        }
        Ok(RecordedVoice {
            path: active.path,
            duration_secs,
            waveform: stats.waveform(),
        })
    }

    /// Abort capture and remove the partial file.
    pub fn cancel(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        let _ = active.pipeline.set_state(gst::State::Null);
        let _ = std::fs::remove_file(&active.path);
    }
}

impl Drop for VoiceRecorder {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn build_recording_pipeline(
    path: &Path,
    source_name: &str,
    stats: Arc<Mutex<CaptureStats>>,
) -> Result<gst::Pipeline, String> {
    let path_str = path
        .to_str()
        .ok_or_else(|| "Recording path is not valid UTF-8".to_string())?;
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make(source_name)
        .build()
        .map_err(|error| format!("Audio source '{source_name}' unavailable: {error}"))?;
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let caps = gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("rate", SAMPLE_RATE as i32)
        .field("channels", CHANNELS)
        .build();
    let capsfilter = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
        .map_err(|error| format!("capsfilter unavailable: {error}"))?;
    let tee = make("tee")?;

    let encode_queue = make("queue")?;
    let opusenc = make("opusenc")?;
    opusenc.set_property_from_str("bitrate", "24000");
    let oggmux = make("oggmux")?;
    let filesink = gst::ElementFactory::make("filesink")
        .property("location", path_str)
        .build()
        .map_err(|error| format!("filesink unavailable: {error}"))?;

    let stats_queue = make("queue")?;
    let appsink = gst_app::AppSink::builder()
        .caps(&caps)
        .drop(false)
        .max_buffers(8)
        .build();
    let stats_cb = Arc::clone(&stats);
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                if let Ok(mut stats) = stats_cb.lock() {
                    stats.push_s16_le(map.as_slice());
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let appsink_element: gst::Element = appsink.clone().upcast();

    pipeline
        .add_many([
            &source,
            &convert,
            &resample,
            &capsfilter,
            &tee,
            &encode_queue,
            &opusenc,
            &oggmux,
            &filesink,
            &stats_queue,
            &appsink_element,
        ])
        .map_err(|error| format!("Failed to assemble recording pipeline: {error}"))?;
    gst::Element::link_many([&source, &convert, &resample, &capsfilter, &tee])
        .map_err(|error| format!("Failed to link capture pipeline: {error}"))?;
    gst::Element::link_many([&encode_queue, &opusenc, &oggmux, &filesink])
        .map_err(|error| format!("Failed to link encoder branch: {error}"))?;
    gst::Element::link_many([&stats_queue, &appsink_element])
        .map_err(|error| format!("Failed to link waveform branch: {error}"))?;

    link_tee_branch(&tee, &encode_queue)?;
    link_tee_branch(&tee, &stats_queue)?;
    Ok(pipeline)
}

fn make(name: &str) -> Result<gst::Element, String> {
    gst::ElementFactory::make(name)
        .build()
        .map_err(|error| format!("GStreamer element '{name}' unavailable: {error}"))
}

fn link_tee_branch(tee: &gst::Element, target: &gst::Element) -> Result<(), String> {
    let tee_pad = tee
        .request_pad_simple("src_%u")
        .ok_or_else(|| "Failed to request tee source pad".to_string())?;
    let sink_pad = target
        .static_pad("sink")
        .ok_or_else(|| "Tee branch has no sink pad".to_string())?;
    tee_pad
        .link(&sink_pad)
        .map_err(|error| format!("Failed to link recording tee branch: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_stats_buckets_peaks_and_limits_duration() {
        let mut stats = CaptureStats::default();
        let mut bytes = Vec::new();
        for _ in 0..BUCKET_SAMPLES {
            bytes.extend_from_slice(&i16::MAX.to_le_bytes());
        }
        stats.push_s16_le(&bytes);
        assert_eq!(stats.peaks.len(), 1);
        assert_eq!(stats.peaks[0], 1.0);
        assert_eq!(stats.elapsed_ms(), 50);
        assert_eq!(stats.duration_secs(), 1);
        let waveform = stats.waveform();
        assert!(!waveform.is_empty());
        assert!(waveform.as_bytes().iter().all(|value| *value == 31));
    }

    #[test]
    fn stop_without_start_reports_error() {
        let mut recorder = VoiceRecorder::new();
        assert!(recorder.stop().is_err());
        assert!(recorder.poll().is_none());
        recorder.cancel();
    }
}
