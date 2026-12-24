//! Native audio/video playback engine (GStreamer) and deterministic playback
//! controller state machine (TD-402 / TD-415).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use iced::advanced::graphics::core::Bytes;
use iced::widget::image;
use tgx_core::model::{MediaKind, MessageId, PeerId};
use tokio::sync::watch;

use super::stream::ProgressiveMediaBuffer;
use super::stream_server::{ChunkRequestCallback, SharedMediaStream, StreamServer};

const MAX_VIDEO_FRAME_WIDTH: i32 = 1280;
const MAX_VIDEO_FRAME_HEIGHT: i32 = 720;

static GST_INIT: OnceLock<Result<(), String>> = OnceLock::new();

fn ensure_gst_initialized() -> Result<(), String> {
    GST_INIT
        .get_or_init(|| gst::init().map_err(|e| format!("GStreamer init failed: {e}")))
        .clone()
}

/// High-level playback lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error(String),
}

/// Metadata identifying the currently active audio or video item.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlaybackTarget {
    pub peer_id: PeerId,
    pub message_id: MessageId,
    pub kind: MediaKind,
    pub title: String,
    pub source_path: Option<PathBuf>,
    pub total_bytes: Option<u64>,
    pub duration_secs: Option<f64>,
}

impl MediaPlaybackTarget {
    pub fn is_video(&self) -> bool {
        matches!(
            self.kind,
            MediaKind::Video | MediaKind::Animation | MediaKind::VideoNote
        )
    }

    pub fn is_audio(&self) -> bool {
        matches!(self.kind, MediaKind::Audio | MediaKind::Voice)
    }
}

/// Decoded RGBA video frame ready for `iced::widget::image::Handle::from_rgba`.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Bytes,
    pub seq: u64,
}

/// Replace the cached frame image handle only when a new GStreamer frame
/// sequence arrives. Reusing the handle avoids re-uploading identical frames.
pub fn update_video_frame_handle(
    cached: &mut Option<(u64, image::Handle)>,
    frame: Option<Arc<VideoFrame>>,
) -> bool {
    let Some(frame) = frame else {
        return cached.take().is_some();
    };
    if cached.as_ref().is_some_and(|(seq, _)| *seq == frame.seq) {
        return false;
    }
    let handle = image::Handle::from_rgba(frame.width, frame.height, frame.rgba.clone());
    *cached = Some((frame.seq, handle));
    true
}

/// Immutable UI snapshot polled by the iced view layer.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackSnapshot {
    pub target: Option<MediaPlaybackTarget>,
    pub status: PlaybackStatus,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub buffered_ratio: f32,
    pub has_video: bool,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            target: None,
            status: PlaybackStatus::Idle,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume: 1.0,
            muted: false,
            buffered_ratio: 0.0,
            has_video: false,
        }
    }
}

/// Native GStreamer playback pipeline supporting local audio/video files with
/// RGBA frame extraction for in-app iced rendering.
struct GstPipelineHandle {
    playbin: gst::Element,
    latest_frame: Arc<Mutex<Option<Arc<VideoFrame>>>>,
    frame_rx: Option<watch::Receiver<u64>>,
    pipeline_id: usize,
}

static NEXT_PIPELINE_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn extract_rgba_bytes(raw: &[u8], width: u32, height: u32, stride: usize) -> Option<Bytes> {
    let row_bytes = (width as usize).checked_mul(4)?;
    let total = row_bytes.checked_mul(height as usize)?;
    if stride == row_bytes {
        let slice = raw.get(..total)?;
        return Some(Bytes::copy_from_slice(slice));
    }
    let mut rgba = Vec::with_capacity(total);
    for row in 0..height as usize {
        let start = row.checked_mul(stride)?;
        let end = start.checked_add(row_bytes)?;
        rgba.extend_from_slice(raw.get(start..end)?);
    }
    (rgba.len() == total).then(|| Bytes::from(rgba))
}

fn video_frame_caps() -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", "RGBA")
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field("width", gst::IntRange::new(1, MAX_VIDEO_FRAME_WIDTH))
        .field("height", gst::IntRange::new(1, MAX_VIDEO_FRAME_HEIGHT))
        .build()
}

