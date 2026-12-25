# ISSUES

This file tracks feature ideas and follow-up work for `tgx`.

The list is intentionally descriptive so it can serve as both a roadmap and an issue drafting source later. Items are grouped by theme, not by implementation order.

## Resiliency

- [x] Add retry with exponential backoff and jitter for username resolution, message fetches, and media chunk downloads.
- [x] Distinguish retryable errors from permanent ones more precisely. Network disconnects, flood waits, timeouts, and transient RPC failures should retry; auth and permission errors should fail immediately.
- [x] Add configurable timeouts for network operations, per-item work, and full batch runs.
- [x] Support resumable downloads from existing `.part` files instead of forcing manual cleanup.
- [x] Add `--keep-partial` so interrupted downloads can be preserved even when the user is not using resume mode.
- [x] Add checkpointing for batch mode so large `--file` runs can continue from previously completed items.
- [x] Handle graceful shutdown on `Ctrl+C` so the CLI stops new work, flushes state, and leaves downloads resumable.
- [x] Detect stale session locks more robustly and add either automatic expiry or a `--force-unlock` recovery flow.
- [x] Reconnect automatically if the MTProto connection drops mid-run in ways not already covered by retry logic.
- [x] Add adaptive pacing to slow down after rate-limit signals instead of continuing at a fixed retry schedule.

## Batch Downloading

- [x] Add `--jobs <N>` for concurrent batch downloads.
- [x] Add explicit `--continue-on-error` and `--fail-fast` modes so batch behavior is intentional instead of implicit.
- [x] Add `--max-failures <N>` to stop a batch after too many failed items.
- [x] Add `--from-line` and `--to-line` to process only part of a large input file.
- [x] Accept CSV or JSONL input in addition to plain text links.
- [x] Support stdin input so users can pipe links directly into the downloader.
- [x] Write a JSONL-style checkpoint/result manifest for every batch item.
- [x] Add input deduplication so the same message is not downloaded twice in one run.
- [x] Add explicit file collision policies with `--skip-existing`, `--overwrite`, and `--resume`.
- [x] Add a way to rerun only failures from a previous checkpoint or manifest file.

## Download Behavior

- [x] Support downloading multiple media items from albums or grouped messages.
- [x] Support choosing media variants, such as largest photo only or original document only.
- [x] Add file naming templates like `--name-template "{chat}_{msg_id}_{filename}"`.
- [x] Support output subdirectories by chat, date, or media type.
- [x] Add filename collision suffixing as an alternative to skip, overwrite, or resume.
- [x] Preserve Telegram message metadata in a sidecar file: message id, chat, sender, date, caption, mime type, and source link.
- [x] Optionally write captions to `.txt` or `.json` sidecars.
- [x] Add content hashing during or after download to support integrity checks and dedupe workflows.
- [x] Add size verification or redownload-on-mismatch when a transfer looks truncated.
- [x] Add `--print-path-only` for scripting use cases.
- [x] Add `--no-progress` and `--quiet` modes for CI and automation.
- [x] Add consistent `--json` and human-readable output modes across commands.

## Discovery and Inspection

- [x] Add `list-chats` to enumerate chats, channels, and groups the current account can access.
- [x] Add `resolve <link|peer>` to show how the CLI interprets a link, username, or numeric id.
- [x] Add `inspect <link|--peer --msg>` to print message metadata without downloading.
- [ ] Add `show-message` or `fetch-caption` to display message text, caption, and media summary directly.
- [ ] Add `history --peer <chat> --limit <N>` to browse recent messages.
- [ ] Add `search --peer <chat> --query <text>` for basic message lookup.
- [ ] Add `list-media --peer <chat> --from <id> --to <id>` to find downloadable messages before downloading them.
- [ ] Add `verify-session` to test whether a saved session is still authorized without doing a full download.
- [ ] Add `config show` to print effective config values and where they were loaded from.
- [x] Add `doctor` to validate config, session path, credentials, and authorization state.
- [ ] Add `version --json` for machine-readable diagnostics.

## Auth and Session

- [ ] Add non-interactive login inputs for automation where Telegram allows them safely.
- [ ] Add account switching with named profiles such as `--profile work` and `--profile personal`.
- [ ] Store multiple sessions under profile names instead of a single default session path.
- [ ] Add `session info` to show session path, last-used time, and authorization status.
- [ ] Add `logout --all-profiles` or `session clear --profile <name>`.
- [ ] Add `whoami --full` to expose more account fields when requested.
- [ ] Warn before destructive logout when multiple profile/session layouts exist.
- [ ] Add optional secure permission checks for session and config files on Unix-like systems.

## Performance

- [x] Cache peer resolution so repeated downloads from the same username do not resolve every time.
- [x] Cache numeric chat-id lookups instead of scanning dialogs repeatedly for the same batch.
- [x] Improve transfer and file-write pipelining for large downloads.
- [x] Add progress metrics like throughput, ETA stability, retry count, and backoff state.
- [x] Add optional parallel chunk downloading if the Telegram client layer supports it safely.
- [x] Avoid repeated metadata fetches when multiple batch items target the same peer.
- [ ] Stream batch input parsing instead of loading the full file or stdin into memory before scheduling work.
- [ ] Make batch prefetch more incremental so large runs can start downloading sooner instead of waiting for all message metadata lookups up front.
- [ ] Add lightweight benchmarks or profiling fixtures for batch parsing, metadata prefetch, and large-file download paths.

