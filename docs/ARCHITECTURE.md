# Architecture

`tgx` is a Cargo workspace with a CLI package and shared library crates.
The CLI keeps its `tgx` binary name and public `tgx::*` modules from
`crates/tgx-cli/src/main.rs` and `crates/tgx-cli/src/lib.rs` while the reusable
logic moves into workspace crates.

## Workspace layout

| Path | Package | Responsibility |
|------|---------|----------------|
| `crates/tgx-cli` | `tgx-cli` | CLI parsing, commands, output formatting, download orchestration, thin compatibility wrappers; binary `tgx`, library crate `tgx` |
| `crates/tgx-core` | `tgx-core` | Config, session paths/lock, link parsing, auth/client lifecycle, typed errors, retry/pacing/timeouts, protocol-independent model, command/event API, raw TL boundary |
| `crates/tgx-store` | `tgx-store` | SQLite schema/migrations, account/dialog/message/draft/download/media repositories, single-writer actor, settings, cache retention, compatibility detection, recovery, maintenance, passcode hooks |
| `crates/tgx-runtime` | `tgx-runtime` | Per-account runtime actor, backend boundary (grammers + fake), bounded command/event channels, update ingestion/gap reconciliation, auth/reconnect/flood handling, account manager |
| `crates/tgx-desktop` | `tgx-desktop` | `tgx-desktop` iced application shell and `widgets::virtual_list` prototype over the headless boot/auth/main-shell state machines, validation, Fluent message keys/fallback catalog, view models, and keyboard/accessibility model |

Dependency direction:

```text
tgx-cli (bin tgx) ──> tgx-core

tgx-runtime ──> tgx-core, tgx-store
tgx-desktop ──> tgx-core, tgx-store, tgx-runtime

tgx-core  (no dependency on tgx-store, runtime, desktop, or CLI)
tgx-store (no dependency on tgx-core, runtime, desktop, or CLI)
```

`tgx-core::api::raw_tl` is the only place that imports `grammers_client::tl`.
UI code and the CLI call the normalized helpers there instead of raw TL types.
The CLI compatibility modules (`crates/tgx-cli/src/config.rs`,
`crates/tgx-cli/src/session.rs`, `crates/tgx-cli/src/link.rs`,
`crates/tgx-cli/src/auth.rs`) re-export the core implementations and keep only
CLI prompt/command wrappers so existing `tgx::*` imports and JSON output remain
stable.

## Core module map (`crates/tgx-core/src`)

| Module | Ownership |
|--------|-----------|
| `config.rs` | `AppConfig`, `load_config`, `render_config`, `write_config` |
| `session.rs` | Platform session/config paths, `SessionLock`, cleanup |
| `link.rs` | Telegram message link parsing |
| `auth.rs` | `AppClient`, `build_client`, reconnect, stale DC key cleanup |
| `client.rs` | `ResilientClient`, cancellation token, pacing/lifecycle |
| `error.rs` | `ErrorCategory`, `CoreError`, sign-in error mapping |
| `retry.rs` | Retry config, backoff, flood-wait parsing, session/file-reference classification |
| `timeout.rs` | `TimeoutConfig`, `run_request` |
| `pacing.rs` | Adaptive flood-wait pacing state |
| `model/` | `AccountId`, `PeerId`, `MessageId`, `FolderId`, `MediaId`, `RequestId`, peer/dialog/message/media/folder types |
| `api/` | `Command`, `Event`, `TelegramApi` contract, `raw_tl` adapter boundary |

## Store module map (`crates/tgx-store/src`)

| Module | Ownership |
|--------|-----------|
| `store.rs` | Connection pragmas (WAL, foreign keys, busy timeout), migrations, `quick_check` |
| `migrations.rs` | Versioned schema migrations and `migrate_to` upgrade runner |
| `accounts.rs` | Account registry: add, order, activate, remove |
| `chats.rs` | Peers, dialogs, folders, ordering/unread queries |
| `messages.rs` | Message upsert/edit/delete, dedupe keys, keyset pagination, search sync |
| `drafts.rs` | Per-peer drafts |
| `outbox.rs` | Durable offline text-send outbox rows |
| `search.rs` | FTS5 when available, documented indexed `LIKE` fallback otherwise |
| `state.rs` | Sync state, versioned settings rows, downloads, media cache |
| `settings.rs` | Atomic versioned settings JSON file with defaults/forward compatibility |
| `actor.rs` | Single-writer `StoreActor` with bounded backpressure and async handle |
| `cache.rs` | Retention, clear-cache, orphan cleanup, stale `.part` cleanup |
| `maintenance.rs` | WAL checkpoint, vacuum policy, DB/cache size reporting |
| `compat.rs` | Existing CLI session/config reuse and session-lock conflict detection |
| `recovery.rs` | Corruption detection, cache backup/recreate, rebuild-from-server flag (session untouched) |
| `crypto.rs` | Passcode-encryption hook interface for app-owned payloads only |
| `paths.rs` | Platform paths and POSIX `0700`/`0600` permissions |