fn build_video_sink(appsink: &gst_app::AppSink) -> gst::Element {
    let bin = gst::Bin::new();
    let Ok(convert) = gst::ElementFactory::make("videoconvert").build() else {
        return appsink.clone().upcast();
    };
    let Ok(scale) = gst::ElementFactory::make("videoscale").build() else {
        return appsink.clone().upcast();
    };
    let caps = video_frame_caps();
    let Ok(capsfilter) = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
    else {
        return appsink.clone().upcast();
    };
    let appsink_elem: gst::Element = appsink.clone().upcast();
    if bin
        .add_many([&convert, &scale, &capsfilter, &appsink_elem])
        .is_err()
        || gst::Element::link_many([&convert, &scale, &capsfilter, &appsink_elem]).is_err()
    {
        return appsink.clone().upcast();
    }
    if let Some(sink_pad) = convert.static_pad("sink") {
        if let Ok(ghost) = gst::GhostPad::with_target(&sink_pad) {
            if bin.add_pad(&ghost).is_ok() {
                return bin.upcast();
            }
        }
    }
    appsink.clone().upcast()
}

impl GstPipelineHandle {
    fn open_file(path: &Path, with_video: bool) -> Result<Self, String> {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let uri = file_path_to_uri(&abs)?;
        Self::open_uri(&uri, with_video, true)
    }

    fn open_uri(uri: &str, with_video: bool, start_playing: bool) -> Result<Self, String> {
        ensure_gst_initialized()?;
        let playbin = gst::ElementFactory::make("playbin")
            .property("uri", uri)
            .build()
            .map_err(|e| format!("Failed to construct GStreamer playbin: {e}"))?;

        let latest_frame: Arc<Mutex<Option<Arc<VideoFrame>>>> = Arc::new(Mutex::new(None));
        let mut frame_rx = None;

        if with_video {
            let (tx, rx) = watch::channel(0u64);
            frame_rx = Some(rx);
            let appsink = gst_app::AppSink::builder()
                .caps(&video_frame_caps())
                .drop(true)
                .max_buffers(2)
                .sync(true)
                .build();

            let frame_slot = Arc::clone(&latest_frame);
            let seq = Arc::new(std::sync::atomic::AtomicU64::new(0));
            appsink.set_callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let caps = sample.caps().ok_or(gst::FlowError::Error)?;
                        let info = gst_video::VideoInfo::from_caps(caps)
                            .map_err(|_| gst::FlowError::Error)?;
                        let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                        let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                        let width = info.width();
                        let height = info.height();
                        let stride = info.stride()[0] as usize;
                        if let Some(rgba) =
                            extract_rgba_bytes(map.as_slice(), width, height, stride)
                        {
                            let next_seq =
                                seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            if let Ok(mut guard) = frame_slot.lock() {
                                *guard = Some(Arc::new(VideoFrame {
                                    width,
                                    height,
                                    rgba,
                                    seq: next_seq,
                                }));
                            }
                            let _ = tx.send(next_seq);
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
            let video_sink = build_video_sink(&appsink);
            playbin.set_property("video-sink", &video_sink);
        } else if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
            playbin.set_property("video-sink", &fakesink);
        }

        if start_playing {
            playbin
                .set_state(gst::State::Playing)
                .map_err(|e| format!("Failed to start GStreamer playback: {e:?}"))?;
        }

        Ok(Self {
            playbin,
            latest_frame,
            frame_rx,
            pipeline_id: NEXT_PIPELINE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        })
    }

    fn set_playing(&self, playing: bool) -> Result<(), String> {
        let target = if playing {
            gst::State::Playing
        } else {
            gst::State::Paused
        };
        self.playbin
            .set_state(target)
            .map(|_| ())
            .map_err(|e| format!("Failed to change playback state: {e:?}"))
    }

    fn seek_secs(&self, secs: f64) {
        let clamped = secs.max(0.0);
        let ns = (clamped * 1_000_000_000.0) as u64;
        let _ = self.playbin.seek_simple(
            gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
            gst::ClockTime::from_nseconds(ns),
        );
    }

    fn set_volume(&self, volume: f64) {
        self.playbin.set_property("volume", volume.clamp(0.0, 1.0));
    }

    fn set_muted(&self, muted: bool) {
        self.playbin.set_property("mute", muted);
    }

    fn query_position_duration(&self) -> (Option<f64>, Option<f64>) {
        let pos = self
            .playbin
            .query_position::<gst::ClockTime>()
            .map(|t| t.nseconds() as f64 / 1_000_000_000.0);
        let dur = self
            .playbin
            .query_duration::<gst::ClockTime>()
            .map(|t| t.nseconds() as f64 / 1_000_000_000.0);
        (pos, dur)
    }