## Filtering and Selection

- [ ] Add `download-range --peer <chat> --from <id> --to <id>` to fetch multiple messages at once.
- [ ] Add filters by media type such as photo, video, audio, document, voice, and sticker.
- [ ] Add filters by date range.
- [ ] Add filters by filename extension or MIME type.
- [ ] Add `--min-size` and `--max-size`.
- [ ] Add `--caption-contains` and `--sender`.
- [ ] Add `--only-albums` and `--exclude-albums`.

## Output and Integration

- [x] Add shell completion generation for Bash, Zsh, Fish, and PowerShell.
- [x] Stabilize and document the JSON output schema for scripting and integrations.
- [x] Add `--log-file` and structured logs for long-running jobs.
- [x] Add webhook support or success/failure hooks for automation.
- [x] Add archive mode that stores downloaded item metadata in SQLite or JSON.
- [x] Add export/import support for manifests and checkpoints.
- [x] Emit canonical source links in manifests and output where possible.
- [x] Split reusable logic into a library crate so other Rust tools can integrate with `tgx`.
- [ ] Add archive-aware skip mode so previously downloaded items can be skipped across separate runs, not only within the current checkpoint file.

## Sync and Automation

- [ ] Add `sync --peer <chat>` to mirror new media incrementally from a chat using a saved cursor or state file.
- [ ] Add `watch --peer <chat>` for long-running polling/downloading of newly posted media with existing filters and naming rules.
- [ ] Add `download --latest <N>` and cursor-style selectors such as `--after-msg <id>` / `--before-msg <id>` so users do not need to enumerate links manually for common workflows.

## Safety and UX

- [x] Sanitize filenames more thoroughly for Windows reserved names and trailing dots/spaces.
- [x] Add stronger path traversal hardening for user-supplied filenames.
- [x] Add clearer error classification and exit codes for scripting.
- [x] Add confirmation or warning for ambiguous peer IDs.
- [x] Surface access and permission failures more explicitly, such as “not a member of this channel”.
- [x] Add `--dry-run` to resolve and inspect targets without downloading.
- [x] Add `--yes` for future non-interactive flows that may otherwise prompt.
- [x] Expand help text and examples for private links, batch checkpoints, retries, and profile-based usage.
- [ ] Make the default output mode TTY-aware so interactive use prefers concise human output while non-interactive use keeps stable JSON.

## Testing and Quality

- [ ] Add integration tests around CLI flows such as inspect, doctor, and batch checkpoint recovery.
- [ ] Add retry/backoff tests with injected transient failures.
- [ ] Add tests for interrupted download recovery and resume behavior across multiple retries.
- [ ] Add golden tests for JSON output stability.
- [ ] Add CI checks for `cargo clippy` and cross-platform filename behavior.
- [ ] Split `crates/tgx-cli/src/download/` into smaller modules such as batch, resolve, transfer, and output-path handling so the download pipeline is easier to test and maintain.
- [ ] Add regression tests for `doctor` health reporting and output-mode selection.

---

# Telegram Desktop (`iced`) — Issues

Companion backlog to [`docs/PLAN-telegram-desktop.md`](docs/PLAN-telegram-desktop.md).

This section tracks the `tgx-desktop` work. Items are grouped by plan phase and use stable `TD-###` IDs for cross-references. Check an item only when its acceptance evidence exists.

## Phase 0 — Discovery and Decisions

- [x] **TD-001** Pin the exact `iced` version, feature flags, and upgrade policy. **Done:** `Cargo.lock` records the version; an ADR states why and what APIs are assumed.
- [x] **TD-002** Build a capability matrix for `grammers-client 0.9`: phone code, 2FA, signup, QR, email, dialogs, history, send/edit/delete, albums, upload/download, update stream, folders, search, mark-read, profile, and session list. **Done:** matrix marks each capability high-level, raw TL, or unavailable.
- [x] **TD-003** Spike phone + code + 2FA login through the existing `AppClient` outside the CLI. **Done:** a small test harness signs in, handles 2FA, persists the session, and reports errors.
- [x] **TD-004** Spike `stream_updates` into normalized model events and reconnect behavior. **Done:** scripted updates produce idempotent model changes; reconnect path is documented.
- [x] **TD-005** Spike responsive iced layout and virtualized message list with 10,000 rows and scroll-anchor preservation. **Done:** benchmark notes and a prototype widget show acceptable scroll behavior.
- [x] **TD-006** Spike native file picker, drag-and-drop, clipboard, notifications, tray, and URL scheme registration on Linux, macOS, and Windows. **Done:** platform notes list supported crates and gaps.
- [x] **TD-007** Freeze MVP scope, non-goals, and a feature parity matrix against tdesktop. **Done:** plan and issue backlog reviewed; deferred items live under Post-MVP.
- [x] **TD-008** Write ADR for workspace/crate boundaries and CLI compatibility. **Done:** accepted layout, dependency directions, and migration sequence.
- [x] **TD-009** Write security threat model for credentials, sessions, local cache, media, logs, and passcode. **Done:** threat model names assets, trust boundaries, and controls.
- [x] **TD-010** Write ADR for design tokens and Fluent localization. **Done:** token categories, theme modes, locale fallback, and RTL plan accepted.
- [x] **TD-011** Define the fake `TelegramApi` contract for deterministic tests. **Done:** command/event test contract documented and stubbed.
- [x] **TD-012** Verify current iced APIs, MSRV/toolchain, and CI baseline. **Done:** CI runs `cargo check`, clippy, tests, and fmt on the workspace.

