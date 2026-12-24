# Phase 0 — `stream_updates` Normalization and Reconnect Spike

- **Phase:** 0 (TD-004)
- **Executable spike:** `crates/tgx-cli/tests/phase0_update_spike.rs`
- **Status:** scripted normalization/idempotency test implemented and passing;
  live update stream not run (offline host).

## Normalized event model

The spike defines a minimal normalized event set in front of the UI/store:

```text
MessageUpsert { peer_id, message_id, date, text }
MessageDeleted { peer_id, message_id }
ReadInbox { peer_id, max_message_id }
Connection { state }
```

`Model::apply(event)` is deterministic and idempotent:

- upsert keyed by `(peer_id, message_id)`; equal-or-older duplicate is ignored;
  newer edit replaces fields; different peer never collides;
- delete is idempotent; deleting unknown ID is a no-op;
- read-inbox only advances `max_read_id`, never regresses;
- reconnect events change connection state without clearing entities.

The scripted test feeds duplicates, out-of-order edits, delete replay, and a
reconnect/replay sequence; final model state is asserted. This proves the
reducer shape before Phase 3 wires real grammers updates into it.

## grammers 0.9 behavior verified from source

`Client::stream_updates` (`grammers-client-0.9.0/src/client/updates.rs:298`)
documents that:

- updates are yielded in order;
- gaps are handled internally as long as update state exists;
- initial state needs peers, so the client should call `iter_dialogs` once
  after login before streaming;
- `UpdatesConfiguration` exposes `catch_up` controls;
- updates also include state/sequence information used by the client to
  reconcile gaps.

## Reconnect path

1. Stream ends or transport error: emit `Connection { Reconnecting }`, keep
   cached model and store intact.
2. Backoff with jitter, bounded attempts; honor any `FLOOD_WAIT_x`.
3. Reconnect `AppClient` while reusing the existing session lock (do not
   reacquire/delete the lock file).
4. After reconnect, refresh dialogs (`iter_dialogs`) and call
   `stream_updates` with catch-up enabled; refresh active history if a gap is
   detected.
5. Reconcile pending local sends only after authoritative messages arrive.
6. On `SESSION_REVOKED` / `AUTH_KEY_UNREGISTERED`, clear stale secondary DC
   keys via the existing auth helper and stop reconnect loops; require login
   without deleting local data.

## Follow-ups

- Phase 3 maps `grammers_client::update::Update` variants to normalized events
  and adds model/store integration tests.
- Live reconnect smoke with a test account remains part of the manual matrix.