    fn poll_bus(&self) -> Option<PlaybackStatus> {
        let bus = self.playbin.bus()?;
        let mut update = None;
        while let Some(msg) = bus.pop() {
            match msg.view() {
                gst::MessageView::Eos(_) => {
                    update = Some(PlaybackStatus::Ended);
                }
                gst::MessageView::Error(err) => {
                    update = Some(PlaybackStatus::Error(err.error().to_string()));
                }
                gst::MessageView::Buffering(buf) if buf.percent() < 100 => {
                    update = Some(PlaybackStatus::Buffering);
                }
                _ => {}
            }
        }
        update
    }

    fn latest_frame(&self) -> Option<Arc<VideoFrame>> {
        self.latest_frame.lock().ok().and_then(|g| g.clone())
    }
}

impl Drop for GstPipelineHandle {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
    }
}

fn file_path_to_uri(path: &Path) -> Result<String, String> {
    let raw = path
        .to_str()
        .ok_or_else(|| "Media path is not valid UTF-8".to_string())?;
    let mut encoded = String::with_capacity(raw.len() + 8);
    encoded.push_str("file://");
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            other => {
                use std::fmt::Write;
                let _ = write!(encoded, "%{other:02X}");
            }
        }
    }
    Ok(encoded)
}

/// High-level media playback controller combining progressive chunk streaming
/// (`ProgressiveMediaBuffer`) and native GStreamer audio/video playback.
pub struct MediaPlaybackController {
    snapshot: PlaybackSnapshot,
    stream: Option<Arc<SharedMediaStream>>,
    stream_server: Option<StreamServer>,
    pipeline: Option<GstPipelineHandle>,
    pipeline_started: bool,
    pending_seek_secs: Option<f64>,
}

impl Default for MediaPlaybackController {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaPlaybackController {
    pub fn new() -> Self {
        Self {
            snapshot: PlaybackSnapshot::default(),
            stream: None,
            stream_server: None,
            pipeline: None,
            pipeline_started: false,
            pending_seek_secs: None,
        }
    }

    pub fn snapshot(&self) -> &PlaybackSnapshot {
        &self.snapshot
    }

    pub fn latest_video_frame(&self) -> Option<Arc<VideoFrame>> {
        self.pipeline
            .as_ref()
            .and_then(GstPipelineHandle::latest_frame)
    }

    /// Subscribe to frame-sequence notifications emitted directly from
    /// GStreamer's `appsink` callback so UI redraws follow native video FPS.
    pub fn video_frame_subscription(&self) -> Option<(usize, watch::Receiver<u64>)> {
        let pipe = self.pipeline.as_ref()?;
        let rx = pipe.frame_rx.as_ref()?.clone();
        Some((pipe.pipeline_id, rx))
    }

    pub fn is_active_for(&self, peer_id: PeerId, message_id: MessageId) -> bool {
        self.snapshot
            .target
            .as_ref()
            .is_some_and(|t| t.peer_id == peer_id && t.message_id == message_id)
    }

    /// Start playing a local media file immediately via GStreamer.
    pub fn play_local_file(&mut self, target: MediaPlaybackTarget, path: PathBuf) {
        self.stop();
        let with_video = target.is_video();
        let duration = target.duration_secs.unwrap_or(0.0);
        self.snapshot.target = Some(MediaPlaybackTarget {
            source_path: Some(path.clone()),
            ..target
        });
        self.snapshot.duration_secs = duration;
        self.snapshot.position_secs = 0.0;
        self.snapshot.buffered_ratio = 1.0;
        self.snapshot.has_video = with_video;

        match GstPipelineHandle::open_file(&path, with_video) {
            Ok(pipe) => {
                pipe.set_volume(self.snapshot.volume);
                pipe.set_muted(self.snapshot.muted);
                self.pipeline = Some(pipe);
                self.pipeline_started = true;
                self.snapshot.status = PlaybackStatus::Playing;
            }
            Err(err) => {
                self.snapshot.status = PlaybackStatus::Error(err);
            }
        }
    }

    /// Begin progressive streaming playback for a remote Telegram media item.
    /// Returns the initial aligned chunk offsets to request via `StreamMediaChunk`.
    pub fn start_progressive_stream(
        &mut self,
        target: MediaPlaybackTarget,
        backing_path: PathBuf,
    ) -> Vec<u64> {
        self.start_progressive_stream_with_notifier(target, backing_path, None)
    }

