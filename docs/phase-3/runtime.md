# Phase 3 — Runtime and Telegram Service

`crates/tgx-runtime` implements the per-account runtime actor behind a
protocol-independent command/event boundary.

## Boundaries

- `tgx-core::api::Command` and `tgx-core::api::RuntimeEvent` (alias of `Event`)
  are the only command/event types crossing the runtime boundary.
- `RuntimeBackend` is the async transport seam. `GrammersBackend` is the live
  implementation; `FakeBackend` provides deterministic scripted responses and
  updates for tests.
- `RuntimeHandle` (also exported as `TelegramRuntime`) is the cloneable handle
  used by the UI/service layer. It allocates request ids, sends commands on a
  bounded channel (`COMMAND_CHANNEL_CAPACITY = 64`), receives events on a
  bounded channel (`EVENT_CHANNEL_CAPACITY = 256`), cancels requests, waits for
  barriers, and shuts down gracefully.

## Actor behaviour

- One actor owns one account's backend, update stream, auth state, normalized
  model state, pending sends/reads, cancellation tokens, and optional
  `StoreHandle`.
- Update ingestion is idempotent: duplicate upserts/deletes are dropped,
  reactions are accepted without mutating messages, and cursor gaps trigger a
  history reconciliation request that converges without duplicate messages.
- Dialog/history loads populate the store when configured and emit ordered
  events. History pages emit only newly changed messages.
- Sending text creates an optimistic pending message with a local id; success
  reconciles it to `Sent`, failure marks it `Failed`, and a later retry creates
  a fresh request.
- Mark-read and search commands are debounced and cancellable. A newer search
  for the same scope cancels the older task so stale results cannot overwrite
  newer ones.
- Reconnect uses bounded exponential backoff, flood waits gate commands until
  the deadline, and invalid-session errors emit `SessionRevoked` plus
  `AuthStateChanged(LoggedOut)` without deleting local data.
- Auth tokens stay inside the actor/backend. `CancelAuth` and terminal login
  outcomes clear them. Sign-up and QR login are explicitly deferred (see ADR
  0005) and return `Unsupported`.
- Account switching is isolated by `AccountManager`: each account has its own
  store actor, event channel, runtime handle, and session lock. The local
  account limit is enforced before adding a runtime.
- Structured `tracing` spans/events correlate `account` and `request_id` and
  never log phone numbers, login codes, passwords, or message text.

## Shutdown

`RuntimeHandle::shutdown` cancels in-flight request tokens, aborts and joins
background tasks, shuts down the store actor when present, drops the backend
(including the session lock), and closes the command/event channels. The
runtime shutdown test verifies that an in-flight debounced search is cancelled
and the store handle is closed.
