# Telegram Desktop on `iced` — Implementation Plan

**Status:** Draft for implementation
**Target repository:** `tgx` (`/home/pastel/Projects/tgx`)
**Target binary:** `tgx-desktop`
**Reference implementation:** official Telegram Desktop source checkout at `examples/tdesktop`
**Companion backlog:** [`ISSUES.md`](../ISSUES.md)

## 1. Executive Summary

Build a native cross-platform Telegram desktop client in Rust with `iced`, using the existing `tgx` MTProto code and `grammers-client` instead of Qt/C++. The official Telegram Desktop sources under `examples/tdesktop` are the behavioral and architectural reference for startup order, account/session ownership, onboarding, window navigation, data updates, storage, and media handling.

The implementation must not copy GPLv3 source from `examples/tdesktop` into the MIT-licensed `tgx` codebase. It may study and independently implement the same flows and boundaries. `examples/tdesktop` is an ignored local checkout used as a design reference only.

The client is built as four layers:

1. `tgx-core`: config, credentials, MTProto lifecycle, auth state machine, links, retries, pacing, peer/message model, and raw TL adapters.
2. `tgx-store`: local-first SQLite cache for accounts, peers, dialogs, messages, drafts, settings, sync state, and transfer metadata.
3. `tgx-media`: thumbnail generation, image decode limits, media cache, download/upload workers, and progress events.
4. `tgx-desktop`: `iced` application, Elm-style state/update/view, runtime actor handles, theme, localization, platform integration, and packaging.

The first release is an MVP focused on daily messaging: login, cached chat list, message history, sending/editing/deleting text, media thumbnails and file transfer, basic settings, themes, notifications, and safe local persistence. Calls, secret chats, stories, wallets, bots/webviews, streaming playback, and similar large surfaces are explicitly deferred.

## 2. Goals, Non-Goals, and Success Criteria

### 2.1 Product Goals

- Sign in with a Telegram account using phone number, login code, 2FA password, and account signup where supported; support QR login only if the protocol spike proves it reliable.
- Show chats and message history immediately from local cache, then reconcile with the live MTProto update stream.
- Send, edit, reply to, delete, and receive text messages with optimistic local echo and durable pending/failed state.
- Display and transfer photos, documents, and albums with resumable downloads, upload progress, cancellation, and safe path handling.
- Provide a responsive desktop layout that works in wide, medium, and narrow windows.
- Support light/dark/system themes, localization, keyboard navigation, clipboard, drag-and-drop, native file dialogs, notifications, and `t.me`/`tg://` link routing.
- Isolate accounts so multiple accounts can be added without leaking data or sessions between them.
- Keep secrets out of logs and keep local data permissions restrictive.
- Keep modules small and testable; respect the repository rule that files approaching 1,000 LOC must be split instead of growing.

### 2.2 MVP Boundary

MVP includes:

- First-run credential setup when `config.toml` is missing.
- Phone + code + 2FA password login, logout, session reuse, and session-revoked handling.
- Account signup through a raw TL adapter if the grammers gap is verified; otherwise the UI must state that new-account creation requires the official client and the issue remains tracked.
- QR login only if the Phase 0 protocol spike proves the raw TL path reliable; otherwise it is explicitly deferred.
- Chat list with folders shown read-only, unread counts, pinned state, last-message preview, and local search.
- Chat history with pagination, date separators, replies, forwards, albums, service messages, media placeholders, and read receipts.
- Composer with multiline text, drafts, reply/edit mode, file attachment, drag-and-drop, paste, optimistic send, retry, and failure UI.
- Photo thumbnails and a basic photo viewer; document download/save; upload of selected files.
- Local cache search for chats and messages.
- Settings for account/profile basics, appearance, notifications, storage/cache, language, and about.
- Desktop notifications, in-app toasts, and deep-link handling.
- Optional local passcode lock and at-rest encryption of app-owned cache/settings before beta (not required for the first internal MVP cut).

### 2.3 Explicit Non-Goals for MVP

These are deferred and must not expand MVP scope:

- Voice/video calls, group calls, screen sharing, and WebRTC.
- Secret chats and end-to-end encryption (`tde2e` in tdesktop).
- Stories, TON wallet, Premium/Stars payments, gifts, and auctions.
- Mini apps, embedded web views, inline bots, bot keyboards, and payment flows.
- Audio/video streaming playback, voice message recording, waveform rendering, and media editor.
- Sticker/Lottie playback, custom emoji rendering, reactions, and animated emoji.
- Channel administration, statistics, giveaway management, and advanced privacy controls.
- Cloud theme editor, wallpaper marketplace, and language pack marketplace.
- Multiple independent account windows and multi-window chat detachment.
- Auto-update execution. An updater may only be added later with signed manifests and hash verification.

### 2.4 Success Criteria

| Area | Target |
|---|---|
| Cold start to cached chat list | Under 2 seconds on a typical development laptop after first sync |
| Message list scrolling | Smooth with 10,000 cached messages; visible-range virtualization and no per-frame full-list rebuild |
| Reconnect | Automatic reconnect with bounded backoff; connection state visible within 5 seconds |
| Local-first behavior | Cached chats/history remain readable while offline; failed writes are visible and retryable |
| Memory | Bounded image/message caches; no unbounded message-list retention in view state |
| Security | No tokens, login codes, passwords, API hashes, or message text in logs; session/data files use restrictive permissions |
| Quality gates | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --quiet --workspace`, and workspace rustdoc check pass in CI |
| Testability | Auth, runtime, store, and view-model logic testable without live Telegram network access |

## 3. Reference Study: Official Telegram Desktop Flow

The paths below are relative to `examples/tdesktop/Telegram/SourceFiles/` unless stated otherwise. They establish behavior and ownership boundaries, not code to copy.

### 3.1 Startup and Ownership Chain

Official startup path:

```text
main.cpp
  -> Core::Launcher::exec()                         core/launcher.cpp
     -> platform/logging/options initialization
     -> executeApplication()
        -> Sandbox::start()
           -> Core::Application::run()              core/application.cpp
              -> startLocalStorage()
              -> create window controllers
              -> startDomain()
              -> show active account/window
              -> firstShow()/finishFirstShow()