## Phase 1 — Workspace and Shared Core

- [x] **TD-020** Convert repository to a Cargo workspace while keeping the existing `tgx` package and binary working. **Done:** `cargo test --quiet --workspace` passes; CLI binary path is unchanged.
- [x] **TD-021** Extract config, session paths, links, auth, and client lifecycle into `tgx-core`; root CLI uses it. **Done:** no duplicated implementations remain; CLI tests pass.
- [x] **TD-022** Add typed core errors and user-facing error categories. **Done:** auth/network/permission/not-found/storage/media/internal variants exist with stable mapping.
- [x] **TD-023** Move retry classification, pacing, timeouts, and flood-wait helpers into `tgx-core`. **Done:** CLI downloader and desktop runtime share the same helpers.
- [x] **TD-024** Implement resilient client lifecycle: connect, reconnect, session lock, stale DC key cleanup, and cancellation. **Done:** reconnect and lock tests pass.
- [x] **TD-025** Define peer, dialog, message, media, folder, and request ID types with serialization. **Done:** types are protocol-independent and unit-tested.
- [x] **TD-026** Implement raw TL adapter boundary for capabilities missing from grammers high-level APIs. **Done:** raw calls are isolated in `tgx-core::api::raw_tl`; UI never imports TL types.
- [x] **TD-027** Split oversized modules before adding desktop logic; document the module map. **Done:** no edited file approaches 1,000 LOC; `docs/ARCHITECTURE.md` or module comments map ownership.
- [x] **TD-028** Add core tests for link parsing, config parsing, auth error mapping, retry classification, and stale DC repair. **Done:** deterministic tests pass without network.
- [x] **TD-029** Add dependency policy checks and license/audit baseline. **Done:** `cargo audit`/`cargo deny` configuration or documented equivalent runs in CI.
- [x] **TD-030** Update README/CLI docs for workspace layout without changing user-facing behavior. **Done:** build/install instructions remain accurate.

## Phase 2 — Store and Persistence

- [x] **TD-040** Write store ADR choosing SQLite crate, WAL mode, and single-writer actor. **Done:** decision recorded with concurrency rationale.
- [x] **TD-041** Implement migrations table and migration runner. **Done:** upgrade tests cover every previous schema version.
- [x] **TD-042** Implement account registry storage and platform paths. **Done:** accounts can be added, ordered, activated, and removed; paths follow platform conventions.
- [x] **TD-043** Implement peer, dialog, and folder tables with ordering/unread indexes. **Done:** chat list queries are covered by store tests.
- [x] **TD-044** Implement message table, entity/media JSON columns, dedupe keys, and pagination indexes. **Done:** upsert/edit/delete/paging tests pass.
- [x] **TD-045** Add FTS5 local search schema or documented indexed `LIKE` fallback. **Done:** search query tests pass on the selected SQLite build.
- [x] **TD-046** Implement drafts, settings, sync state, downloads, and media cache tables. **Done:** schema and repository tests pass.
- [x] **TD-047** Implement `StoreActor` with single-writer transactions, reads, backpressure, and errors. **Done:** concurrent request tests pass; UI never blocks on SQLite.
- [x] **TD-048** Implement atomic versioned settings writes with defaults for missing fields. **Done:** crash-safe write test and forward-compatible load test pass.
- [x] **TD-049** Implement cache retention, clear-cache, orphan cleanup, and stale `.part` cleanup. **Done:** retention and cleanup tests pass in temp directories.
- [x] **TD-050** Enforce directory/file permissions on POSIX and verify Windows behavior. **Done:** tests assert `0700`/`0600` where supported; docs note platform limits.
- [x] **TD-051** Detect existing CLI session/config and reuse or report lock conflict clearly. **Done:** existing authorized session opens desktop without re-login; concurrent lock shows actionable message.
- [x] **TD-052** Implement cache corruption detection and rebuild-from-server recovery without deleting session. **Done:** corrupt DB test shows recovery path and user prompt.
- [x] **TD-053** Implement DB maintenance: WAL checkpoint, vacuum policy, size reporting. **Done:** maintenance does not block UI; cache size shown in settings.
- [x] **TD-054** Add store integration tests with `tempfile::TempDir`, migrations, and restart persistence. **Done:** tests pass with no fixed shared paths.
- [x] **TD-055** Add passcode-encryption hooks for app-owned settings/cache without claiming session DB encryption. **Done:** interface and limitation documented; full feature tracked in TD-302/TD-303.

## Phase 3 — Runtime and Telegram Service

