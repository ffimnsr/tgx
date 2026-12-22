# Phase 7 — Composer and Sending

`crates/tgx-desktop/src/composer/` implements the deterministic composer,
durable drafts/outbox, attachments/upload queue, keyboard/IME behavior, and
send-boundary validation. Rendering remains deferred (Phase 0 TD-001).

## Module map

| Module | Ownership |
|--------|-----------|
| `mod.rs` | `ComposerState`: text/cursor, reply/edit banners, send behavior, send button state, send-plan builder, accessibility checklist |
| `keyboard.rs` | Enter vs Ctrl/Cmd+Enter send resolution, multiline newline, Esc banner cancel, IME composition guard |
| `draft.rs` | Per-peer draft buffer with 400ms debounce, flush, restore |
| `outbox.rs` | Durable optimistic outbox entries, runtime local-id echo reconciliation, ack/failure/retry/reconnect |
| `send_boundary.rs` | CRLF/control sanitization, UTF-16 4096-unit limit, lightweight markdown/token entity extraction |
| `attachments.rs` | Path validation/dedupe, picker/drop/paste state, single `SendMedia` vs multi `SendAlbum` commands, per-file upload commands |
| `upload.rs` | Upload queue states (`Queued`/`Uploading`/`Cancelled`/`Failed`/`Completed`), progress, cancel, retry, error events |
| `typing.rs` | Typing/send-action debounce (3s) with no spam |

## Wiring

- `MainState` owns `ComposerState`; `MainState::open_chat` selects the peer and
  resets composer state while preserving outbox/upload queues.
- `App::select_chat` flushes the previous draft, restores the selected peer's
  draft from the store, and restores optimistic outbox messages into history.
- `App::set_composer_text`/`update_composer_text` update text and send the
  debounced `SendTyping` command.
- `App::send_composer` validates online state, sanitizes/limits text, creates a
  durable outbox entry and optimistic local message for text sends, sends
  `SendText`/`EditMessage`/`SendMedia`/`SendAlbum`, clears or restores composer
  state, and persists draft deletion/updates.
- `App::handle_event` reconciles runtime `MessageUpserted` pending echoes,
  `MessageSendAcked`, `MessageSendFailed`, and `Reconnected` retries against the
  outbox before updating message history, and persists outbox changes through
  the store actor.
- `App::retry_outbox_entry` and `discard_outbox_entry` retry or delete failed
  entries and their optimistic messages.
- `App::start_uploads`, `cancel_upload`, and `retry_upload` drive the upload
  queue with `UploadFile`/`CancelUpload` commands and progress/finish/error
  events.
- Store additions: migration v3 adds `outbox`; `StoreHandle` exposes
  `upsert_draft`/`get_draft`/`delete_draft` and
  `upsert_outbox`/`list_outbox`/`delete_outbox`. The runtime skips persisting
  id-0 optimistic local messages so the outbox remains the durable record until
  ack.

## Deferred decisions

- Emoji picker and recent emoji are explicitly deferred for this release
  (`docs/adr/0006-deferred-emoji-autocomplete.md`); composer remains usable and
  the limitation is tracked as post-MVP.
- Mention/hashtag/command autocomplete is explicitly deferred with the same
  ADR; send-boundary entity extraction still recognizes mentions, hashtags,
  commands, URLs, bold/code/text links.
- Offline text sends are persisted in the store outbox and replayed on restart
  and reconnect, matching `docs/adr/0007-offline-outbox.md`.

## Tests

- Unit tests cover send-plan variants, edit-draft preservation on cancel,
  keyboard/IME/Newline/Esc behavior, paste CRLF/control sanitization,
  attachment path validation and single/album commands, upload progress/
  failure/cancel/retry, draft debounce/flush/restore, outbox echo/ack/failure/
  retry/reconnect/record roundtrip, send boundary length/unsafe/markdown/token
  extraction, typing debounce, and accessibility checklist.
- `crates/tgx-desktop/tests/composer_sending.rs` covers draft switch/overlay/
  restart, optimistic send ack/failure/retry/reconnect/restart, attachments/
  album/upload queue integration, send boundary validation, edit flow, and Esc
  reply cancellation against the scripted runtime and store actor.