```

Key observations:

- `core/launcher.cpp` owns process-level setup before any UI: working directory, logging, platform startup, command-line arguments, and launch mode.
- `core/application.cpp` initializes local storage, global styles, fonts, shortcuts, media services, window controllers, and then starts the account domain.
- `main/main_domain.cpp` owns the multi-account domain. `Domain::start` opens local storage and activates accounts; `activateAfterStarting` chooses the active account and starts watching sessions.
- `main/main_account.cpp` owns per-account local storage and MTProto startup; `createSession` creates the logged-in session object.
- `main/main_session.cpp` constructs the session-owned services: API wrapper, update stream, download manager, uploader, storage facade, and `Data::Session`.
- `window/window_controller.cpp`, `window/main_window.cpp`, and `window/window_session_controller.cpp` own the window shell, primary/secondary windows, and session-aware navigation.
- `mainwidget.cpp` and `window/window_columns.cpp` own the main columns: folders/chat list, history/chat, and information panels.

### 3.2 Account and Session Model

tdesktop separates three concepts that must remain separate in the iced client:

- **Domain**: list of accounts, active account, account ordering, local domain storage, global settings, and notification ownership.
- **Account**: one Telegram authorization environment, its MTProto instance/configuration, and its local account storage.
- **Session**: a logged-in user session that owns data, API managers, update handling, storage facade, downloader, and uploader. `SessionController` is a per-window view/navigation controller, not the network session itself.

This is the basis for the iced design: `AccountRegistry` owns `AccountHandle`s; each `AccountHandle` owns one `SessionRuntime`; each `SessionRuntime` owns one `TelegramRuntime`, one `StoreHandle`, one `MediaHandle`, and its model state. Window/navigation state stays in the `iced` app and refers to account/session IDs, never directly to network clients.

### 3.3 Onboarding and Authentication Flow

tdesktop onboarding is a step stack implemented in `intro/`:

```text
StartWidget
  -> QrWidget (optional QR path)
  -> PhoneWidget
       -> EmailWidget (when server requires email setup)
       -> CodeWidget
            -> PasswordCheckWidget (when 2FA is enabled)
            -> SignupWidget (when account registration is required)
            -> finish -> Main window
```

Relevant behavior:

- `intro/intro_widget.cpp` owns step history, back/forward navigation, error display, reset-account action, terms display, and the connection-state widget.
- `intro/intro_phone.cpp` validates the number, checks whether that phone already matches a local account, requests a login code, handles flood waits and server errors, and moves to code/email/QR as required.
- `intro/intro_code.cpp` collects the code, handles resend/call timing, maps invalid/expired code errors, detects `SESSION_PASSWORD_NEEDED`, and asks for cloud password state.
- `intro/intro_password_check.cpp` performs the cloud-password SRP check and handles invalid password, expired SRP ID, flood wait, and recovery-code paths.
- `intro/intro_signup.cpp` collects first/last name and optional photo/terms before account creation.
- `intro/intro_qr.cpp` handles QR token login.
- `intro/intro_start.cpp` is the initial entry point and starts QR/phone entry.
- `intro/intro_email.cpp` covers email setup required by newer Telegram flows.

The iced implementation keeps the same state-machine shape but replaces Qt widgets with `IntroState` + `Element` views. Protocol tokens and secrets stay inside the runtime actor; UI state stores an attempt ID and display-safe fields only.

### 3.4 Main Window and Chat Flow

tdesktop main UI flow:

```text
Window::Controller
  -> MainWindow
     -> SessionController
        -> MainWidget / Columns
           -> folder rail / chat list (dialogs)
           -> chat section (history view + message list + composer)
           -> info/profile/settings sections
        -> layers/boxes/toasts
        -> notifications/theme/connection state
```

Relevant areas:

- `window/window_controller.cpp` and `window/main_window.cpp`: OS window, primary/secondary roles, window state, title bar, saved windows.
- `window/window_session_controller.cpp`: per-window session navigation, active chat, chat themes, settings, sections, and session-scoped UI services.
- `window/window_columns.cpp`: responsive columns for chat list, chat history, and information panel.
- `dialogs/`: chat list rows, search, folders/tabs, stories strip, and top-bar elements.
- `history/`: `History`, `HistoryItem`, message model, history view sections, message list widgets, and message elements.
- `chat_helpers/`: composer field, mentions/hashtags/commands, emoji/sticker picker, bot keyboard, and paste/drop handling.
- `settings/`: settings framework, searchable settings index, and section pages.
- `window/themes/`: theme and wallpaper loading/applying.
- `window/notifications_manager.cpp`: notification scheduling/grouping and native backends.
- `core/links/`: `t.me` and `tg://` deep-link handling and in-app routing.
- `boxes/` and `ui/layers/`: modal boxes, layers, and toasts.

The iced client does not reproduce Qt's widget hierarchy. It reproduces the same user-visible flow: window shell -> chat list -> active chat -> composer/info/settings, with overlays and navigation state owned by the root app.

### 3.5 Data, Updates, Storage, and Media Flow

tdesktop's data path is:

```text
MTProto updates
  -> Api::Updates
  -> ApiWrap request managers
  -> Data::Session registry (peers, histories, messages, media)
  -> Data::Changes change bus
  -> reactive UI subscribers

user action
  -> API request
  -> response / update
  -> Data::Session mutation
  -> change bus
  -> UI redraw

local persistence
  -> Storage::Facade / local storage / account storage
  -> settings, cache, drafts, sync state

media transfer
  -> Storage::DownloadManagerMtproto / uploader
  -> media model
  -> UI progress and local file state
```

Key architectural lessons:

- There is one authoritative per-session data registry. Widgets do not own copies of peer/message state; they observe changes.
- Network callbacks must not outlive UI state. The Rust equivalent is correlation IDs, cancellation tokens, and scoped state transitions.
- Local storage is a cache/settings layer, not the source of server truth. Reconciliation after reconnect must be explicit.
- Downloads/uploads are long-running services with progress/cancel/resume, not blocking UI calls.
- Media model and UI rendering are separate: a message owns media metadata; a media service resolves bytes/thumbnails and reports readiness.

### 3.6 Mapping tdesktop Concepts to `iced`

| tdesktop concept | iced client equivalent |
|---|---|
| `Core::Application` | `tgx_desktop::App` root state plus runtime supervisor |
| `Main::Domain` | `AccountRegistry` |
| `Main::Account` | `AccountHandle` (client/session/store/media handles) |
| `Main::Session` | `SessionRuntime` (per-account service state) |
| `Data::Session` registry | `ModelStore`/`DataStore` with normalized entities |
| `Data::Changes` + `rpl` | `RuntimeEvent`/`StoreEvent` + iced `Subscription` |
| `ApiWrap` + `Api::Updates` | `TelegramRuntime` actor with `Command`/`Event` enums |
| `Storage::Facade`/`localstorage` | `tgx-store` SQLite + versioned settings |
| `Window::Controller`/`SessionController` | `WindowState`/`NavigationState` in `App` |
| `MainWidget`/`Columns` | responsive `view` composition (`row!`, `container`, `scrollable`) |
| `RpWidget`/`Ui::` widgets | iced widgets + project widget helpers |
| `Ui::Show` boxes/layers | `OverlayStack` rendered as a modal layer |
| `crl::on_main`/`crl::async` | Tokio tasks, `Task::perform`, cancellation tokens |
| `tr::` localization | Fluent bundles with `unic-langid` |
| `style_*.style` | `Theme`/design-token structs, no hardcoded dimensions in views |
| `Ui::Text::String` rich text | rich-message view model + iced spans/link hit regions |