- [x] **TD-060** Define `Command`/`RuntimeEvent` enums, bounded channel sizes, and request correlation. **Done:** API contract documented and compiled.
- [x] **TD-061** Implement `TelegramRuntime` actor per account owning client, sender pool, update stream, and auth state. **Done:** start/stop/shutdown tests pass with fake transport.
- [x] **TD-062** Ingest update stream into normalized model events with idempotent upserts. **Done:** scripted update tests cover new/edit/delete/reaction-agnostic cases.
- [x] **TD-063** Detect update gaps/cursors and request missing history reconciliation. **Done:** gap test triggers reload and converges without duplicate messages.
- [x] **TD-064** Implement dialog loading, pagination, and refresh events. **Done:** dialogs populate store/model and emit ordered events.
- [x] **TD-065** Implement history loading (older/newer/anchor) with dedupe and has-more state. **Done:** paging tests pass for empty, partial, and overlapping pages.
- [x] **TD-066** Implement send text with optimistic local ID, ack reconciliation, and failure state. **Done:** send test covers pending -> sent and pending -> failed -> retry.
- [x] **TD-067** Implement edit, delete, reply, and forward commands with permission error mapping. **Done:** command tests cover success, forbidden, and not-found.
- [x] **TD-068** Implement mark-read, unread count updates, and debounced read receipts. **Done:** rapid scroll events do not spam mark-read; counts converge.
- [x] **TD-069** Implement typing/send-action and presence events. **Done:** typing expires and presence updates are scoped to active peer.
- [x] **TD-070** Implement reconnect/backoff, flood-wait state, offline detection, and session-revoked transition. **Done:** deterministic tests cover drop, retry, flood wait, and revocation.
- [x] **TD-071** Implement auth commands: request code, submit code, check password, signup, cancel; keep tokens inside actor and clear on end. **Done:** auth tests cover success, wrong code, 2FA, flood, cancel, and token cleanup.
- [x] **TD-072** Decide QR login implementation: raw TL adapter or explicit deferral with ADR. **Done:** ADR accepted; if implemented, token/poll/expiry tests pass.
- [x] **TD-073** Implement folder list loading and read-only folder filtering. **Done:** folder tabs and filtering tests pass.
- [x] **TD-074** Implement local search command and server search command boundary with debounce/cancellation. **Done:** stale query results cannot overwrite newer queries.
- [x] **TD-075** Implement self profile loading and session list/logout-other-sessions commands. **Done:** profile/session tests pass with fake runtime.
- [x] **TD-076** Implement account add/switch/logout lifecycle and max-account policy. **Done:** switching accounts isolates stores, events, and session locks.
- [x] **TD-077** Implement fake runtime with scripted auth, dialog, history, send, and error events. **Done:** tests can run full UI flows without network.
- [x] **TD-078** Add runtime integration tests for reconnect, update gaps, send failure, and cancellation. **Done:** tests are deterministic and use no real network.
- [x] **TD-079** Add structured tracing spans with request/account correlation and redaction. **Done:** redaction test confirms secrets/message text never appear in logs.
- [x] **TD-080** Implement graceful runtime shutdown: cancel requests/transfers, flush store, drop client, release session lock. **Done:** shutdown test exits cleanly and leaves resumable downloads.

## Phase 4 — Boot and Auth UI

- [x] **TD-090** Implement root `App`, `Screen` state machine, boot view, and runtime handle wiring. **Done:** app starts to boot then transitions to Intro or Main.
- [x] **TD-091** Implement config setup screen for missing API credentials with validation and save. **Done:** form writes compatible `config.toml`; invalid input stays inline.
- [x] **TD-092** Implement intro start screen with language/theme quick access. **Done:** start screen navigates to phone/QR and persists quick settings.
- [x] **TD-093** Implement phone screen with country picker, formatting, validation, and existing-account detection. **Done:** tests cover valid/invalid phone and local-account switch.
- [x] **TD-094** Implement code screen with auto-submit, code length, resend/call affordance, error mapping, and flood countdown. **Done:** fake runtime tests cover invalid, expired, flood, and success.
- [x] **TD-095** Implement 2FA password screen with hint, masked input, wrong-password error, and SRP retry. **Done:** password clears after submit; tests cover success/failure/flood.
- [x] **TD-096** Implement signup screen (names, terms, optional photo) behind raw TL adapter, or explicit unsupported state if TD-002 defers it. **Done:** supported path creates account; unsupported path is clearly explained.
- [x] **TD-097** Implement required-email screen if supported by protocol spike; otherwise document deferral and do not show a dead end. **Done:** flow decision recorded and tested.
- [x] **TD-098** Implement QR login screen if TD-072 is adopted: QR render, expiry/refresh, cancel, fallback to phone. **Done:** fake runtime tests cover token refresh, timeout, success, cancel.
- [x] **TD-099** Implement back stack, cancel in-flight auth requests, and reset state safely. **Done:** repeated back/cancel cannot leave stale busy/token state.
- [x] **TD-100** Implement auth finish: persist account, load self, create store/runtime, transition to Main. **Done:** first login and subsequent auto-login tests pass.
- [x] **TD-101** Implement session-revoked/expired transition and re-login prompt. **Done:** revoked session returns to auth with explanation and no data deletion.
- [x] **TD-102** Add auth UI accessibility: labels, focus order, keyboard submit/back, code paste, IME-safe input. **Done:** keyboard-only auth checklist passes.
- [x] **TD-103** Add Fluent keys and user-facing error copy for all auth states. **Done:** no hardcoded auth strings in views; plural/fallback tests pass.
- [x] **TD-104** Add logout confirmation and clear-local-data option. **Done:** cancel is safe; confirmed logout clears session and selected data.
- [x] **TD-105** Add auth UI tests with fake runtime for happy path, 2FA, signup, flood, offline, wrong code, cancel. **Done:** deterministic headless update-loop tests pass.

## Phase 5 — Main Shell and Chat List