    /// Begin progressive streaming playback with an optional callback invoked
    /// immediately whenever the local HTTP reader demands missing chunks.
    pub fn start_progressive_stream_with_notifier(
        &mut self,
        target: MediaPlaybackTarget,
        backing_path: PathBuf,
        on_chunks_needed: Option<ChunkRequestCallback>,
    ) -> Vec<u64> {
        self.stop();
        let buffer =
            ProgressiveMediaBuffer::new(target.peer_id, target.message_id, target.total_bytes)
                .with_prefetch_chunks(16)
                .with_max_cached_chunks(64)
                .with_disk_backing(backing_path.clone());
        let stream = SharedMediaStream::new(buffer);
        stream.set_request_callback(on_chunks_needed);
        let server = match StreamServer::start(Arc::clone(&stream)) {
            Ok(server) => server,
            Err(err) => {
                self.snapshot.status = PlaybackStatus::Error(err);
                return Vec::new();
            }
        };
        self.snapshot.duration_secs = target.duration_secs.unwrap_or(0.0);
        self.snapshot.position_secs = 0.0;
        self.snapshot.buffered_ratio = 0.0;
        self.snapshot.has_video = target.is_video();
        self.snapshot.status = PlaybackStatus::Buffering;
        self.snapshot.target = Some(MediaPlaybackTarget {
            source_path: Some(backing_path),
            ..target
        });
        let url = server.url();
        let pipeline = match GstPipelineHandle::open_uri(&url, self.snapshot.has_video, false) {
            Ok(pipe) => {
                pipe.set_volume(self.snapshot.volume);
                pipe.set_muted(self.snapshot.muted);
                pipe
            }
            Err(err) => {
                self.snapshot.status = PlaybackStatus::Error(err);
                return Vec::new();
            }
        };
        let initial = stream.take_requests();
        self.pipeline = Some(pipeline);
        self.stream = Some(stream);
        self.stream_server = Some(server);
        self.pipeline_started = false;
        initial
    }

    /// Feed a downloaded `MediaChunkLoaded` payload into the active progressive
    /// stream. Starts GStreamer playback as soon as initial chunks arrive and
    /// returns the next prefetch chunk offsets to fetch.
    pub fn on_stream_chunk(
        &mut self,
        peer_id: PeerId,
        message_id: MessageId,
        offset: u64,
        bytes: Vec<u8>,
        total_size: Option<u64>,
        eof: bool,
    ) -> Vec<u64> {
        let Some(stream) = self.stream.as_ref() else {
            return Vec::new();
        };
        let matches_target = self
            .snapshot
            .target
            .as_ref()
            .is_some_and(|target| target.peer_id == peer_id && target.message_id == message_id);
        if !matches_target {
            return Vec::new();
        }
        stream.ingest_chunk(offset, bytes, total_size, eof);
        self.snapshot.buffered_ratio = stream.buffered_ratio();
        if !self.pipeline_started {
            if let Some(pipe) = &self.pipeline {
                let pending_seek = self.pending_seek_secs.take();
                match pipe.set_playing(true) {
                    Ok(()) => {
                        self.pipeline_started = true;
                        self.snapshot.status = PlaybackStatus::Playing;
                        if let Some(seek_to) = pending_seek {
                            pipe.seek_secs(seek_to);
                        }
                    }
                    Err(err) => {
                        self.snapshot.status = PlaybackStatus::Error(err);
                    }
                }
            }
        }
        stream.take_requests()
    }

    /// Drain byte-range requests demanded by the local HTTP reader or
    /// lookahead prefetch, returning `(peer, message, aligned_offset)`.
    pub fn take_stream_requests(&mut self) -> Vec<(PeerId, MessageId, u64)> {
        let Some(target) = self.snapshot.target.as_ref() else {
            return Vec::new();
        };
        let Some(stream) = self.stream.as_ref() else {
            return Vec::new();
        };
        let peer_id = target.peer_id;
        let message_id = target.message_id;
        stream
            .take_requests()
            .into_iter()
            .map(|offset| (peer_id, message_id, offset))
            .collect()
    }

    pub fn toggle_play_pause(&mut self) {
        match self.snapshot.status {
            PlaybackStatus::Playing => self.pause(),
            PlaybackStatus::Paused | PlaybackStatus::Ended => self.resume(),
            _ => {}
        }
    }

    pub fn pause(&mut self) {
        if let Some(pipe) = &self.pipeline {
            if pipe.set_playing(false).is_ok() {
                self.snapshot.status = PlaybackStatus::Paused;
            }
        } else if self.snapshot.status == PlaybackStatus::Playing {
            self.snapshot.status = PlaybackStatus::Paused;
        }
    }

