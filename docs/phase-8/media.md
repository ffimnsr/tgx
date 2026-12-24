# Phase 8 — Media

## Delivered

- **Cache (`media/cache.rs`)**: per-account cache directories, deterministic
  `account/media/size/version` keys, atomic writes, LRU eviction, disk usage,
  stale `.part` cleanup, disk-full mapping (`StorageFull`/ENOSPC), and path
  traversal/symlink rejection. Store-side `enforce_cache_limit` and
  `media_cache_usage` keep SQLite metadata aligned.
- **Decode (`media/decode.rs`)**: header validation for PNG/JPEG/GIF/WebP/BMP/PPM,
  dimension/pixel/input-size limits before allocation, PPM thumbnail generation,
  and `spawn_blocking` off-thread decode helper.
- **Viewer (`media/viewer.rs`, `media_shell.rs`)**: zoom/pan, fit reset,
  next/previous in a media group, save/copy state, close/overlay wiring.
- **Download (`media/transfer.rs`)**: collision policies (`suffix`, `skip`,
  `overwrite`, `resume`, `error`), `.part` resume, SHA-256 verification, size
  verification, cancellation that preserves partial files, progress callback,
  and `save_existing_file` for viewer save-copy.
- **Upload (`media/upload.rs`)**: chunked file upload, progress, cancellation,
  retry helper, and pending upload bubble reconciliation through
  `Event::UploadFinished` and `MessageUpserted`.
- **Runtime wiring**: `RuntimeBackend::{upload_file, download_media}`,
  `Command::{UploadFile, DownloadMedia}` dispatch, progress/finished events,
  fake backend fixtures, and grammers `Message::download_media` /
  upload-through-`send_media` adapter.
- **Security (`media/security.rs`)**: executable-extension/MIME blocking, MIME
  vs image-header validation, size labels, safe save names, explicit-open rule.
- **Performance (`media/perf.rs`)**: progress coalescing and streaming 8 MiB
  synthetic fixture without full-payload allocation.
- **CLI reuse (`crates/tgx-cli/src/download/transfer_path.rs`)**: sanitization, safe paths,
  `.part` naming, reserved names, and MIME extensions now re-export
  `tgx_core::filename`; desktop media uses the same rules.

## Validation

- `cargo test --quiet -p tgx-desktop --lib media::`
- `cargo test --quiet -p tgx-desktop --test media --offline`
- `cargo test --quiet -p tgx-store cache --offline`
- `cargo test --quiet -p tgx-runtime --test runtime_auth --offline`
- Full workspace fmt/clippy/test/doc checks recorded in the phase summary.

## Deferred

Audio/video playback and progressive streaming are explicitly deferred; see
`docs/adr/0008-media-playback-deferred.md`. UI shows download/save affordances
only, with no dead play controls.