### 3.7 What to Retain and What to Reject

Retain:

- Explicit separation of domain, account, session, window, and view state.
- Explicit onboarding state machine with back stack, cancellation, and typed error handling.
- One data registry per session with change events and a local-first cache.
- Separate media transfer service with progress, resume, cancel, and retry.
- Responsive columns, settings framework, theme tokens, and deep-link routing.
- Persisted window state, drafts, settings, and per-account isolation.

Reject for the Rust client:

- Qt widget ownership and manual painting as the default UI strategy.
- Porting `rpl`/`crl` or the style DSL wholesale; use iced state, Tokio, and typed Rust structs.
- Monolithic translation units and giant controller files.
- Reimplementing tdesktop's updater, webview, wallet, calls, or custom local-storage crypto in MVP.
- Copying GPLv3 code or assets into the MIT repository.

## 4. Target Architecture

### 4.1 Workspace and Crate Boundaries

Keep the existing `tgx` CLI package working while introducing a workspace:

```text
Cargo.toml                    # virtual workspace root
crates/tgx-cli/               # existing CLI binary (tgx) and compatibility library surface
crates/tgx-core/              # protocol/auth/config/model/retry/pacing, no UI, no iced
  src/lib.rs
  src/config.rs
  src/auth.rs
  src/session.rs
  src/link.rs
  src/error.rs
  src/retry.rs
  src/pacing.rs
  src/model/{peer,dialog,message,media,folder}.rs
  src/api/{commands,events,updates,raw_tl}.rs
crates/tgx-store/             # local persistence, no UI, no iced
  src/lib.rs
  src/actor.rs
  src/migrations/
  src/repos/{accounts,peers,dialogs,messages,folders,drafts,settings,transfers}.rs
crates/tgx-media/             # media cache, thumbnails, transfer workers
  src/lib.rs
  src/cache.rs
  src/thumbnail.rs
  src/download.rs
  src/upload.rs
  src/image_decode.rs
crates/tgx-desktop/           # iced application
  src/main.rs
  src/app.rs
  src/message.rs
  src/runtime.rs
  src/service.rs
  src/state/{boot,intro,main,chat,settings,overlay,window}.rs
  src/view/{boot,intro,main,chat_list,history,composer,settings,overlay}.rs
  src/widgets/{virtual_list,message_text,avatar,toast,modal}.rs
  src/theme.rs
  src/i18n.rs
  src/platform/{notifications,deep_links,tray,file_dialog}.rs
```

Rules:

- `tgx-core`, `tgx-store`, and `tgx-media` must not depend on `iced`.
- `tgx-desktop` must not call `grammers` or SQLite directly; it goes through handles/commands.
- The `tgx-cli` package migrates to `tgx-core`; keep its existing public library exports as re-exports where practical.
- Split any file approaching 1,000 LOC before editing it. No new `app.rs` mega-file; state modules and view modules are feature-scoped.
- Add dependencies only after checking reuse and license. Keep `Cargo.lock` committed.

### 4.2 Runtime Model

Use Tokio for long-lived actors and iced tasks for short UI-triggered futures.

- `TelegramRuntime` (one per account):
  - Owns `grammers_client::Client`, `SenderPool` runner, update stream task, and auth attempt state.
  - Receives `Command` values over a bounded `mpsc` channel.
  - Emits `RuntimeEvent` values over a bounded channel or broadcast channel.
  - Serializes auth/connect/reconnect lifecycle and flood-wait pacing.
  - Keeps protocol tokens (`LoginToken`, password token, code hash) inside the actor and zeroizes/drops them when an attempt ends.
  - Uses raw TL `Client::invoke` through `tgx-core::api::raw_tl` only for capabilities missing from grammers high-level APIs.
- `StoreActor` (one per account, plus optional app-level store):
  - Owns the SQLite connection; single writer with WAL.
  - Receives read/write requests and replies through `oneshot` or emits store events.
  - Runs blocking SQLite work on a dedicated blocking task/thread; never blocks the iced update loop.
- `MediaActor` (one per account):
  - Owns bounded download/upload queues, cancellation tokens, progress throttling, thumbnail tasks, and cache accounting.
  - Emits progress/ready/failed events; never decodes large images on the UI thread.
- `App` (iced):
  - Owns only UI/navigation/read-model state and actor handles.
  - `update` is deterministic given current state + message, and returns `Task<Message>` for one-shot effects.
  - `subscription` streams actor events into messages.

Channel rules:

- Bounded channels with explicit capacities; apply backpressure and coalesce high-frequency progress events (for example, throttle progress updates to ~10 Hz).
- Every long-running request has a request ID and cancellation token.
- Shutdown order: stop UI subscriptions, signal actors, cancel transfers/requests, flush store, drop client, release session lock.
- Do not hold a mutex across `.await`; prefer actor ownership or short-lived locks.

### 4.3 Core API Boundary

Define command/event contracts in `tgx-core::api` and use the same contract for the real runtime and fake test runtime.

Command groups:

- Account: `LoadAccounts`, `StartAccount`, `StopAccount`, `LogoutAccount`, `SetActiveAccount`, `Reconnect`.
- Auth: `RequestLoginCode`, `SubmitLoginCode`, `CheckPassword`, `SignUp`, `RequestQrLogin`, `CancelAuth`.
- Dialogs: `LoadDialogs`, `RefreshDialogs`, `LoadFolders`.
- History: `LoadHistory { peer, anchor, limit, direction }`, `LoadMessage`, `MarkRead`.
- Send: `SendText`, `SendMedia`, `SendAlbum`, `EditMessage`, `DeleteMessages`, `ForwardMessages`, `SendTyping`.
- Media: `DownloadMedia`, `CancelDownload`, `UploadFile`, `CancelUpload`.
- Search: `SearchLocal`, `SearchGlobal`, `SearchInChat`.
- Profile/settings: `LoadSelf`, `UpdateProfile`, `LoadSessions`, `TerminateSession`, `UpdateFolderFilter`.

Event groups:

- `AuthStateChanged`, `CodeSent`, `PasswordRequired`, `LoginCompleted`, `AuthFailed`.
- `ConnectionChanged`, `FloodWaitStarted`, `Reconnected`, `SessionRevoked`.
- `DialogsLoaded`, `FolderListLoaded`, `HistoryPageLoaded`, `HistoryGapDetected`.
- `MessageUpserted`, `MessageEdited`, `MessageDeleted`, `MessageSendAcked`, `MessageSendFailed`.
- `UnreadChanged`, `TypingChanged`, `PresenceChanged`, `ReadReceiptChanged`.
- `DownloadProgress`, `DownloadFinished`, `UploadProgress`, `UploadFinished`, `ThumbnailReady`.
- `SearchResults`, `SelfUpdated`, `SessionListUpdated`, `Error`.