    pub fn resume(&mut self) {
        if let Some(pipe) = &self.pipeline {
            if self.snapshot.status == PlaybackStatus::Ended {
                pipe.seek_secs(0.0);
                self.snapshot.position_secs = 0.0;
            }
            if pipe.set_playing(true).is_ok() {
                self.snapshot.status = PlaybackStatus::Playing;
            }
        } else if self.snapshot.status == PlaybackStatus::Paused {
            self.snapshot.status = PlaybackStatus::Playing;
        }
    }

    pub fn seek_secs(&mut self, secs: f64) -> Vec<u64> {
        let clamped = if self.snapshot.duration_secs > 0.0 {
            secs.clamp(0.0, self.snapshot.duration_secs)
        } else {
            secs.max(0.0)
        };
        self.snapshot.position_secs = clamped;
        if let Some(pipe) = &self.pipeline {
            if self.pipeline_started {
                pipe.seek_secs(clamped);
                if self.snapshot.status == PlaybackStatus::Ended {
                    let _ = pipe.set_playing(true);
                    self.snapshot.status = PlaybackStatus::Playing;
                }
            } else {
                self.pending_seek_secs = Some(clamped);
            }
        } else {
            self.pending_seek_secs = Some(clamped);
        }
        let Some(stream) = self.stream.as_ref() else {
            return Vec::new();
        };
        let Some(total) = stream.total_size().filter(|total| *total > 0) else {
            return Vec::new();
        };
        let byte_offset = if self.snapshot.duration_secs > 0.0 {
            ((clamped / self.snapshot.duration_secs).clamp(0.0, 1.0) * total as f64) as u64
        } else {
            0
        };
        stream.seek_requests(byte_offset)
    }

    pub fn seek_relative(&mut self, delta_secs: f64) -> Vec<u64> {
        self.seek_secs(self.snapshot.position_secs + delta_secs)
    }