- [x] **TD-120** Implement responsive main layout breakpoints (wide/medium/narrow) with pure layout tests. **Done:** resize tests select expected panes.
- [x] **TD-121** Implement top-level navigation: folder rail, chat list, chat pane, info panel, narrow back stack. **Done:** state transitions tested for each layout mode.
- [x] **TD-122** Implement `OverlayStack` for modals/layers with focus trapping and `Esc` close. **Done:** nested overlays close in order; focus returns to opener.
- [x] **TD-123** Implement connection banner for offline/connecting/reconnecting/flood-wait countdown. **Done:** banner updates from runtime events and hides when connected.
- [x] **TD-124** Implement keyboard shortcuts for search, settings, chat navigation, overlay close, and send behavior. **Done:** shortcut tests or manual checklist pass.
- [x] **TD-125** Persist and restore window size/position/maximized state with display clamping. **Done:** invalid/offscreen restore is clamped safely.
- [x] **TD-126** Implement app/profile menu and settings entry points. **Done:** menu actions route to settings/account/overlay states.
- [x] **TD-127** Implement loading skeletons, empty states, and blocking error views for main screens. **Done:** every main screen has defined empty/loading/error rendering.
- [x] **TD-128** Implement app-level error boundary/recovery screen for startup/store failures. **Done:** corrupt store or failed runtime start offers retry/quit/clear-cache.
- [x] **TD-129** Implement live system/light/dark theme switching from settings and OS events. **Done:** token palette updates without restart.
- [x] **TD-130** Implement chat list virtualization with avatar, name, last message, time, unread, pinned, mute, and typing indicators. **Done:** 10k-dialog fixture renders bounded visible rows.
- [x] **TD-131** Implement read-only folder tabs/rail with counts and active folder state. **Done:** folder switch filters chat list and persists selection.
- [x] **TD-132** Implement chat list local search with debounce, cancellation, and empty/no-result states. **Done:** stale query results are ignored; search test passes.
- [x] **TD-133** Implement chat selection: load cached history immediately, mark read, focus composer, update active state. **Done:** selection test covers cached and uncached chats.
- [x] **TD-134** Implement chat list sorting updates from message/edit/read/unread events without full rebuild. **Done:** event-driven ordering tests pass.
- [x] **TD-135** Implement chat list context actions that are in MVP scope (pin/mute/mark read/archive if supported); defer unsupported actions clearly. **Done:** actions route to runtime commands and error states.
- [x] **TD-136** Implement offline/cached chat list state and refresh affordance. **Done:** offline startup shows cached chats with banner and no blocking spinner.
- [x] **TD-137** Add chat list/view-model tests with fake events and virtualization range checks. **Done:** deterministic tests pass.

## Phase 6 — Message History

- [x] **TD-160** Implement `VirtualList`/message window with overscan, estimated/fixed heights, and scroll-anchor preservation on prepend. **Done:** 10k-message scroll and anchor tests pass.
- [x] **TD-161** Implement message bubble rendering for text, entities, links, mentions, hashtags, code, and quotes. **Done:** rich-text rendering tests cover entities and link hit routing.
- [x] **TD-162** Implement message header/footer: sender, avatar, time, edited marker, reply/forward headers, outbound state. **Done:** view-model tests cover all variants.
- [x] **TD-163** Implement date separators, service messages, and album grouping layout. **Done:** grouping/separator tests pass with out-of-order updates.
- [x] **TD-164** Implement media message placeholders, thumbnails, download/save button, and progress. **Done:** media states render from fake media events.
- [x] **TD-165** Implement history pagination older/newer with loading indicators and gap recovery. **Done:** paging tests cover overlap, empty, and gap.
- [x] **TD-166** Implement selection mode, copy text, and message context menu actions in scope. **Done:** copy/selection tests pass; unsupported actions are hidden or disabled.
- [x] **TD-167** Implement unread divider, jump-to-bottom, and jump-to-message behavior. **Done:** scroll requests and unread divider state tested.
- [x] **TD-168** Implement chat header: peer name/avatar/status, mute, search, menu, typing indicator. **Done:** header updates from peer/presence/typing events.
- [x] **TD-169** Wire message actions edit/delete/reply/forward to runtime commands with confirmation for destructive actions. **Done:** command and error tests pass.
- [x] **TD-170** Implement read receipts/views and mark-read debounce from visible messages. **Done:** visibility changes schedule bounded mark-read; tests pass.
- [x] **TD-171** Add message list reducer tests: upsert, edit, delete, dedupe, ordering, pending reconciliation. **Done:** tests pass without UI rendering.
- [x] **TD-172** Add message accessibility: focus order, keyboard scrolling, copy, context menu, labels. **Done:** keyboard-only history checklist passes.
- [x] **TD-173** Add message list performance benchmark/fixture. **Done:** fixture measures frame/build time and memory on 10k messages.

## Phase 7 — Composer and Sending