Use `RequestId` correlation and idempotent entity keys. Events carry entity IDs and normalized data, not raw grammers structs, so UI and store code do not depend on protocol types.

### 4.4 iced State Model

Target the current stable `iced` release at kickoff (pin the exact version in `Cargo.lock`; verify the exact `application`, `Task`, `Subscription`, `Element`, `window`, `keyboard`, `image`, `svg`, and `time` APIs in TD-001/TD-012).

Root state:

```rust
struct App {
    accounts: AccountRegistry,
    active_account: Option<AccountId>,
    screen: Screen,
    overlays: Vec<OverlayState>,
    toasts: Vec<ToastState>,
    theme: ThemeState,
    i18n: I18nState,
    window: WindowState,
    connection: ConnectionBanner,
    pending_tasks: TaskTracker, // IDs/cancellation only; not UI data
}

enum Screen {
    Boot,
    Intro(IntroState),
    Main(MainState),
    Locked(LockState),
}
```

`IntroState`:

```rust
struct IntroState {
    step: IntroStep,
    attempt_id: Option<AuthAttemptId>,
    country: CountryCode,
    phone: String,
    code: String,
    password: String,       // cleared immediately after submit
    first_name: String,
    last_name: String,
    error: Option<UserFacingError>,
    busy: bool,
    flood_wait_until: Option<Instant>,
}

enum IntroStep { Start, Phone, Code, Password, Signup, Email, Qr, Done }
```

`MainState`:

```rust
struct MainState {
    folder_id: Option<FolderId>,
    chat_list: ChatListState,
    active_chat: Option<ChatViewState>,
    info_panel: Option<InfoPanelState>,
    search: SearchState,
    settings: SettingsState,
    layout: LayoutMode,
}
```

`ChatViewState`:

```rust
struct ChatViewState {
    peer_id: PeerId,
    messages: MessageWindow,
    history: HistoryWindow,
    scroll: ScrollState,
    selection: SelectionState,
    composer: ComposerState,
    reply_to: Option<MessageId>,
    editing: Option<MessageId>,
    loading_older: bool,
    loading_newer: bool,
}
```

Rules:

- `view` is pure and does not perform I/O or mutate model state.
- `update` handles messages, updates state, and returns `Task<Message>` for effects.
- Message lists store IDs plus a bounded entity cache; do not clone every message body into every view state.
- Keep overlay/modal state in one `OverlayStack`; do not model modals as independent windows.
- UI state holds no protocol tokens or long-lived passwords.
- Add reducer unit tests for every screen transition and every error path.

### 4.5 Data Model and Sync Rules

Core entity IDs:

- `AccountId`, `PeerId`, `MessageId`, `FolderId`, `MediaId`, `RequestId`, `LocalMessageId`.

Entities:

- `Peer`: id, kind (user/group/channel), access context, names, username(s), phone when visible, avatar reference, status.
- `Dialog`: peer id, folder id, pinned, unread count, read inbox/outbox max IDs, last message id/date, mute/notification flags, sort key.
- `Message`: id, peer id, sender id, date, edit date, text + entities, media metadata, reply-to id, grouped id, forwarded header, outbound flag, service payload, send state.
- `Draft`: peer id, reply-to, text, entities, updated timestamp.
- `Media`: media id, kind, mime type, size, file name, dimensions/duration, thumbnail refs, download state.
- `Folder`: id, title, emoticon, order, include/exclude rules summary.
- `ConnectionState`: Offline, Connecting, Connected, Reconnecting, FloodWait { until }.

Sync rules:

- Local-first read path: UI reads cached dialogs/history immediately; runtime refresh happens in background and emits events that update the model.
- Write path: create a local pending message with `LocalMessageId`; persist pending state; send; on ack replace with server message id and persist; on failure keep retryable state with error.
- Upserts are idempotent by `(account_id, peer_id, message_id)`; edits/deletes update existing entities in place.
- Updates may arrive out of order or with gaps. Track session sync/update sequence where available; on gap, request missing history and reconcile; never assume stream order is complete.
- Pagination windows are explicit (`oldest_loaded`, `newest_loaded`, `has_more_older`, `has_more_newer`); dedupe by message id.
- Unread/read updates are debounced when marking visible messages read; do not spam `markRead` on every scroll tick.
- Drafts persist on edit with debounce and on chat switch; never lose composer text on navigation or shutdown.
- All store mutations and model events are account-scoped; account switch must not reuse another account's cache or handles.

### 4.6 Persistence Design

Use SQLite through `rusqlite` with `bundled` and WAL, owned by a single writer actor. This keeps migrations and local queries simple and avoids async pool contention for desktop workloads.

Paths:

| Data | Linux | macOS | Windows |
|---|---|---|---|
| Config | `$XDG_CONFIG_HOME/tgx/config.toml` or `~/.config/tgx/config.toml` | `~/Library/Application Support/tgx/config.toml` | `%APPDATA%\tgx\config.toml` |
| Primary session | `$XDG_CONFIG_HOME/tgx/session` | `~/Library/Application Support/tgx/session` | `%APPDATA%\tgx\session` |
| Added account sessions | `$XDG_CONFIG_HOME/tgx/accounts/<id>/session` | `~/Library/Application Support/tgx/accounts/<id>/session` | `%APPDATA%\tgx\accounts\<id>\session` |
| Cache DB | `$XDG_DATA_HOME/tgx-desktop/accounts/<id>/cache.db` | `~/Library/Application Support/tgx-desktop/accounts/<id>/cache.db` | `%LOCALAPPDATA%\tgx-desktop\accounts\<id>\cache.db` |
| Media cache | `$XDG_CACHE_HOME/tgx-desktop/accounts/<id>/media` | `~/Library/Caches/tgx-desktop/accounts/<id>/media` | `%LOCALAPPDATA%\tgx-desktop\cache\accounts\<id>\media` |
| Default download dir | `~/Downloads/tgx` | `~/Downloads/tgx` | `%USERPROFILE%\Downloads\tgx` |

Compatibility:

- Keep `config.toml` schema compatible with `tgx` (`telegram_api_id`, `telegram_api_hash`). The desktop first-run screen writes the same file; CLI and desktop can share credentials.
- Keep the primary session path compatible with the CLI. A session lock prevents CLI and desktop from using the same session concurrently; show a clear error instead of corrupting state.
- Added accounts use per-account directories. Never store all account sessions in one shared SQLite file unless grammers explicitly supports it.
- Directory permissions: `0700` for data/config/cache directories; `0600` for config, session, and DB files where the platform supports POSIX modes.

