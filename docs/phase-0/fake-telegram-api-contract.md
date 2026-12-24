# Phase 0 — Fake `TelegramApi` Contract

- **Phase:** 0 (TD-011)
- **Purpose:** lock the command/event boundary used by the real
  `TelegramRuntime` and the deterministic fake runtime before any UI code
  depends on it.

## Contract shape

`tgx-core::api` owns a transport-agnostic trait and typed enums; neither the
trait nor the events expose grammers structs.

```rust
pub trait TelegramApi: Send {
    fn execute(&mut self, request_id: RequestId, command: Command) -> Result<(), ApiError>;
    fn poll_events(&mut self, max: usize) -> Vec<Event>;
}
```

Real runtime:

- receives `Command` over a bounded `mpsc` channel;
- emits `Event` over a bounded channel/broadcast;
- correlates responses with `RequestId`;
- keeps protocol tokens inside the actor.

Fake runtime:

- accepts the same `Command` values;
- returns scripted `Event` sequences keyed by command and request ID;
- can delay, drop, duplicate, or reorder events deliberately;
- can simulate disconnect/reconnect, flood wait, auth failure, and session
  revoked without network or credentials.

## Commands (MVP)

| Group | Commands |
|---|---|
| Account | `LoadAccounts`, `StartAccount`, `StopAccount`, `LogoutAccount`, `SetActiveAccount`, `Reconnect` |
| Auth | `RequestLoginCode`, `SubmitLoginCode`, `CheckPassword`, `CancelAuth`, `SignUp`, `RequestQrLogin` |
| Dialogs | `LoadDialogs`, `RefreshDialogs`, `LoadFolders` |
| History | `LoadHistory { peer, anchor, limit, direction }`, `LoadMessage`, `MarkRead` |
| Send | `SendText`, `SendMedia`, `SendAlbum`, `EditMessage`, `DeleteMessages`, `ForwardMessages`, `SendTyping` |
| Media | `DownloadMedia`, `CancelDownload`, `UploadFile`, `CancelUpload` |
| Search | `SearchLocal`, `SearchGlobal`, `SearchInChat` |
| Profile/settings | `LoadSelf`, `UpdateProfile`, `LoadSessions`, `TerminateSession`, `UpdateFolderFilter` |

Commands that are deferred in MVP (`SignUp`, `RequestQrLogin`,
`UpdateFolderFilter`) remain in the contract but must be rejected by the real
runtime with an explicit `Unsupported` error and must never be reachable from
a visible MVP button.

## Events (MVP)

| Group | Events |
|---|---|
| Auth | `AuthStateChanged`, `CodeSent`, `PasswordRequired`, `LoginCompleted`, `AuthFailed` |
| Connection | `ConnectionChanged`, `FloodWaitStarted`, `Reconnected`, `SessionRevoked` |
| Dialogs | `DialogsLoaded`, `FolderListLoaded`, `HistoryPageLoaded`, `HistoryGapDetected` |
| Messages | `MessageUpserted`, `MessageEdited`, `MessageDeleted`, `MessageSendAcked`, `MessageSendFailed` |
| Presence/read | `UnreadChanged`, `TypingChanged`, `PresenceChanged`, `ReadReceiptChanged` |
| Media | `DownloadProgress`, `DownloadFinished`, `UploadProgress`, `UploadFinished`, `ThumbnailReady` |
| Other | `SearchResults`, `SelfUpdated`, `SessionListUpdated`, `Error` |

## Contract rules

- Every command carries or is paired with a unique `RequestId`; terminal
  events carry the same ID.
- Entity events carry stable IDs and normalized data only. No raw
  `grammers_client` or `grammers_tl_types` values cross the boundary.
- Upserts are idempotent by `(account_id, entity_kind, id)`; replaying an event
  or reconnecting must not duplicate entities.
- Event order across different requests is not guaranteed. Consumers must not
  assume request completion order equals event arrival order.
- Progress events are coalescible; terminal events are never dropped silently.
- A cancelled request ends with a cancelled/error event carrying the same
  `RequestId`, or no terminal event if the consumer already discarded the ID;
  the fake must make this deterministic.
- Errors are typed (`AuthError`, `NetworkError`, `PermissionError`,
  `NotFoundError`, `StorageError`, `MediaError`, `InternalError`) with
  user-facing translation keys kept outside core.

## Deterministic fake behavior

`crates/tgx-cli/tests/phase0_fake_api.rs` provides the executable Phase 0 stub:

- `ScriptedFake` implements `TelegramApi` with a queue of scripted event
  batches per command;
- tests prove:
  1. command -> request ID -> event correlation;
  2. delayed/reordered event delivery preserves correlation;
  3. duplicate terminal events are ignored by idempotent consumers;
  4. unsupported/deferred commands fail with explicit `Unsupported`;
  5. disconnect/reconnect emits `ConnectionChanged(Reconnecting)` then
     `Reconnected` and does not drop recorded commands.

The fake is intentionally tiny; Phase 1/3 moves the contract into
`tgx-core::api` and replaces this stub with actor-level tests while preserving
the same invariants.