- [x] **TD-190** Implement multiline composer with configurable Enter vs Ctrl/Cmd+Enter send behavior. **Done:** behavior tests cover both settings and IME composition.
- [x] **TD-191** Implement reply/edit banner with cancel and `Esc` handling. **Done:** switching chats/overlays preserves or cancels state correctly.
- [x] **TD-192** Implement optimistic send queue with local IDs, pending/sent/failed states, retry, and delete failure. **Done:** restart and reconnect tests reconcile pending messages.
- [x] **TD-193** Implement persisted drafts per peer/reply with debounced save and restore. **Done:** draft survives chat switch and app restart.
- [x] **TD-194** Implement attachment picker, drag-and-drop, and clipboard file paste with multi-file/album support. **Done:** file selection and drop tests use fake paths.
- [x] **TD-195** Implement upload queue progress, cancel, retry, and disabled/offline behavior. **Done:** upload failure/cancel/retry tests pass.
- [x] **TD-196** Implement typing/send-action debounce and send button enabled/busy states. **Done:** no typing spam; state tests pass.
- [x] **TD-197** Implement basic emoji picker with recent emoji (or explicitly defer picker and track in post-MVP). **Done:** decision recorded; if implemented, insert/search tests pass.
- [x] **TD-198** Implement mention/hashtag/command autocomplete boundary or explicitly defer with documented gap. **Done:** decision recorded; composer remains usable without it.
- [x] **TD-199** Implement message text limits, entity extraction, and sanitization at send boundary. **Done:** overlong/unsafe input tests pass.
- [x] **TD-200** Add composer accessibility, focus restoration, IME, and paste tests. **Done:** keyboard/IME checklist passes.
- [x] **TD-201** Add composer reducer tests for send/edit/draft/failure/retry/reconnect. **Done:** deterministic tests pass.
- [x] **TD-202** Decide whether offline send queue is persisted/replayed; implement or document limitation. **Done:** ADR and tests match chosen behavior.

## Phase 8 — Media

- [x] **TD-220** Implement media cache directories, cache keys, size accounting, and path safety. **Done:** cache tests use temp dirs and reject traversal.
- [x] **TD-221** Implement off-thread image decode and thumbnail generation with dimension/pixel limits. **Done:** malformed/large image tests fail safely.
- [x] **TD-222** Implement photo viewer with zoom/pan, next/previous, download/save, copy, and close. **Done:** viewer state tests and manual checks pass.
- [x] **TD-223** Implement document download/save with collision policy, `.part` resume, size verification, cancel, and progress. **Done:** fake-chunk resume/cancel/error tests pass.
- [x] **TD-224** Implement upload pipeline and album send integration with progress/cancel/retry. **Done:** fake upload tests pass; pending media bubbles reconcile.
- [x] **TD-225** Implement media cache eviction, clear-cache integration, and disk-full handling. **Done:** LRU and disk-full tests pass.
- [x] **TD-226** Implement media security checks: no auto-open/execute, MIME/size display, decode limits. **Done:** security checklist tests pass.
- [x] **TD-227** Add media transfer integration tests with temporary directories and synthetic chunks. **Done:** no network required; tests clean up temp state.
- [x] **TD-228** Add media cache/transfer performance fixture for a large file. **Done:** progress coalescing and memory stay bounded.
- [x] **TD-229** Decide audio/video playback and streaming explicitly deferred; document UI affordance. **Done:** ADR and deferred issues updated.
- [x] **TD-230** Ensure downloaded file naming/path handling reuses existing `tgx` sanitization and collision rules. **Done:** unit tests match CLI behavior.

## Phase 9 — Settings, i18n, Notifications, Links

- [x] **TD-250** Implement settings framework with section registry, search, and navigation history. **Done:** settings search finds sections/rows; navigation tests pass.
- [x] **TD-251** Implement account/profile settings for display name/bio/username basics where API supports it. **Done:** update tests pass; unsupported fields are hidden.
- [x] **TD-252** Implement appearance settings: theme mode, accent, wallpaper, font scale. **Done:** changes apply live and persist.
- [x] **TD-253** Implement notification settings: enable, preview, sound, mute behavior. **Done:** settings affect notification dispatch and persist.
- [x] **TD-254** Implement privacy/security settings: session list, logout other sessions, local passcode entry point. **Done:** commands and confirmation flows tested.
- [x] **TD-255** Implement data/storage settings: cache size, clear cache, download directory, retention. **Done:** actions report results and update displayed usage.
- [x] **TD-256** Implement language picker with live Fluent reload and persistence. **Done:** switching locale updates visible strings without restart.
- [x] **TD-257** Implement about screen: version, links, log location, licenses, known limitations. **Done:** content matches build metadata.
- [x] **TD-258** Implement network/proxy settings if grammers supports it; otherwise document deferral. **Done:** decision recorded and no dead UI.
- [x] **TD-259** Implement in-app toast system with bounded queue and timed dismissal. **Done:** toast tests cover ordering/timeout/action.
- [x] **TD-260** Implement desktop notifications via `notify-rust` with active-chat suppression, mute, grouping, and click-to-focus. **Done:** fake notification tests and platform manual checks pass.
- [x] **TD-261** Implement tray icon/menu/unread badge if in scope; otherwise document deferral. **Done:** decision recorded; behavior tested where implemented.
- [x] **TD-262** Implement deep-link parser for `tg://` and `t.me` links with safe route validation. **Done:** parser tests cover resolve/openmessage/join/unsupported links.
- [x] **TD-263** Implement in-app deep-link routing to chat/message/join and external URL confirmation. **Done:** unsupported or unsafe links never navigate silently.
- [x] **TD-264** Implement OS URL scheme registration and single-instance argument forwarding if in scope. **Done:** platform docs and manual checks cover registration/forwarding.
- [x] **TD-265** Implement native file dialogs and clipboard integration through platform modules. **Done:** fake and manual tests pass.
- [x] **TD-266** Implement settings/persistence tests for theme, language, notifications, storage, and account sections. **Done:** restart roundtrip tests pass.
- [x] **TD-267** Implement localization completeness check for all Fluent keys and plural forms. **Done:** CI fails on missing keys/unused keys where practical.