Schema (initial):

- `schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)`
- `accounts(id TEXT PRIMARY KEY, user_id INTEGER, display_name TEXT, session_path TEXT NOT NULL, sort_order INTEGER, created_at TEXT, last_used_at TEXT)`
- `peers(account_id TEXT, peer_id INTEGER, kind TEXT, username TEXT, first_name TEXT, last_name TEXT, phone TEXT, avatar_ref TEXT, status_json TEXT, updated_at TEXT, PRIMARY KEY(account_id, peer_id))`
- `dialogs(account_id TEXT, peer_id INTEGER, folder_id INTEGER, pinned INTEGER, unread_count INTEGER, read_inbox_max_id INTEGER, read_outbox_max_id INTEGER, last_message_id INTEGER, last_message_date INTEGER, mute_until INTEGER, sort_key TEXT, updated_at TEXT, PRIMARY KEY(account_id, peer_id))`
- `messages(account_id TEXT, peer_id INTEGER, message_id INTEGER, sender_id INTEGER, date INTEGER, edit_date INTEGER, text TEXT, entities_json TEXT, media_json TEXT, reply_to_msg_id INTEGER, grouped_id INTEGER, outbound INTEGER, service_json TEXT, send_state TEXT, local_id TEXT, updated_at TEXT, PRIMARY KEY(account_id, peer_id, message_id))`
- `messages_fts` FTS5 virtual table over message text (optional if SQLite build supports it; otherwise use indexed `LIKE` fallback with documented limits).
- `folders(account_id TEXT, folder_id INTEGER, title TEXT, emoticon TEXT, sort_order INTEGER, rules_json TEXT, PRIMARY KEY(account_id, folder_id))`
- `drafts(account_id TEXT, peer_id INTEGER, reply_to_msg_id INTEGER, text TEXT, entities_json TEXT, updated_at TEXT, PRIMARY KEY(account_id, peer_id))`
- `settings(account_id TEXT, key TEXT, value_json TEXT, PRIMARY KEY(account_id, key))`
- `sync_state(account_id TEXT, key TEXT, value_json TEXT, PRIMARY KEY(account_id, key))`
- `downloads(id TEXT PRIMARY KEY, account_id TEXT, peer_id INTEGER, message_id INTEGER, media_id TEXT, path TEXT, state TEXT, bytes_done INTEGER, bytes_total INTEGER, updated_at TEXT)`
- `media_cache(cache_key TEXT PRIMARY KEY, path TEXT, size_bytes INTEGER, mime_type TEXT, created_at TEXT, last_used_at TEXT)`

Rules:

- Migrations are append-only and tested from every prior schema version.
- Batch writes in transactions; never write on every update event if a debounce/batch is possible.
- Settings files use atomic temp-file + rename writes and versioned defaults for forward compatibility.
- Retention: message cache bounded by configurable age/count policy; media cache bounded by size; stale `.part` and orphaned thumbnails cleaned on startup.
- Provide "Clear cache" and "Log out and delete local data" actions with explicit confirmation.
- Do not claim session DB encryption unless implemented. The grammers session DB is protected by file permissions and OS disk encryption; app-owned cache/settings encryption is handled by the passcode feature (Section 4.11).

### 4.7 Authentication Flow Implementation

State machine:

| Step | User action | Runtime call | Success transition | Failure handling |
|---|---|---|---|---|
| Boot | none | load config, open account registry | `Start` if no account; `Main` if authorized session exists | Show setup/config error with retry |
| Start | choose phone or QR | none | `Phone` or `Qr` | Back to start |
| Phone | submit phone | `request_login_code` | `Code` (or `Email` if required) | Invalid/banned/flood mapped inline; stay on phone |
| Code | submit code | `sign_in` | `Password` if 2FA; `Signup` if registration required; `Done` if authorized | Invalid/expired code inline; back to phone on expired/banned |
| Password | submit 2FA password | `check_password` | `Done` | Wrong password inline; SRP retry; flood countdown |
| Signup | submit names/terms | raw TL `auth.signUp` adapter | `Done` | Validation/flood/back to code as appropriate |
| Email | submit email/code if required | raw TL adapter if supported | `Done` | Explicitly defer if adapter unavailable |
| Qr | scan/approve on phone | raw TL QR token adapter | `Done` | Timeout/refresh/fallback to phone |
| Done | none | save session, load self, create store, emit `LoginCompleted` | `Main` | Session init error screen with retry/logout |

Implementation details:

- `grammers-client 0.9` high-level APIs cover `request_login_code`, `sign_in`, `check_password`, `is_authorized`, `get_me`, `iter_dialogs`, `iter_messages`, `send_message`, `edit_message`, `delete_messages`, `send_album`, `download_media`, `upload_file`, and `stream_updates`.
- Signup, QR token flow, email setup, folder editing, global search, mark-read variants, profile updates, and some admin/privacy calls are not high-level in grammers 0.9. Implement them behind `tgx-core::api::raw_tl` using `Client::invoke` and `grammers_client::tl`, or contribute upstream. Do not scatter raw TL calls in views or runtime handlers.
- Before Phase 2, spike each raw TL flow against a test account. If a flow cannot be made reliable in the phase budget, keep the UI explicit (for example, "New accounts require the official client") and keep the corresponding issue open rather than shipping a broken button.
- Existing local account detection: if the entered phone matches an authorized local account, switch to it instead of requesting a code.
- Cancel/back: cancel the in-flight request, clear ephemeral token state, and reset the step. Double-submit is blocked by `busy` + `attempt_id`.
- Flood waits: display a countdown from server-provided seconds; disable submit; never retry before the wait expires.
- Auth errors: map to stable `AuthError` variants with user-facing Fluent keys; preserve raw server code only in redacted diagnostics.
- Session revoked/expired: transition to an auth-required screen with explanation; never silently delete local data.

### 4.8 UI/UX Specification

#### Window and Layout

- Wide (`>= 1100px`): folder rail (optional) + chat list + chat pane + optional info panel.
- Medium (`760..1099px`): chat list + chat pane; folder rail becomes a compact top selector; info panel overlays.
- Narrow (`< 760px`): one pane at a time with a back stack: chat list -> chat -> info/settings.
- Window title shows app name and active account/chat; unread count may appear in title where supported.
- Persist window size, position, maximized state, active account, active chat, and folder. Clamp restored bounds to available displays.

#### Screen Inventory

