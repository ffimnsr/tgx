# ADR 0013 — Calls, group calls, screen sharing, and WebRTC

## Status

Accepted (TD-405).

## Context

TD-405 requires one-to-one voice/video calls, group calls, screen sharing, and
WebRTC signaling. The workspace's `grammers-client` 0.12 bindings do not cover
the raw `phone.*` methods, and the `gstreamer` Rust bindings do not expose
`webrtcbin`, `GstPromise` action signals, or `GstWebRTCSessionDescription`.
The desktop target runs on Linux with GStreamer 1.28 and `gstreamer-webrtc-1.0`
installed.

## Decision

- `tgx-core` owns the protocol-independent call models (`CallSession`,
  `GroupCallInfo`, participants, connection endpoints), the 2048-bit Telegram
  call key exchange/fingerprint verification, and raw TL wrappers for
  `phone.requestCall`, `acceptCall`, `confirmCall`, `receivedCall`,
  `discardCall`, `sendSignalingData`, and the group-call
  `get/create/join/leave/discard` and participant/settings/presentation calls.
- `tgx-runtime` tracks calls/group calls, converts raw `updatePhoneCall`,
  `updatePhoneCallSignalingData`, `updateGroupCall`,
  `updateGroupCallParticipants`, and `updateGroupCallConnection` updates,
  emits `CallUpdated`/`CallSignalingData`/`CallFailed`/`GroupCall*` events,
  and maps call request failures to call-specific events.
- `tgx-desktop/src/calls.rs` holds pure one-to-one/group-call UI state with a
  JSON signaling envelope (`offer`/`answer`/`ice`) carried over MTProto
  `phone.sendSignalingData`. MTProto protects transport confidentiality and
  WebRTC enforces DTLS-SRTP; no custom application-layer crypto is added.
- `tgx-desktop/src/media/webrtc.rs` wraps a small C shim
  (`native/webrtc_shim.c`) compiled by `build.rs` against
  `gstreamer-webrtc-1.0` and `gstreamer-sdp-1.0`. The shim builds audio
  (`autoaudiosrc` → Opus → RTP), camera (`autovideosrc` → VP8 → RTP), and
  screen (`ximagesrc` → VP8 → RTP) branches, handles receive `pad-added`
  chains (Opus/VP8/H264), creates offers/answers, and forwards ICE candidates.
  Rust drains GStreamer callback events on the desktop tick and dispatches
  `SendCallSignaling`/`JoinGroupCall`/`SetGroupCallScreenShare`.
- Group-call client params are built from the local SDP (ICE ufrag/pwd,
  SHA-256 DTLS fingerprint, SSRCs, codec payloads). Remote group connection
  `DataJSON` params are parsed defensively (`transport` or top-level fields,
  object/string fingerprints, optional candidates/SSRCs) and converted into a
  remote SDP answer using the local offer's media sections.
- UI: one-to-one incoming/active modal with accept/decline, mute, camera,
  screen-share, end/dismiss; group-call strip in group chats with load/start,
  join/leave/end, mute/video/screen-share, join-muted setting, and expandable
  participant mute/volume controls. Header buttons start user calls or load
  group calls.

## Consequences

- Calls and group calls work on Linux where GStreamer `webrtcbin`,
  `gstreamer-webrtc-1.0`, and `gstreamer-sdp-1.0` are available at build time.
- Screen capture uses `ximagesrc`; Wayland-native capture (PipeWire portal) and
  non-Linux targets are not implemented and report an unsupported/engine
  error. Remote video/audio rendering uses GStreamer `autovideosink` /
  `autoaudiosink` (override with `TGX_WEBRTC_RECV_SINK=fakesink` for headless
  diagnostics).
- Only the first STUN/TURN WebRTC endpoint from call signaling is mapped to
  GStreamer's single `stun-server`/`turn-server` properties.
- Live Telegram call interoperability and media quality still require manual
  smoke testing; automated coverage uses the fake backend, pure state/SDP
  parameter tests, and runtime command/event tests.