## Phase 10 — Search, Multi-Account, Hardening

- [x] **TD-300** Implement local message/chat search UI with FTS results, highlighting, and jump-to-message. **Done:** search tests cover ranking/paging/empty state.
- [x] **TD-301** Implement server global search and in-chat search if protocol adapter supports it; otherwise explicit deferral. **Done:** decision recorded; cancellation/debounce tested.
- [x] **TD-302** Write passcode lock ADR and implement enable/disable/auto-lock state machine. **Done:** wrong passcode, idle lock, restart lock tests pass.
- [x] **TD-303** Implement passcode-derived encryption for app-owned settings/cache using vetted Argon2id + AEAD or OS keyring. **Done:** encrypt/decrypt/recovery tests pass; limitation for session DB documented.
- [x] **TD-304** Audit all logs and error details for secret/message-content leakage; add redaction tests. **Done:** audit checklist and tests pass.
- [x] **TD-305** Harden untrusted input: filename/path traversal, Windows reserved names, link schemes, entity rendering, image limits, MIME handling. **Done:** security test suite passes.
- [x] **TD-306** Add dependency audit/license check to CI and document update process. **Done:** CI gate fails on known disallowed advisories/licenses.
- [x] **TD-307** Document/implement update security policy: no unsigned auto-update; signed manifest/hash if updater added. **Done:** ADR and release checklist agree.
- [x] **TD-308** Implement clear-cache/logout-and-delete-local-data flows with confirmation and accurate scope. **Done:** tests verify selected files removed and session behavior.
- [x] **TD-309** Complete security review against threat model and record residual risks. **Done:** sign-off checklist in docs; issues filed for residuals.
- [x] **TD-310** Implement multi-account switcher, add-account flow, account ordering, and isolation tests. **Done:** switching never leaks store/events/session lock across accounts.
- [x] **TD-311** Implement account removal/logout with active transfer/request cancellation. **Done:** removal test leaves no orphaned tasks or files.
- [x] **TD-312** Implement folder management (create/edit/delete/reorder) if raw TL adapter supports it; otherwise defer with ADR. **Done:** decision recorded; if implemented, roundtrip tests pass.
- [x] **TD-313** Implement session-expiry and reconnect banners across account switch. **Done:** events are scoped to correct account.
- [x] **TD-314** Add performance fixtures: 10k dialogs, 100k messages, large media, cold start. **Done:** benchmarks produce repeatable numbers.
- [x] **TD-315** Optimize startup: defer non-critical work, avoid synchronous network, measure first cached paint. **Done:** budget met or documented.
- [x] **TD-316** Profile message-list scroll and store queries; fix hotspots and N+1 queries. **Done:** profiling notes and before/after results recorded.
- [x] **TD-317** Audit memory bounds for message/image/media caches and task queues. **Done:** stress test stays within configured limits.
- [x] **TD-318** Accessibility audit: keyboard, focus, labels, contrast, scaling, reduced motion, RTL. **Done:** checklist complete with issues fixed or filed.
- [x] **TD-319** Flake audit: temp dirs, no fixed sleeps, bounded waits, task cancellation, paused time where applicable. **Done:** repeated test runs pass without retries.

## Phase 11 — Packaging and Release

- [x] **TD-350** Define versioning, changelog, release profile, and binary metadata. **Done:** About screen and artifacts show version/commit.
- [x] **TD-351** Package Linux artifacts with `.desktop` file, icon, and URL scheme metadata if applicable. **Done:** artifact installs and launches in clean environment.
- [x] **TD-352** Package macOS `.app` bundle with icon, `Info.plist`, signing/notarization steps. **Done:** signed/notarized candidate launches on supported macOS.
- [x] **TD-353** Package Windows installer or portable build with icon, signing, and URL scheme registration if applicable. **Done:** artifact installs/launches on clean Windows VM.
- [x] **TD-354** Document config/data/cache/session paths and CLI migration/compatibility. **Done:** docs match actual runtime paths and tested lock behavior.
- [x] **TD-355** Add CI matrix for Linux/macOS/Windows build, clippy, tests, fmt, docs, and audit. **Done:** all required checks are green and required for merge.
- [x] **TD-356** Add release artifact workflow and checksums. **Done:** reproducible release artifacts and checksums published by CI.
- [x] **TD-357** Write user/developer documentation: build, run, architecture, troubleshooting, security notes, known limitations. **Done:** docs linked from README and plan.
- [x] **TD-358** Run beta manual matrix across platforms and record results. **Done:** checklist signed off; blocking defects fixed or explicitly deferred.
- [x] **TD-359** Complete 1.0 release checklist and sign-off. **Done:** all MVP/beta gates, security review, and packaging checks satisfied.

## Post-MVP / Deferred

