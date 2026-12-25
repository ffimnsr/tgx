//! GStreamer WebRTC transport for calls, group calls, and screen sharing
//! (TD-405).
//!
//! The workspace's `gstreamer` bindings do not expose `webrtcbin`, so a small
//! C shim (`native/webrtc_shim.c`) wraps the action-signal and SDP entry
//! points. Local description/candidate/state events are queued from GStreamer
//! threads and drained by the desktop housekeeping tick.

use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;

static GST_INIT: OnceLock<Result<(), String>> = OnceLock::new();

fn ensure_gst_initialized() -> Result<(), String> {
    GST_INIT
        .get_or_init(|| {
            gstreamer::init().map_err(|error| format!("GStreamer init failed: {error}"))
        })
        .clone()
}

/// SDP description type matching `GstWebRTCSDPType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtcSdpKind {
    Offer,
    PrAnswer,
    Answer,
    Rollback,
}

impl RtcSdpKind {
    fn from_raw(value: c_int) -> Self {
        match value {
            1 => Self::Offer,
            2 => Self::PrAnswer,
            3 => Self::Answer,
            4 => Self::Rollback,
            _ => Self::Rollback,
        }
    }

    fn as_raw(self) -> c_int {
        match self {
            Self::Offer => 1,
            Self::PrAnswer => 2,
            Self::Answer => 3,
            Self::Rollback => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtcConnectionState {
    New,
    Connecting,
    Connected,
    Disconnected,
    Failed,
    Closed,
}

impl RtcConnectionState {
    fn from_raw(value: c_int) -> Self {
        match value {
            0 => Self::New,
            1 => Self::Connecting,
            2 => Self::Connected,
            3 => Self::Disconnected,
            4 => Self::Failed,
            _ => Self::Closed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RtcEvent {
    LocalDescription { kind: RtcSdpKind, sdp: String },
    LocalCandidate { mline: u32, candidate: String },
    ConnectionState(RtcConnectionState),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRtcConfig {
    pub stun_server: Option<String>,
    pub turn_server: Option<String>,
    pub audio: bool,
    pub video: bool,
    pub screen: bool,
    pub offerer: bool,
}

impl Default for WebRtcConfig {
    fn default() -> Self {
        Self {
            stun_server: None,
            turn_server: None,
            audio: true,
            video: false,
            screen: false,
            offerer: false,
        }
    }
}

type EventQueue = Arc<Mutex<VecDeque<RtcEvent>>>;

#[repr(C)]
struct TgxRtcCallbacks {
    local_sdp: Option<unsafe extern "C" fn(c_int, *const c_char, *mut c_void)>,
    local_candidate: Option<unsafe extern "C" fn(c_uint, *const c_char, *mut c_void)>,
    state_changed: Option<unsafe extern "C" fn(c_int, *mut c_void)>,
    error: Option<unsafe extern "C" fn(*const c_char, *mut c_void)>,
}

#[cfg(target_os = "linux")]
mod ffi {
    use super::*;

    pub enum TgxRtcHandle {}

    extern "C" {
        pub fn tgx_rtc_new(
            stun: *const c_char,
            turn: *const c_char,
            audio: c_int,
            video: c_int,
            screen: c_int,
            callbacks: *const TgxRtcCallbacks,
            user_data: *mut c_void,
        ) -> *mut TgxRtcHandle;
        pub fn tgx_rtc_free(rtc: *mut TgxRtcHandle);
        pub fn tgx_rtc_set_offerer(rtc: *mut TgxRtcHandle, offerer: c_int);
        pub fn tgx_rtc_create_offer(rtc: *mut TgxRtcHandle);
        pub fn tgx_rtc_set_remote_description(
            rtc: *mut TgxRtcHandle,
            sdp_type: c_int,
            sdp: *const c_char,
        ) -> c_int;
        pub fn tgx_rtc_add_remote_candidate(
            rtc: *mut TgxRtcHandle,
            mline: c_uint,
            candidate: *const c_char,
        ) -> c_int;
        pub fn tgx_rtc_set_muted(rtc: *mut TgxRtcHandle, muted: c_int);
        pub fn tgx_rtc_set_video_enabled(rtc: *mut TgxRtcHandle, enabled: c_int);
        pub fn tgx_rtc_set_screen_share(rtc: *mut TgxRtcHandle, enabled: c_int);
        pub fn tgx_rtc_poll(rtc: *mut TgxRtcHandle);
    }
}

fn push_event(user_data: *mut c_void, event: RtcEvent) {
    if user_data.is_null() {
        return;
    }
    let queue = unsafe { &*(user_data as *const EventQueue) };
    if let Ok(mut guard) = queue.lock() {
        guard.push_back(event);
    }
}

unsafe extern "C" fn on_local_sdp(kind: c_int, sdp: *const c_char, user_data: *mut c_void) {
    if sdp.is_null() {
        return;
    }
    let text = CStr::from_ptr(sdp).to_string_lossy().into_owned();
    push_event(
        user_data,
        RtcEvent::LocalDescription {
            kind: RtcSdpKind::from_raw(kind),
            sdp: text,
        },
    );
}

unsafe extern "C" fn on_local_candidate(
    mline: c_uint,
    candidate: *const c_char,
    user_data: *mut c_void,
) {
    if candidate.is_null() {
        return;
    }
    let text = CStr::from_ptr(candidate).to_string_lossy().into_owned();
    push_event(
        user_data,
        RtcEvent::LocalCandidate {
            mline,
            candidate: text,
        },
    );
}

unsafe extern "C" fn on_state_changed(state: c_int, user_data: *mut c_void) {
    push_event(
        user_data,
        RtcEvent::ConnectionState(RtcConnectionState::from_raw(state)),
    );
}

unsafe extern "C" fn on_error(message: *const c_char, user_data: *mut c_void) {
    if message.is_null() {
        return;
    }
    push_event(
        user_data,
        RtcEvent::Error(CStr::from_ptr(message).to_string_lossy().trim().to_string()),
    );
}

/// One active WebRTC peer connection (one-to-one call, group-call media, or
/// screen-share presentation).
pub struct WebRtcEngine {
    #[cfg(target_os = "linux")]
    handle: *mut ffi::TgxRtcHandle,
    events: EventQueue,
    context: *mut EventQueue,
}

// The engine handle is only accessed from the desktop UI thread; GStreamer
// callbacks communicate exclusively through the mutex-guarded event queue.
unsafe impl Send for WebRtcEngine {}

impl WebRtcEngine {
    pub fn new(config: WebRtcConfig) -> Result<Self, String> {
        ensure_gst_initialized()?;
        let events: EventQueue = Arc::new(Mutex::new(VecDeque::new()));
        let context = Box::into_raw(Box::new(Arc::clone(&events)));
        let callbacks = TgxRtcCallbacks {
            local_sdp: Some(on_local_sdp),
            local_candidate: Some(on_local_candidate),
            state_changed: Some(on_state_changed),
            error: Some(on_error),
        };
        #[cfg(target_os = "linux")]
        {
            let stun = config
                .stun_server
                .as_deref()
                .map(CString::new)
                .transpose()
                .map_err(|_| "invalid STUN server".to_string())?;
            let turn = config
                .turn_server
                .as_deref()
                .map(CString::new)
                .transpose()
                .map_err(|_| "invalid TURN server".to_string())?;
            let handle = unsafe {
                ffi::tgx_rtc_new(
                    stun.as_ref()
                        .map_or(std::ptr::null(), |value| value.as_ptr()),
                    turn.as_ref()
                        .map_or(std::ptr::null(), |value| value.as_ptr()),
                    c_int::from(config.audio),
                    c_int::from(config.video),
                    c_int::from(config.screen),
                    &callbacks,
                    context as *mut c_void,
                )
            };
            if handle.is_null() {
                drop(unsafe { Box::from_raw(context) });
                return Err("failed to create WebRTC pipeline".to_string());
            }
            unsafe {
                ffi::tgx_rtc_set_offerer(handle, c_int::from(config.offerer));
            }
            Ok(Self {
                handle,
                events,
                context,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (config, callbacks);
            drop(unsafe { Box::from_raw(context) });
            Err("WebRTC calls are only supported on Linux".to_string())
        }
    }

    pub fn set_offerer(&self, offerer: bool) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_set_offerer(self.handle, c_int::from(offerer));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = offerer;
    }

    pub fn create_offer(&self) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_create_offer(self.handle);
        }
    }

    pub fn set_remote_description(&self, kind: RtcSdpKind, sdp: &str) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            let text = CString::new(sdp).map_err(|_| "SDP contains NUL byte".to_string())?;
            let result = unsafe {
                ffi::tgx_rtc_set_remote_description(self.handle, kind.as_raw(), text.as_ptr())
            };
            if result == 0 {
                Ok(())
            } else {
                Err("failed to apply remote SDP".to_string())
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (kind, sdp);
            Err("WebRTC calls are only supported on Linux".to_string())
        }
    }

    pub fn add_remote_candidate(&self, mline: u32, candidate: &str) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            let text =
                CString::new(candidate).map_err(|_| "candidate contains NUL byte".to_string())?;
            let result =
                unsafe { ffi::tgx_rtc_add_remote_candidate(self.handle, mline, text.as_ptr()) };
            if result == 0 {
                Ok(())
            } else {
                Err("failed to add remote ICE candidate".to_string())
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (mline, candidate);
            Err("WebRTC calls are only supported on Linux".to_string())
        }
    }

    pub fn set_muted(&self, muted: bool) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_set_muted(self.handle, c_int::from(muted));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = muted;
    }

    pub fn set_video_enabled(&self, enabled: bool) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_set_video_enabled(self.handle, c_int::from(enabled));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = enabled;
    }

    pub fn set_screen_share(&self, enabled: bool) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_set_screen_share(self.handle, c_int::from(enabled));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = enabled;
    }

    /// Poll native errors/connection state and drain queued callbacks.
    pub fn poll(&self) -> Vec<RtcEvent> {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_poll(self.handle);
        }
        let mut drained = Vec::new();
        if let Ok(mut guard) = self.events.lock() {
            while let Some(event) = guard.pop_front() {
                drained.push(event);
            }
        }
        drained
    }
}

