# ADR 0008 — Audio/video playback and streaming deferred

## Status

Superseded for audio/video playback and progressive streaming by TD-402 and TD-415
(native GStreamer playback pipeline + `upload.getFile` chunked progressive
streaming buffer + inline audio/video cards and Media Viewer controls), and for
voice-message recording and waveform rendering by TD-403 (GStreamer Ogg Opus
recorder, 5-bit waveform extraction/rendering, `sendMedia` audio attributes).

## Context

Phase 8 delivers image thumbnails/photo viewer, document download/save, and
upload pipelines. Audio/video playback requires media demuxing/decoding,
streaming chunk caches, playback controls, and platform audio output. The
offline crate cache lacks the required playback/decoder dependencies, and the
MVP UI should not expose dead play buttons.

## Decision

- Audio/video playback, progressive streaming, voice-message recording, and
  waveform rendering were deferred to post-MVP (TD-402, TD-403, TD-415) and
  have since been implemented.
- Audio/video messages render as file/media rows with explicit download and
  save actions only.
- The photo viewer remains image-only; no audio/video controls are shown.
- Downloaded media never auto-opens or executes; users explicitly open/save.
- Future playback work must reuse the `media::cache` key/limit/path-safety
  contracts and `media::security` MIME/size checks.

## Consequences

- Users can download/save media files but cannot play audio/video in-app yet.
- No dead UI controls or placeholder playback state is exposed.
- The deferred issues remain tracked in `ISSUES.md` (TD-402, TD-403, TD-415).