- [x] **TD-400** QR login if deferred by TD-072. **Done:** `auth.exportLoginToken` / `importLoginToken`, pure-Rust QR SVG renderer, expiry countdown/poll/refresh, cross-DC & 2FA handoff, phone fallback, runtime + desktop tests; ADR-0005 superseded.
- [x] **TD-401** Required-email verification flow if deferred by TD-097. **Done:** `account.sendVerifyEmailCode` / `account.verifyEmail`, two-step email verification UI and auth flow state machine, runtime + desktop tests; ADR-0005 superseded.
- [x] **TD-410** Inline bots, bot keyboards, and bot commands. **Done:** `raw_tl_bots` (`users.getFullUser`/`bots.getBotCommands`, `messages.getInlineBotResults`/`sendInlineBotResult`/`getBotCallbackAnswer`, `ReplyMarkup` extraction), runtime + fake backend wiring, `/` command autocomplete, `@bot` inline result strip, inline & reply keyboards, callback alert banner, safe external URL opening, and runtime/desktop tests.
- [x] **TD-402** Audio/video playback, streaming, and media viewer playback controls. **Done:** native GStreamer audio/video pipeline (`gstreamer`/`gstreamer-app`/`gstreamer-video`), RGBA video frame rendering in Media Viewer lightbox, inline audio/voice/video cards + docked mini-player bar, play/pause/seek/volume/mute/clean shutdown, ADR-0008 superseded.
- [x] **TD-415** Media streaming and progressive playback. **Done:** `raw_tl_stream` (`upload.getFile` 256 KiB aligned range reads), `ProgressiveMediaBuffer` bounded LRU + sparse disk backing with seek/prefetch/cancel, runtime `StreamMediaChunk` / `MediaChunkLoaded` wiring and tests, ADR-0008 superseded.
- [x] **TD-411** Scheduled messages, rich message editor, and advanced formatting. **Done:** rich markdown/UTF-16 entity extraction (`bold`, `italic`, `underline`, `strike`, `code`, `pre`, `text_url`, `spoiler`, `blockquote`), formatting toolbar + rich bubble rendering + click-to-reveal spoilers, scheduled send (`schedule_date`) + `messages.getScheduledHistory`/`sendScheduledMessages`/`deleteScheduledMessages` panel & runtime tests.
- [x] **TD-404** Stickers, Lottie, custom emoji, reactions, and animated emoji. **Done:** reaction models/commands/events (`messages.sendReaction`, `messages.getAvailableReactions`, `updateMessageReactions`), optimistic reaction updates + update-stream sync, message reaction chips and picker UI, custom emoji entity conversion + alt-glyph rendering, sticker catalog includes animated Lottie/video metadata and custom emoji sets, custom emoji picker tab, sticker bubble rendering via static thumbnail preview (no bundled Lottie decoder), and runtime/desktop tests.
- [x] **TD-416** Contacts management, invite links, and group creation. **Done:** `contacts.getContacts`/`search`/`addContact`/`deleteContacts`/`importContacts`/`block`/`unblock`/`getBlocked`, `messages.createChat`, invite-link export/check/import; normalized models + commands/events, Grammers and fake backend wiring, settings Contacts UI (search, add, edit/delete, block/unblock, blocked list, new group, invite check/join), and runtime/desktop tests.
- [x] **TD-417** Channel/group administration, statistics, and moderation tools. **Done:** full chat/channel member loading, admin rights edit, ban/unban, invite members, leave chat, title editing, broadcast/megagroup statistics; info panel Members/Stats tabs with promote/demote/ban/invite/title/export-invite/leave actions and stats summary; runtime/desktop tests.
- [x] **TD-418** Message translation and Instant View. **Done:** `messages.translateText` + `messages.getWebPage` adapters, normalized translation/Instant View models, runtime/fake wiring, per-message translation with original toggle, native Instant View block reader modal, URL detection from message entities/text, and runtime/desktop tests.
- [x] **TD-420** Full sticker/emoji picker and advanced autocomplete. **Done:** emoji catalog with categories/search/recent, installed sticker catalog (`messages.getAllStickers`/`getStickerSet`/`getRecentStickers`), sticker sending (`messages.sendMedia`), picker panel with emoji/sticker tabs and sticker search, unified `/command`, `@mention`, and `:emoji:` autocomplete popup with Tab/arrow/click selection, and runtime/desktop tests.
- [x] **TD-412** Multiple independent windows and detached account windows. **Done:** logical `WindowRegistry` (main, detached chat, detached account), cascade geometry/dedupe/focus/limits, independent per-window app/desktop state sharing runtime/store handles, iced daemon multi-window root with per-window runtime event fanout and resizing/closing, right-click chat-row context menu + header menu + account drawer detach actions, and lib/desktop tests.

## DEFERRED TASK BACKLOG No need to implement any of these item below.
- [x] **TD-403** Voice message recording and waveform rendering. **Done:** GStreamer Ogg Opus recorder with live peak capture and 5-bit waveform model (`VoiceWaveform`), `Command::SendVoice` upload + `documentAttributeAudio.waveform` conversion, recording strip with timer/cancel/stop and playback waveform rendering, runtime/desktop tests.
- [x] **TD-405** Calls, group calls, screen sharing, and WebRTC. **Done:** raw TL `phone.*` call/group-call/signaling/presentation wrappers, call key exchange verification, runtime call/group-call state + update conversion + events, GStreamer `webrtcbin` C shim (audio/video/screen capture, receive chains, SDP/ICE), group-call `DataJSON` params builder/parser, call modal + group-call control strip/participant controls, desktop/runtime tests, ADR-0013.
- [ ] **TD-406** Secret chats and end-to-end encryption.
- [ ] **TD-407** Stories.
- [ ] **TD-408** TON wallet, Premium, Stars, gifts, and payments.
- [ ] **TD-409** Mini apps and embedded web views.
- [ ] **TD-413** Proxy support if grammers capability requires work.
- [ ] **TD-414** Signed auto-update channels.
- [ ] **TD-419** Cloud theme editor and wallpaper marketplace.