## Store concurrency and persistence

- SQLite runs in WAL mode with `synchronous=NORMAL` and foreign keys enabled.
- `StoreActor` owns one connection on a dedicated OS thread. All writes run in
  transactions through the actor; callers send requests over a bounded channel
  and await oneshot replies, so UI/async code never blocks on SQLite.
- Migrations are applied in order, each in a transaction, and recorded in
  `schema_migrations`. Upgrade tests cover every previous schema version.
- Settings files are written with temp file + `fsync` + atomic rename. Missing
  fields default and unknown future fields are ignored.
- The database stores an app-owned cache/mirror. If corruption is detected,
  `recovery::open_or_recover` moves the corrupt DB/WAL/SHM aside, recreates an
  empty schema, and returns `needs_rebuild_from_server = true`; the Telegram
  session file is never deleted.
- POSIX permissions are enforced as `0700` for app directories and `0600` for
  database/settings files. Windows ACLs inherit from the user profile directory;
  this crate does not replace them.
- Passcode hooks (`crypto::EncryptionHook`) apply to app-owned settings/cache
  payloads only. The grammers-owned Telegram session database is not encrypted
  by this interface (full feature tracked in TD-302/TD-303).

## Runtime module map (`crates/tgx-runtime/src`)

| Module | Ownership |
|--------|-----------|
| `backend.rs` | `RuntimeBackend` transport seam, normalized pages/outcomes/updates |
| `grammers_backend.rs` | Live grammers implementation |
| `fake.rs` | Scripted deterministic backend for tests |
| `actor.rs` | Per-account `RuntimeActor` (commands, cancellations, debounce, updates, store writes, reconnect) |
| `channel.rs` | Cloneable `RuntimeHandle` / `TelegramRuntime` with bounded channels |
| `state.rs` | Normalized runtime model state, pending sends/reads, flood wait, typing/presence |
| `accounts.rs` | `AccountManager` with isolated stores/events/session locks and account limit |

## Desktop module map (`crates/tgx-desktop/src`)