- `BootView`: splash, loading accounts, recoverable startup error.
- `ConfigSetupView`: API ID/hash form when config missing; link to `my.telegram.org/apps`; validation; save.
- `IntroView`: start, phone, code, password, signup, email (if supported), QR (if supported), back/next, error, flood countdown, terms.
- `MainView`: chat list, active chat, info/settings pane, connection banner, overlays, toasts.
- `ChatListView`: folder tabs, search field, virtualized rows, empty/loading/error states.
- `ChatView`: header (avatar/name/status/mute/search/menu), message list, unread divider, jump-to-bottom, composer.
- `ComposerView`: text area, reply/edit banner, attachment button, emoji button, send button, upload queue, drag/drop highlight.
- `SettingsView`: searchable sections: Account, Appearance, Notifications, Privacy & Security, Data & Storage, Language, Network (if supported), About.
- `OverlayStack`: confirm dialogs, image viewer, file picker bridge, account switcher, profile editor, error details.

#### Interaction and Keyboard

- `Enter` sends by default; `Ctrl/Cmd+Enter` inserts newline; setting toggles behavior.
- `Esc` closes top overlay, cancels reply/edit, or exits selection mode; never closes app unexpectedly.
- `Ctrl/Cmd+K` focuses chat search; `Ctrl/Cmd+,` opens settings; `Ctrl/Cmd+Tab` cycles chats (optional).
- `Up` in empty composer edits the last outgoing message (post-MVP if complex).
- `Ctrl/Cmd+C` copies selected text; message selection mode copies multiple messages.
- `Ctrl/Cmd+V` pastes text/files; drag-and-drop highlights chat pane and attaches files.
- Tab order and focus rings must work on auth, settings, chat list, composer, and overlays. Do not trap focus.
- IME composition must not trigger send; handle `IME`/text-input events correctly.
- Reduced-motion mode disables non-essential animations.

#### Visual System

- Define tokens in `theme.rs`: palette, spacing scale (4/8/12/16/24), radii, typography, control heights, bubble colors, status colors, and icon sizes.
- Light/dark/system themes; optional accent color; chat wallpaper background; persisted in settings.
- No hardcoded dimensions in view code where a token exists; this is the iced equivalent of tdesktop's style-token rule.
- Avatars: cached image or initials fallback with deterministic color from peer id.
- Icons: embedded SVG icon set with clear license; no network-fetched UI assets.
- Text: body/UI/mono scales; message rich-text spans for bold/italic/underline/strike/code/pre/links/mentions; copy preserves text.
- Loading states: skeleton rows for chat list, message placeholders, thumbnail shimmer only when reduced motion is off.
- Error states: inline field errors, banner for connection, toast for transient failures, modal for destructive/blocking errors.

#### Localization

- Use Fluent (`.ftl`) with `unic-langid`; English fallback.
- All user-facing strings go through keys; no concatenated sentences; use plural/select expressions.
- Language switch is live and persists per app; account-specific language can be added later.
- RTL layout support: mirror row direction, alignment, and icons where needed; test with a pseudo-RTL locale.
- Keep server error codes separate from translated messages; map codes to keys with fallback to a generic error + expandable details.

### 4.9 Media Pipeline

- Thumbnail sizes: small (chat list avatar), medium (message preview), large (viewer placeholder); cache keys include account, media id, size, and version.
- Decode off UI thread in `tgx-media` with `image` limits (max dimensions/pixels) to prevent decompression bombs.
- Chat list/message views request thumbnails through `MediaHandle`; views show placeholder until `ThumbnailReady`.
- Photo viewer: fit/zoom/pan, next/previous within message media group, download/save, copy image, close on `Esc`.
- Document download: reuse `tgx` collision policy, `.part` resume, size verification, content hashing, and path sanitization; expose progress/cancel/retry through events.
- Upload: native file picker and drag/drop; upload queue; progress; cancel; album grouping; optimistic pending media bubble; retry on transient failure.
- File access: never execute downloaded files; "Open" delegates to OS only after explicit user action; show file type/size before opening.
- Cache accounting: LRU eviction by size and age; clear-cache action; orphan cleanup; disk-full errors surfaced with actionable message.
- MVP excludes audio/video playback and streaming; media metadata and thumbnails for those types may still show with a download action.

### 4.10 Error Handling, Retry, and Connectivity

Typed errors:

- `AuthError`: invalid phone/code/password, flood wait, signup required, email required, session revoked.
- `NetworkError`: timeout, disconnected, temporary RPC failure, reconnect exhausted.
- `PermissionError`: forbidden, not a member, chat restricted, message delete forbidden.
- `NotFoundError`: peer/message/file reference missing or expired.
- `StorageError`: DB corruption, disk full, permission denied, migration failure.
- `MediaError`: unsupported codec/type, decode limit, size mismatch, transfer cancelled.
- `InternalError`: invariant violation; report with redacted diagnostic ID.

Retry policy:

- Retry only transient errors (network disconnect, timeout, temporary RPC failure, retryable file reference expiry).
- Honor `FLOOD_WAIT_x` exactly; never retry early; show countdown.
- Exponential backoff with jitter for transient failures; bounded attempts; user-visible retry action when exhausted.
- Do not retry auth, permission, validation, or not-found errors automatically.
- Cancel in-flight retries when user cancels, logs out, or switches account.
- Reconnect: detect stream/socket loss, transition to `Reconnecting`, reconnect with backoff, refresh dialogs and active history, reconcile pending sends.
- Offline: show banner; allow reading cached data and composing drafts; queue sends only with explicit pending/failed UI and retry on reconnect.
- After `SESSION_REVOKED` or `AUTH_KEY_UNREGISTERED`, clear stale secondary DC auth keys (reuse `tgx::auth` helper) and require re-login; do not loop reconnect.

Logging:

- `tracing` with structured spans: account id, request id, operation, duration, outcome.
- Redact or omit API hash, phone, login code, password, session keys, message text, file contents, and full URLs with tokens.
- Optional file log with rotation; log path visible in About; no remote telemetry by default.

### 4.11 Security and Privacy

Threat model: protect against casual local inspection, accidental log leakage, malicious message content, path traversal, and unsafe auto-open/auto-execute. This is not a defense against a compromised OS or memory-reading attacker.

Controls:

