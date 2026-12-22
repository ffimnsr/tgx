# Phase 6 and 7 Complete

Phases 6 (Message History) and 7 (Composer and Sending) are implemented, wired,
validated, and ticked in `ISSUES.md` (TD-160..TD-173, TD-190..TD-202).

## Phase 6 evidence

- Added `crates/tgx-desktop/src/message_list/` modules: `mod.rs` reducer and
  pagination/gap recovery/actions/read scheduling, `virtualize.rs`, `rows.rs`,
  `rich_text.rs`, `media.rs`, `actions.rs`, `selection.rs`, `read.rs`,
  `accessibility.rs`, and `perf.rs` (10k-message fixture).
- `MainState` embeds `ChatPaneState`/`ChatHeaderState`; `App` wires cached
  history, live `LoadHistory`/`MarkRead`, pagination, gap recovery, message
  actions with delete confirmation, media events, read receipts, jumps, header
  toggles, and accessibility key handling.
- Integration test: `crates/tgx-desktop/tests/message_history.rs` (cached then
  live history, typing/presence header, media events, read receipts, delete
  confirmation, reply banner, jumps, pagination/gap commands).

## Phase 7 evidence

- Added `crates/tgx-desktop/src/composer/` modules: `mod.rs` send plans and
  composer state, `keyboard.rs` Enter/Ctrl+Enter/IME/Esc, `draft.rs` debounced
  per-peer drafts, `outbox.rs` durable optimistic outbox, `send_boundary.rs`
  sanitization/UTF-16 limit/entity extraction, `attachments.rs` picker/drop/
  paste and single/album commands, `upload.rs` upload queue states, `typing.rs`
  debounce.
- Store migration v3 adds `outbox`; `StoreHandle` exposes draft and outbox
  operations. Runtime skips persisting id-0 optimistic messages; outbox is the
  durable record until ack.
- `App` wires composer text/typing, send plan execution, optimistic send,
  outbox echo/ack/failure/reconnect/restart reconciliation, draft flush/restore,
  attachments/album send, and upload queue start/cancel/retry.
- Deferred decisions recorded in `docs/adr/0006-deferred-emoji-autocomplete.md`
  (TD-197/198) and `docs/adr/0007-offline-outbox.md` (TD-202).
- Integration test: `crates/tgx-desktop/tests/composer_sending.rs` (draft
  switch/overlay/restart, optimistic ack/failure/retry/reconnect/restart,
  attachments/album/upload queue, send boundary validation, edit, Esc cancel).

## Validation

- `cargo fmt --all -- --check` exit 0.
- `cargo clippy --workspace --all-targets --offline -- -D warnings` exit 0.
- `cargo test --quiet --workspace --offline` exit 0 (all suites ok; desktop
  93 lib + 11 auth + 7 chat_list + 4 composer_sending + 2 message_history;
  store/core/runtime/CLI suites all ok).
- `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline` exit 0.
- Docs: `docs/phase-6/history.md`, `docs/phase-7/composer.md`,
  `docs/ARCHITECTURE.md`, ADR 0006/0007.

## Next

- Phase 8 (Media, TD-220..TD-229): runtime media transfer commands currently
  report unsupported (`DownloadMedia`/`UploadFile`), so Phase 8 owns the
  pipeline, cache, viewer, and album/upload integration.