    pub fn seek_fraction(&mut self, fraction: f64) -> Vec<u64> {
        if self.snapshot.duration_secs > 0.0 {
            self.seek_secs(fraction.clamp(0.0, 1.0) * self.snapshot.duration_secs)
        } else {
            Vec::new()
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        self.snapshot.volume = clamped;
        if clamped > 0.0 {
            self.snapshot.muted = false;
        }
        if let Some(pipe) = &self.pipeline {
            pipe.set_volume(clamped);
            pipe.set_muted(self.snapshot.muted);
        }
    }

    pub fn toggle_mute(&mut self) {
        self.snapshot.muted = !self.snapshot.muted;
        if let Some(pipe) = &self.pipeline {
            pipe.set_muted(self.snapshot.muted);
        }
    }

    pub fn stop(&mut self) {
        self.pipeline = None;
        self.pipeline_started = false;
        if let Some(stream) = &self.stream {
            stream.cancel();
        }
        self.stream = None;
        self.stream_server = None;
        self.pending_seek_secs = None;
        let vol = self.snapshot.volume;
        let muted = self.snapshot.muted;
        self.snapshot = PlaybackSnapshot {
            volume: vol,
            muted,
            ..PlaybackSnapshot::default()
        };
    }

    /// Poll the active GStreamer pipeline bus and position/duration clock.
    pub fn poll(&mut self) {
        let Some(pipe) = &self.pipeline else {
            return;
        };
        if let Some(status) = pipe.poll_bus() {
            if matches!(status, PlaybackStatus::Ended) {
                let _ = pipe.set_playing(false);
            }
            self.snapshot.status = status;
        }
        let (pos, dur) = pipe.query_position_duration();
        if let Some(p) = pos {
            self.snapshot.position_secs = p;
        }
        if let Some(d) = dur {
            if d > 0.0 {
                self.snapshot.duration_secs = d;
            }
        }
    }
}

/// Format seconds as `MM:SS` (or `H:MM:SS` when >= 1 hour).
pub fn format_media_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_wav(path: &Path) {
        // Minimal valid 44-byte header + 0.1s silent 8kHz mono PCM16 WAV.
        let sample_rate = 8000u32;
        let num_samples = 800u32;
        let data_size = num_samples * 2;
        let mut wav = Vec::with_capacity(44 + data_size as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        wav.resize(44 + data_size as usize, 0u8);
        std::fs::write(path, wav).unwrap();
    }

    #[test]
    fn playback_controller_manages_volume_mute_seek_and_streaming_lifecycle() {
        let dir = tempfile::TempDir::new().unwrap();
        let backing = dir.path().join("voice.wav");
        let wav_path = dir.path().join("src.wav");
        write_test_wav(&wav_path);
        let wav_bytes = std::fs::read(&wav_path).unwrap();

        let mut ctrl = MediaPlaybackController::new();
        assert_eq!(ctrl.snapshot().status, PlaybackStatus::Idle);

        ctrl.set_volume(0.6);
        assert!((ctrl.snapshot().volume - 0.6).abs() < 1e-6);
        ctrl.toggle_mute();
        assert!(ctrl.snapshot().muted);
        ctrl.toggle_mute();
        assert!(!ctrl.snapshot().muted);

        let target = MediaPlaybackTarget {
            peer_id: PeerId(5),
            message_id: MessageId(9),
            kind: MediaKind::Audio,
            title: "voice.wav".into(),
            source_path: None,
            total_bytes: Some(wav_bytes.len() as u64),
            duration_secs: Some(1.0),
        };
        let offsets = ctrl.start_progressive_stream(target, backing);
        assert_eq!(offsets, vec![0]);
        assert_eq!(ctrl.snapshot().status, PlaybackStatus::Buffering);

        let _ = ctrl.on_stream_chunk(
            PeerId(5),
            MessageId(9),
            0,
            wav_bytes.clone(),
            Some(wav_bytes.len() as u64),
            true,
        );
        assert_eq!(ctrl.snapshot().buffered_ratio, 1.0);
        // Either Playing (if audio sink present) or graceful Error (in headless CI without audio sink).
        assert!(matches!(
            ctrl.snapshot().status,
            PlaybackStatus::Playing | PlaybackStatus::Error(_)
        ));

        ctrl.seek_secs(0.5);
        assert!((ctrl.snapshot().position_secs - 0.5).abs() < 1e-6);
        ctrl.stop();
        assert_eq!(ctrl.snapshot().status, PlaybackStatus::Idle);
        assert_eq!(format_media_time(65.0), "01:05");
        assert_eq!(format_media_time(3661.0), "1:01:01");
    }

    #[test]
    fn video_frame_caps_enforce_square_pixel_aspect() {
        ensure_gst_initialized().expect("GStreamer init");
        let caps = video_frame_caps();
        let structure = caps.structure(0).expect("caps structure");
        let par: gst::Fraction = structure
            .get("pixel-aspect-ratio")
            .expect("pixel aspect ratio");
        assert_eq!(par, gst::Fraction::new(1, 1));
        let width: gst::IntRange<i32> = structure.get("width").expect("width range");
        assert_eq!(width.max(), MAX_VIDEO_FRAME_WIDTH);
        let height: gst::IntRange<i32> = structure.get("height").expect("height range");
        assert_eq!(height.max(), MAX_VIDEO_FRAME_HEIGHT);
    }

    #[test]
    fn video_frame_handle_cache_reuses_same_sequence_until_new_frame() {
        let mut cached = None;
        let frame = Arc::new(VideoFrame {
            width: 2,
            height: 1,
            rgba: Bytes::from(vec![1u8; 8]),
            seq: 1,
        });
        assert!(update_video_frame_handle(
            &mut cached,
            Some(Arc::clone(&frame))
        ));
        let first_id = cached.as_ref().unwrap().1.id();
        assert!(!update_video_frame_handle(
            &mut cached,
            Some(Arc::clone(&frame))
        ));
        assert_eq!(cached.as_ref().unwrap().1.id(), first_id);

        let next = Arc::new(VideoFrame {
            width: 2,
            height: 1,
            rgba: Bytes::from(vec![2u8; 8]),
            seq: 2,
        });
        assert!(update_video_frame_handle(&mut cached, Some(next)));
        assert_ne!(cached.as_ref().unwrap().1.id(), first_id);
        assert!(update_video_frame_handle(&mut cached, None));
        assert!(cached.is_none());
    }

    #[test]
    fn extract_rgba_bytes_handles_packed_and_padded_strides() {
        let packed = vec![1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let fast = extract_rgba_bytes(&packed, 2, 2, 8).expect("packed");
        assert_eq!(fast.as_ref(), packed.as_slice());

        // 2x2 RGBA with 12-byte stride (4 bytes padding per row).
        let padded = vec![
            1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16, 88, 88, 88, 88,
        ];
        let unpacked = extract_rgba_bytes(&padded, 2, 2, 12).expect("padded");
        assert_eq!(unpacked.as_ref(), packed.as_slice());
    }
}