- Credentials: read from environment/config, never hardcode; config file `0600`; never display API hash after entry.
- Session: reuse grammers `SqliteSession`; enforce one process per session via existing lock; stale-lock recovery only with explicit user action; `0600` permissions.
- Passcode lock (beta gate): optional app lock on startup/idle/minimize; use Argon2id key derivation and an AEAD from a vetted crate (for example `argon2` + `chacha20poly1305`), or OS keyring where available. Encrypt app-owned cache/settings; do not invent crypto. Document that grammers session DB protection relies on OS permissions/disk encryption unless separately encrypted.
- Untrusted content: sanitize filenames and output paths (reuse `tgx` sanitization); reject traversal and Windows reserved names; cap file sizes and image dimensions; render message text/entities without executing markup; validate link schemes/hosts before routing; open external URLs only after scheme validation.
- Media: never auto-execute downloaded files; no auto-open on completion; decode with limits; isolate decode failures.
- Network: rely on grammers TLS/MTProto; set request timeouts; validate file references; rate-limit and honor flood waits; do not disable certificate checks.
- Dependencies: `cargo audit`/`cargo deny` in CI; license review; pin lockfile; avoid unmaintained crates.
- Updates (if added later): HTTPS + signed manifest + hash verification before install; no unsigned auto-update; fail closed.
- Privacy: no telemetry by default; notification preview setting; lock screen hides content; logout can optionally clear local cache; document what is stored locally.
- Tests: redaction tests, path traversal tests, filename collision tests, malformed media/entity tests, session lock tests, permission tests.

### 4.12 Performance and Reliability

Budgets:

- First cached paint: under 2s; no network wait blocking main UI.
- Chat list: virtualized rows; update only affected rows; avoid sorting whole list on every event.
- Message list: visible window + overscan; estimated/fixed row heights initially; preserve scroll anchor when prepending older messages; target 60fps scroll.
- Store: batch writes; indexes for dialog ordering, unread, message pagination, FTS; no synchronous disk I/O on UI thread.
- Media: bounded memory cache (for example 128 MiB configurable) and disk cache (for example 2 GiB configurable); thumbnails decoded off thread; progress coalesced.
- Network: bounded channels; cancel stale history/search requests when switching chat or typing a new query.
- Reliability: atomic settings writes; SQLite WAL + migrations; graceful shutdown flush; stale `.part` cleanup; recovery from corrupted cache by rebuilding from server without deleting session.
- Benchmark fixtures: 10k dialogs, 100k messages, large album, 100 MB download; measure startup, scroll, memory, DB queries.

### 4.13 Testing and Verification Strategy

Test pyramid:

- Unit tests:
  - Auth state machine transitions, error mapping, cancellation, flood wait.
  - Store migrations, CRUD, indexes, dedupe, FTS fallback, permission helpers.
  - Model reducers: dialog ordering, unread counts, message upsert/edit/delete, send-state reconciliation.
  - Virtual list range/anchor math; path sanitization; filename collision; formatting/i18n.
  - Runtime command/event correlation and reconnect logic with fake transport.
- Integration tests:
  - Fake `TelegramRuntime` implementing the same command/event contract with scripted auth/update scripts.
  - Store actor roundtrip with `tempfile::TempDir`; migration from prior schema.
  - Media download resume/cancel/error using synthetic chunks in temp dirs; no real network.
  - End-to-end headless `App` update loop: login -> chat list -> open chat -> send -> receive -> edit/delete -> restart from cache.
- UI tests:
  - View functions do not panic for every `Screen`/`Overlay` state.
  - View-model snapshot/golden tests for key states if an iced test harness is practical; otherwise snapshot pure view-model data.
  - Keyboard/focus behavior tests where the widget model permits; manual checklist for platform-specific behavior.
- Manual/platform matrix:
  - Linux X11 and Wayland; macOS; Windows.
  - High-DPI scaling, dark/light/system theme, IME composition, clipboard text/files, drag-and-drop, native file dialog, notifications, tray, URL scheme, session lock, offline/reconnect.
- Live smoke tests:
  - Opt-in manual script with a test account; never run in default CI; no credentials in repo.
- Commands:
  - `cargo fmt --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --quiet --workspace`
  - `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace`
  - `cargo audit` / `cargo deny check` when configured.
- Flake prevention:
  - Use `tempfile` or unique pid+counter temp paths; no fixed sleeps; bounded wait helpers; cancel/await background tasks; RAII cleanup; avoid shared process globals; use paused Tokio time for timer tests where applicable.

### 4.14 Packaging and Distribution

- Crate/binary name: package `tgx-desktop`, binary `tgx-desktop`.
- Versioning: start `0.1.0`; show version/commit in About; changelog.
- Linux: tar/AppImage or distro package; `.desktop` entry; icon; `MimeType=x-scheme-handler/tg;` only if URL scheme registration is implemented.
- macOS: `.app` bundle, `Info.plist` with URL scheme, icon, signing/notarization in release pipeline.
- Windows: installer or portable zip, icon, URL scheme registry entries, code signing in release pipeline.
- CI: matrix build/check/test on Linux/macOS/Windows; separate release artifacts job; cache cargo; no live Telegram credentials.
- Distribution docs: config/cache/session paths, migration from CLI, backup/clear instructions, security notes, known limitations.
- Auto-update is not in MVP; if added, use signed manifests/hash verification and a separate security review.

### 4.15 Delivery Plan

Estimates are rough engineer-weeks for 1-2 engineers; use them for sequencing, not commitments.

| Phase | Estimate | Scope | Exit criteria |
|---|---:|---|---|
| 0. Discovery and spikes | 1-2 w | Pin iced, capability matrix, auth/update/virtual-list/platform spikes, ADRs, fake runtime contract | Spikes recorded; decisions accepted; app shell builds |
| 1. Workspace and shared core | 2-3 w | Workspace, `tgx-core` extraction, errors/retry/pacing, resilient client lifecycle, CLI regression | CLI tests pass; core tests pass; no duplicate auth/config logic |
| 2. Store and persistence | 2 w | SQLite actor, migrations, schema, account registry, session compatibility, cache maintenance | Store roundtrip/migration tests pass; offline cache works |
| 3. Runtime and Telegram service | 2-3 w | Command/event actor, updates, dialogs, history, send/edit/delete, reconnect, auth commands, raw TL adapter | Fake-runtime tests pass; live manual smoke works |
| 4. Boot and auth UI | 2 w | Config setup, intro steps, errors/flood, finish, session persistence | Empty profile signs in and reopens directly to Main; auth UI tests pass |
| 5. Main shell and chat list | 2 w | Responsive layout, navigation, overlays, connection banner, folders read-only, chat list, local chat search | Cached chat list navigable offline; layout tests pass |
| 6. Message history | 2-3 w | Virtualized history, rich text, media placeholders, replies/albums, pagination, selection/copy, message actions | 10k-message scroll test passes; history state tests pass |
| 7. Composer and sending | 2 w | Composer, drafts, optimistic send, retry, attachments, upload progress, reply/edit | Send/receive/edit/delete and restart draft test pass |
| 8. Media | 2-3 w | Thumbnails, photo viewer, document download/save/resume, upload, cache eviction | Media transfer tests and manual checks pass |
| 9. Settings, i18n, notifications, links | 2-3 w | Settings sections, themes, language, profile basics, notifications, deep links, file dialogs | Daily-use beta flow complete; platform checks pass |
| 10. Search, multi-account, hardening | 2-3 w | FTS search, multi-account, passcode/lock, security audit, accessibility, performance | Security checklist and performance budgets pass |
| 11. Packaging and release | 1-2 w | Cross-platform bundles, CI, docs, release checklist | Release candidate artifacts produced and verified |