| Module | Ownership |
|--------|-----------|
| `app.rs` | Root `App`, `Screen` boot/config/intro/auth/main/recovery state machine, runtime/store wiring, logout/session-revoked transitions, view models |
| `main_shell.rs` | `App` main-shell wiring: cached chat list hydration, chat/folder selection, drafts/outbox/upload queue, message actions, read receipts, shortcuts, menu routing, window state, theme OS events, recovery actions |
| `main_state.rs` | `MainState` layout/navigation/panes, narrow back stack, overlay/menu/shortcut dispatch, runtime event application, chat pane history/composer state, effective send-permission sync |
| `layout.rs` | Responsive wide/medium/narrow breakpoints and pane placement plans |
| `overlay.rs` | `OverlayStack` modals/layers with focus trapping and Esc close |
| `banner.rs` | Connection/flood-wait banner state driven by runtime events |
| `shortcuts.rs` | Main-shell keyboard shortcuts and configurable send behavior |
| `window.rs` | Persisted window geometry with display clamping |
| `menu.rs` | App/profile menu and settings section routing |
| `theme.rs` | Light/dark token palettes and live system/light/dark theme state |
| `view_state.rs` | Loading/empty/error render states for every main pane |
| `error_boundary.rs` | Startup/store/runtime recovery screen and actions |
| `chat_list/` | Chat list state (`mod.rs`), row/folder view models and context actions (`rows.rs`), virtualization range math (`virtualize.rs`), debounced local search (`search.rs`) |
| `comments.rs` | Channel post comment-thread state, page loading, older-page paging, and active comments/chat media resolution |
| `message_list/` | History reducer/pagination/actions (`mod.rs`), virtualized list (`virtualize.rs`), bubble rows/grouping (`rows.rs`), rich text/links (`rich_text.rs`), media states (`media.rs`), actions (`actions.rs`), selection (`selection.rs`), read debounce (`read.rs`), accessibility (`accessibility.rs`), 10k perf fixture (`perf.rs`) |
| `composer/` | Composer state/send plan (`mod.rs`), posting-permission gating (`ChatSendPermissions`), keyboard/IME (`keyboard.rs`), drafts (`draft.rs`), outbox reconciliation (`outbox.rs`), send boundary (`send_boundary.rs`), attachments (`attachments.rs`), upload queue (`upload.rs`), typing debounce (`typing.rs`) |
| `media/` | Cache/LRU/path safety (`cache.rs`), off-thread decode and limits (`decode.rs`), photo viewer (`viewer.rs`), resumable download engine (`transfer.rs`), upload pipeline (`upload.rs`), security classification (`security.rs`), large-file fixture (`perf.rs`) |
| `media_shell.rs` | App media cache, thumbnail, viewer, save-copy, and clear-cache wiring |
| `settings/` | Settings section/row registry, search, navigation history (`mod.rs`), profile editor (`profile.rs`), appearance (`appearance.rs`), persisted storage/passcode entry (`persistence.rs`) |
| `settings_shell.rs` | App settings wiring: persistence, live theme/language/notifications/storage, profile updates, sessions, deep links, toasts, platform dialog/clipboard |
| `notifications.rs` | Notification settings, active-chat/mute suppression, grouping, click-to-focus, fake backend |
| `toast.rs` | Bounded in-app toast queue with timed dismissal and actions |
| `deep_links.rs` | Safe `tg://`/`t.me` parsing, external URL confirmation, unsupported rejection |
| `platform.rs` | File dialog/clipboard traits and fakes, URL-scheme descriptor, single-instance launch forwarding |
| `about.rs` | About metadata (version + build commit), links, log location, licenses, known limitations |
| `accounts.rs` | Multi-account switcher rows, phone masking, ordering, add/remove confirmation |
| `accounts_shell.rs` | App account switching, add/remove flows, manager attachment, active-account reset |
| `search.rs` | Local/server message search state, debounce, paging, snippets, stale rejection |
| `search_shell.rs` | App message search wiring, scope selection, tick/send/cancel, jump-to-message |
| `crypto.rs` | Argon2id + XChaCha20-Poly1305 envelopes for passcode verifier/settings/media cache |
| `passcode.rs` | Passcode record, lockout, idle/minimize/restart lock state machine |
| `passcode_shell.rs` | App passcode enable/disable/unlock/lock wiring, encrypted settings/cache sync |
| `security_shell.rs` | Clear-cache confirmation and scoped logout helpers |
| `performance.rs` | 10k dialog / 100k message / large media / cold-start fixtures and startup metrics |
| `auth.rs` | `AuthFlow` phone/code/password/signup states, back/cancel cleanup, flood countdown, accessibility checklist |
| `validation.rs` | API credential, country/phone, code, password, and signup validation |
| `i18n.rs` | Stable Fluent message keys, English fallback catalog, placeholder/plural helpers |
| `locales/en/auth.ftl` | Fluent resource entries for auth message keys |
| `locales/en/main.ftl` | Fluent resource entries for main-shell message keys |

See `docs/phase-3/runtime.md`, `docs/phase-4/auth-ui.md`,
`docs/phase-5/main-shell.md`, `docs/phase-6/history.md`,
`docs/phase-7/composer.md`, `docs/adr/0005-qr-login-deferred.md`,
`docs/adr/0006-deferred-emoji-autocomplete.md`,
`docs/adr/0007-offline-outbox.md`, `docs/phase-8/media.md`,
`docs/phase-9/settings.md`, `docs/phase-10/search.md`,
`docs/phase-10/multi-account.md`, `docs/phase-10/security-audit.md`,
`docs/phase-10/performance.md`, `docs/phase-10/accessibility.md`,
`docs/phase-10/flake-audit.md`, `docs/adr/0008-media-playback-deferred.md`,
`docs/adr/0009-desktop-platform-deferrals.md`,
`docs/adr/0010-passcode-lock.md`, `docs/adr/0011-update-security.md`, and
`docs/adr/0012-folder-management-deferred.md` for the runtime, auth,
main-shell, history, composer, media, settings, search, multi-account,
passcode, hardening, and platform decisions.

## File-size rule

Every source file stays under 1,000 lines. Oversized download modules were split
into `transfer.rs` + `transfer_path.rs` + `transfer_stream.rs` and
`batch/mod.rs` + `batch/input.rs` + `batch/jobs.rs`. The runtime actor was split
into `actor.rs` + `actor/commands.rs` + `actor/events.rs` +
`actor/persistence.rs` + `actor/support.rs`, and runtime integration tests into
`runtime_core.rs` + `runtime_auth.rs`.

## Validation

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --quiet --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```