impl Drop for WebRtcEngine {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::tgx_rtc_free(self.handle);
        }
        if !self.context.is_null() {
            drop(unsafe { Box::from_raw(self.context) });
            self.context = std::ptr::null_mut();
        }
    }
}

/// Extract ICE/DTLS parameters and media SSRCs from an SDP offer/answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdpSessionInfo {
    pub ufrag: String,
    pub pwd: String,
    pub fingerprint_sha256: String,
    pub audio_ssrc: Option<u32>,
    pub video_ssrc: Option<u32>,
    pub audio_payload_type: u32,
    pub video_payload_type: u32,
}

pub fn parse_sdp_session_info(sdp: &str) -> Result<SdpSessionInfo, String> {
    let mut ufrag = None;
    let mut pwd = None;
    let mut fingerprint = None;
    let mut audio_ssrc = None;
    let mut video_ssrc = None;
    let mut audio_payload_type = 111;
    let mut video_payload_type = 96;
    let mut media = "";
    for line in sdp.lines() {
        let line = line.trim();
        if line.starts_with("m=audio") {
            media = "audio";
        } else if line.starts_with("m=video") {
            media = "video";
        } else if line.starts_with("m=") {
            media = "other";
        } else if let Some(value) = line.strip_prefix("a=ice-ufrag:") {
            ufrag.get_or_insert_with(|| value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("a=ice-pwd:") {
            pwd.get_or_insert_with(|| value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("a=fingerprint:") {
            let value = value.trim();
            if value.to_ascii_lowercase().starts_with("sha-256") && fingerprint.is_none() {
                let digest = value
                    .split_once(char::is_whitespace)
                    .map(|(_, digest)| digest.trim())
                    .unwrap_or("");
                if !digest.is_empty() {
                    fingerprint = Some(digest.to_string());
                }
            }
        } else if let Some(value) = line.strip_prefix("a=ssrc:") {
            if let Some(ssrc) = value
                .split_whitespace()
                .next()
                .and_then(|digits| digits.parse::<u32>().ok())
            {
                match media {
                    "audio" => {
                        audio_ssrc.get_or_insert(ssrc);
                    }
                    "video" => {
                        video_ssrc.get_or_insert(ssrc);
                    }
                    _ => {}
                }
            }
        } else if let Some(value) = line.strip_prefix("a=rtpmap:") {
            let mut parts = value.split_whitespace();
            let payload = parts.next().and_then(|value| value.parse::<u32>().ok());
            let codec = parts.next().unwrap_or("");
            if let Some(payload) = payload {
                if codec.to_ascii_lowercase().starts_with("opus/") {
                    audio_payload_type = payload;
                } else if codec.to_ascii_lowercase().starts_with("vp8/") {
                    video_payload_type = payload;
                }
            }
        }
    }
    Ok(SdpSessionInfo {
        ufrag: ufrag.ok_or_else(|| "SDP is missing ice-ufrag".to_string())?,
        pwd: pwd.ok_or_else(|| "SDP is missing ice-pwd".to_string())?,
        fingerprint_sha256: fingerprint
            .ok_or_else(|| "SDP is missing a sha-256 fingerprint".to_string())?,
        audio_ssrc,
        video_ssrc,
        audio_payload_type,
        video_payload_type,
    })
}

#[derive(Debug, Serialize)]
struct FingerprintJson {
    hash: &'static str,
    fingerprint: String,
}

#[derive(Debug, Serialize)]
struct JoinRtpJson {
    kind: &'static str,
    #[serde(rename = "type")]
    codec: &'static str,
    #[serde(rename = "payloadType")]
    payload_type: u32,
    #[serde(rename = "clockRate")]
    clock_rate: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    channels: Option<u32>,
}

#[derive(Debug, Serialize)]
struct JoinSsrcJson {
    ssrc: u32,
    #[serde(rename = "isMain")]
    is_main: bool,
    #[serde(rename = "isRemaining")]
    is_remaining: bool,
    semantics: &'static str,
    source: u32,
    rtp: Vec<JoinRtpJson>,
}

#[derive(Debug, Serialize)]
struct JoinParamsJson {
    ufrag: String,
    pwd: String,
    fingerprints: Vec<FingerprintJson>,
    ssrcs: Vec<JoinSsrcJson>,
}

fn random_ssrc() -> Result<u32, String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|error| format!("failed to gather SSRC: {error}"))?;
    let value = u32::from_be_bytes(bytes) & 0x7fff_ffff;
    Ok(value.max(1))
}

/// Build the client `DataJSON` params payload passed to `phone.joinGroupCall`.
pub fn build_group_join_params(sdp: &str) -> Result<String, String> {
    let info = parse_sdp_session_info(sdp)?;
    let has_audio = info.audio_ssrc.is_some();
    let has_video = info.video_ssrc.is_some();
    let mut ssrcs = Vec::new();
    if has_audio || !has_video {
        let audio_ssrc = match info.audio_ssrc {
            Some(ssrc) => ssrc,
            None => random_ssrc()?,
        };
        ssrcs.push(JoinSsrcJson {
            ssrc: audio_ssrc,
            is_main: true,
            is_remaining: false,
            semantics: "SIM",
            source: 0,
            rtp: vec![JoinRtpJson {
                kind: "audio",
                codec: "opus",
                payload_type: info.audio_payload_type,
                clock_rate: 48_000,
                channels: Some(2),
            }],
        });
    }
    if let Some(video_ssrc) = info.video_ssrc {
        ssrcs.push(JoinSsrcJson {
            ssrc: video_ssrc,
            is_main: !has_audio,
            is_remaining: false,
            semantics: "SIM",
            source: 0,
            rtp: vec![JoinRtpJson {
                kind: "video",
                codec: "vp8",
                payload_type: info.video_payload_type,
                clock_rate: 90_000,
                channels: None,
            }],
        });
    }
    let params = JoinParamsJson {
        ufrag: info.ufrag,
        pwd: info.pwd,
        fingerprints: vec![FingerprintJson {
            hash: "sha-256",
            fingerprint: info.fingerprint_sha256,
        }],
        ssrcs,
    };
    serde_json::to_string(&params)
        .map_err(|error| format!("failed to encode group call params: {error}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteGroupParams {
    pub ufrag: String,
    pub pwd: String,
    pub fingerprint_sha256: String,
    pub ssrcs: Vec<u32>,
    pub candidates: Vec<String>,
}

fn json_string(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Parse Telegram's JSON `DataJSON` connection parameters for group calls.
///
/// The schema is intentionally parsed defensively: fields may live at the top
/// level or under `transport`, and fingerprints may be objects or strings.
pub fn parse_remote_group_params(params: &str) -> Result<RemoteGroupParams, String> {
    let value: serde_json::Value = serde_json::from_str(params)
        .map_err(|error| format!("invalid group call connection params: {error}"))?;
    let transport = value.get("transport").unwrap_or(&value);
    let ufrag = json_string(transport, "ufrag")
        .or_else(|| json_string(&value, "ufrag"))
        .ok_or_else(|| "group call params are missing ufrag".to_string())?;
    let pwd = json_string(transport, "pwd")
        .or_else(|| json_string(&value, "pwd"))
        .ok_or_else(|| "group call params are missing pwd".to_string())?;
    let mut fingerprint = None;
    let sources = [transport.get("fingerprints"), value.get("fingerprints")];
    for source in sources.into_iter().flatten() {
        let Some(array) = source.as_array() else {
            continue;
        };
        for entry in array {
            if let Some(text) = entry.as_str() {
                if !text.trim().is_empty() {
                    fingerprint = Some(text.trim().to_string());
                    break;
                }
            } else if let Some(object) = entry.as_object() {
                let hash = object
                    .get("hash")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("sha-256");
                if !hash.eq_ignore_ascii_case("sha-256") {
                    continue;
                }
                if let Some(text) = object
                    .get("fingerprint")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                {
                    fingerprint = Some(text.to_string());
                    break;
                }
            }
        }
        if fingerprint.is_some() {
            break;
        }
    }
    let fingerprint_sha256 =
        fingerprint.ok_or_else(|| "group call params are missing a fingerprint".to_string())?;

    let mut ssrcs = Vec::new();
    let ssrc_sources = [value.get("ssrcs"), transport.get("ssrcs")];
    for source in ssrc_sources.into_iter().flatten() {
        let Some(array) = source.as_array() else {
            continue;
        };
        for entry in array {
            let ssrc = entry
                .as_u64()
                .or_else(|| entry.get("ssrc").and_then(serde_json::Value::as_u64));
            if let Some(ssrc) = ssrc.and_then(|value| u32::try_from(value).ok()) {
                if ssrc > 0 && !ssrcs.contains(&ssrc) {
                    ssrcs.push(ssrc);
                }
            }
        }
    }

    let mut candidates = Vec::new();
    for source in [
        transport.get("candidates"),
        value.get("candidates"),
        transport.get("iceCandidates"),
        value.get("iceCandidates"),
    ]
    .into_iter()
    .flatten()
    {
        let Some(array) = source.as_array() else {
            continue;
        };
        for entry in array {
            if let Some(text) = entry.as_str() {
                if !text.trim().is_empty() {
                    candidates.push(text.trim().to_string());
                }
            } else if let Some(candidate) = entry.get("candidate").and_then(|c| c.as_str()) {
                if !candidate.trim().is_empty() {
                    candidates.push(candidate.trim().to_string());
                }
            } else if let Some(object) = entry.as_object() {
                let ip = object
                    .get("ip")
                    .or_else(|| object.get("address"))
                    .and_then(serde_json::Value::as_str);
                let port = object.get("port").and_then(serde_json::Value::as_u64);
                if let (Some(ip), Some(port)) = (ip, port) {
                    let component = object
                        .get("component")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1);
                    let protocol = object
                        .get("protocol")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("udp")
                        .to_ascii_lowercase();
                    let priority = object
                        .get("priority")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1);
                    candidates.push(format!(
                        "candidate:{component} 1 {protocol} {priority} {ip} {port} typ host"
                    ));
                }
            }
        }
    }

    Ok(RemoteGroupParams {
        ufrag,
        pwd,
        fingerprint_sha256,
        ssrcs,
        candidates,
    })
}

/// Build a remote SDP answer from Telegram group-call connection params by
/// reusing the locally generated offer's media lines and codec payloads while
/// substituting the remote ICE/DTLS credentials and SSRCs.
pub fn build_group_answer_sdp(local_offer: &str, remote_params: &str) -> Result<String, String> {
    let remote = parse_remote_group_params(remote_params)?;
    let mut output = String::with_capacity(local_offer.len() + 256);
    let mut media_index = 0usize;
    let mut first_media_seen = false;
    let mut added_candidates = false;
    for line in local_offer.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("a=candidate:") {
            continue;
        }
        if trimmed.starts_with("a=ssrc:") {
            continue;
        }
        if trimmed.starts_with("m=") {
            media_index += 1;
            first_media_seen = true;
            output.push_str(trimmed);
            output.push_str("\r\n");
            if media_index == 1 {
                let ssrc = remote.ssrcs.first().copied().unwrap_or(1);
                output.push_str(&format!("a=ssrc:{ssrc} cname:tgx\r\n"));
            } else if let Some(ssrc) = remote.ssrcs.get(media_index - 1).copied() {
                output.push_str(&format!("a=ssrc:{ssrc} cname:tgx\r\n"));
            }
            continue;
        }
        if trimmed.starts_with("a=ice-ufrag:") {
            output.push_str(&format!("a=ice-ufrag:{}\r\n", remote.ufrag));
            continue;
        }
        if trimmed.starts_with("a=ice-pwd:") {
            output.push_str(&format!("a=ice-pwd:{}\r\n", remote.pwd));
            continue;
        }
        if trimmed.starts_with("a=fingerprint:") {
            output.push_str(&format!(
                "a=fingerprint:sha-256 {}\r\n",
                remote.fingerprint_sha256
            ));
            continue;
        }
        if trimmed.starts_with("a=setup:") {
            output.push_str("a=setup:active\r\n");
            continue;
        }
        output.push_str(trimmed);
        output.push_str("\r\n");
        if first_media_seen && !added_candidates && trimmed.starts_with("a=mid:") {
            for candidate in &remote.candidates {
                output.push_str(&format!("a={candidate}\r\n"));
            }
            added_candidates = true;
        }
    }
    // If the offer had no media lines we cannot construct a valid answer.
    if media_index == 0 {
        return Err("local offer SDP has no media sections".to_string());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_OFFER: &str = "v=0\r\n\
o=- 4611731400430051336 2 IN IP4 127.0.0.1\r\n\
s=-\r\n\
t=0 0\r\n\
a=group:BUNDLE 0 1\r\n\
m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n\
c=IN IP4 0.0.0.0\r\n\
a=mid:0\r\n\
a=sendrecv\r\n\
a=ice-ufrag:localufrag\r\n\
a=ice-pwd:localpwdlocalpwdlocalpwd\r\n\
a=fingerprint:sha-256 AA:BB:CC\r\n\
a=setup:actpass\r\n\
a=rtpmap:111 opus/48000/2\r\n\
a=ssrc:1111 cname:local\r\n\
m=video 9 UDP/TLS/RTP/SAVPF 96\r\n\
c=IN IP4 0.0.0.0\r\n\
a=mid:1\r\n\
a=sendrecv\r\n\
a=ice-ufrag:localufrag\r\n\
a=ice-pwd:localpwdlocalpwdlocalpwd\r\n\
a=fingerprint:sha-256 AA:BB:CC\r\n\
a=setup:actpass\r\n\
a=rtpmap:96 VP8/90000\r\n\
a=ssrc:2222 cname:local\r\n";

    #[test]
    fn parses_sdp_credentials_and_ssrcs() {
        let info = parse_sdp_session_info(SAMPLE_OFFER).unwrap();
        assert_eq!(info.ufrag, "localufrag");
        assert_eq!(info.pwd, "localpwdlocalpwdlocalpwd");
        assert_eq!(info.fingerprint_sha256, "AA:BB:CC");
        assert_eq!(info.audio_ssrc, Some(1111));
        assert_eq!(info.video_ssrc, Some(2222));
        assert!(parse_sdp_session_info("v=0").is_err());
    }

    #[test]
    fn builds_join_params_from_local_offer() {
        let params = build_group_join_params(SAMPLE_OFFER).unwrap();
        let value: serde_json::Value = serde_json::from_str(&params).unwrap();
        assert_eq!(value["ufrag"], "localufrag");
        assert_eq!(value["pwd"], "localpwdlocalpwdlocalpwd");
        assert_eq!(value["fingerprints"][0]["hash"], "sha-256");
        assert_eq!(value["fingerprints"][0]["fingerprint"], "AA:BB:CC");
        assert_eq!(value["ssrcs"][0]["ssrc"], 1111);
        assert_eq!(value["ssrcs"][1]["ssrc"], 2222);
    }

    #[test]
    fn parses_remote_group_params_and_builds_answer() {
        let remote = r#"{
            "transport": {
                "ufrag": "serverufrag",
                "pwd": "serverpwd",
                "fingerprints": [{"hash": "sha-256", "fingerprint": "DD:EE:FF"}],
                "candidates": ["candidate:1 1 udp 1 10.0.0.1 4000 typ host"]
            },
            "ssrcs": [{"ssrc": 3333}, {"ssrc": 4444}]
        }"#;
        let answer = build_group_answer_sdp(SAMPLE_OFFER, remote).unwrap();
        assert!(answer.contains("a=ice-ufrag:serverufrag"));
        assert!(answer.contains("a=ice-pwd:serverpwd"));
        assert!(answer.contains("a=fingerprint:sha-256 DD:EE:FF"));
        assert!(answer.contains("a=setup:active"));
        assert!(answer.contains("a=ssrc:3333 cname:tgx"));
        assert!(answer.contains("a=ssrc:4444 cname:tgx"));
        assert!(answer.contains("a=candidate:1 1 udp 1 10.0.0.1 4000 typ host"));
        assert!(!answer.contains("localufrag"));
        assert!(!answer.contains("cname:local"));
    }

    #[test]
    fn rejects_remote_params_without_missing_fields() {
        assert!(parse_remote_group_params("{}").is_err());
        assert!(build_group_answer_sdp("v=0\r\n", "{}").is_err());
    }

    #[test]
    fn webrtc_engine_initializes_and_drops_without_media() {
        let engine = WebRtcEngine::new(WebRtcConfig {
            audio: false,
            video: false,
            screen: false,
            ..WebRtcConfig::default()
        })
        .expect("webrtc engine should initialize");
        let events = engine.poll();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, RtcEvent::Error(_))),
            "unexpected webrtc error: {events:?}"
        );
        drop(engine);
    }
}