MVP gate: end of Phase 8 plus the required parts of Phase 9 (theme, basic settings, notifications). Beta gate: end of Phase 10. 1.0 gate: end of Phase 11.

Dependency chain:

```text
Phase 0 -> Phase 1 -> Phase 2 -> Phase 3 -> Phase 4 -> Phase 5 -> Phase 6 -> Phase 7 -> Phase 8
                                                        \-> Phase 9 (can start after Phase 5)
Phase 9 -> Phase 10 -> Phase 11
```

### 4.16 Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| grammers 0.9 lacks high-level signup/QR/search/folders/profile APIs | Auth/feature gaps | Phase 0 capability matrix; raw TL adapter behind core; spike early; explicit UI if deferred |
| iced API changes between versions | Rework | Pin exact version; isolate widgets/views; upgrade checklist; avoid private APIs |
| Virtualized message list/scroll anchoring is hard | Jank/bugs | Dedicated `VirtualList` widget with unit-tested range math; start with fixed/estimated heights; 10k-message benchmark |
| Update stream ordering/gaps | Wrong history/unread | Idempotent upserts, sync cursor/gap detection, history reconciliation on reconnect |
| SQLite contention or corruption | Data loss/slowness | Single writer actor, WAL, migrations, atomic settings writes, rebuildable cache, corruption recovery |
| Media memory/CPU spikes | UI freezes/OOM | Decode off thread, image limits, bounded caches, streaming chunks, progress coalescing |
| Scope creep (calls/stories/bots/wallet) | Delays MVP | Explicit non-goals; issue backlog separates deferred items; gate reviews |
| Platform differences (IME, notifications, tray, URL schemes) | Broken UX | Early platform spikes; feature flags/fallbacks; manual matrix per release |
| Secret leakage in logs | Security incident | Redaction tests, no message content logging, audit before beta |
| Passcode/encryption complexity | Data loss/security bugs | ADR, vetted crates, encrypt only app-owned data, clear threat model, test recovery |
| Flaky tests | Slow CI | Per-test temp state, no sleeps, cancellation/await, paused time, no network in CI |

### 4.17 Open Decisions (ADRs Required)

1. Exact pinned `iced` version and feature set.
2. Whether account signup and QR login are MVP or explicitly deferred after protocol spike.
3. Raw TL adapter scope and ownership: in-house `tgx-core` vs upstream grammers contribution.
4. Workspace extraction sequencing and CLI compatibility surface.
5. SQLite crate/version and FTS5 availability strategy.
6. Passcode lock design: Argon2id + AEAD vs OS keyring; scope of encrypted data.
7. Local cache retention defaults and user-configurable limits.
8. Notification implementation and tray scope per OS.
9. URL scheme registration and single-instance behavior.
10. Release packaging formats and signing/notarization ownership.
11. Proxy support timing (grammers capability must be verified).
12. Auto-update policy (deferred or signed manifest design).

### 4.18 Definition of Done

MVP/beta release is done when:

- [ ] Fresh profile can configure API credentials, sign in, and reopen directly into cached chats.
- [ ] Login errors, 2FA, flood waits, cancellation, and session revocation have clear UI and tests.
- [ ] Chat list, folders (read-only), unread state, chat history, pagination, and local search work from cache and live updates.
- [ ] Text send, edit, delete, reply, drafts, optimistic state, retry, and failure recovery work.
- [ ] Photo thumbnails/viewer and document download/save/resume plus upload work with progress/cancel.
- [ ] Theme, language, settings, notifications, deep links, clipboard, drag/drop, and native file dialogs work on Linux/macOS/Windows.
- [ ] Multi-account isolation works; logout/cache-clear behavior is explicit and tested.
- [ ] Security checklist passes: permissions, redaction, untrusted input, dependency audit, passcode plan implemented or documented limitation.
- [ ] Performance budgets pass on fixtures; no UI-thread blocking.
- [ ] `cargo fmt --check`, clippy, `cargo test --quiet --workspace`, and rustdoc check pass.
- [ ] Packaging artifacts, docs, known limitations, and release checklist are complete.

### 4.19 References

Local reference paths (inside `examples/tdesktop` checkout, ignored by git):

- `Telegram/SourceFiles/AGENTS.md` — source atlas and area ownership.
- `Telegram/SourceFiles/core/launcher.cpp`, `core/application.cpp` — process startup and app initialization.
- `Telegram/SourceFiles/main/main_domain.cpp`, `main/main_account.cpp`, `main/main_session.cpp` — domain/account/session ownership.
- `Telegram/SourceFiles/intro/intro_widget.cpp`, `intro_phone.cpp`, `intro_code.cpp`, `intro_password_check.cpp`, `intro_signup.cpp`, `intro_email.cpp`, `intro_qr.cpp`, `intro_start.cpp` — onboarding flow.
- `Telegram/SourceFiles/window/window_controller.cpp`, `window/main_window.cpp`, `window/window_session_controller.cpp`, `window/window_columns.cpp` — window/navigation flow.
- `Telegram/SourceFiles/mainwidget.cpp`, `dialogs/`, `history/`, `chat_helpers/` — chat list, history, composer.
- `Telegram/SourceFiles/data/data_session.h`, `data/data_changes.h`, `api/api_updates.h`, `apiwrap.cpp`, `storage/` — data/update/storage/media architecture.
- `Telegram/SourceFiles/settings/`, `window/themes/`, `window/notifications_manager.cpp`, `core/links/` — settings, themes, notifications, deep links.

Existing `tgx` code to reuse/extract:

- `crates/tgx-cli/src/auth.rs` — client construction, session lock, login, 2FA, stale DC key repair.
- `crates/tgx-cli/src/config.rs`, `crates/tgx-cli/src/session.rs` — config and default paths.
- `crates/tgx-cli/src/link.rs` — `t.me` link parsing.
- `crates/tgx-cli/src/download/` — retry/pacing, peer/message resolution, media transfer, collision/resume/path handling, manifests.
- `crates/tgx-cli/src/output.rs` — JSON/event patterns that may inform structured runtime events (do not depend on CLI output types from desktop UI).

External references:

- Telegram API/MTProto: <https://core.telegram.org/mtproto>
- grammers docs: <https://docs.rs/grammers-client/0.9.0/grammers_client/>
- iced docs: <https://docs.rs/iced/latest/iced/>
- iced examples: <https://github.com/iced-rs/iced/tree/master/examples>
