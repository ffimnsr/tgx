# ADR 0007: Persist and replay offline text sends

## Status

Accepted.

## Context

Phase 7 TD-192 requires optimistic sends with pending/sent/failed states,
retry, and failure deletion; TD-202 asks whether the offline send queue is
persisted/replayed or explicitly limited.

The store already owns durable SQLite persistence and the desktop shell owns a
single-writer store actor. Losing a composed text message on restart or
reconnect would violate the optimistic-send contract.

## Decision

- Text sends create an outbox row in store migration v3 (`outbox` table) before
  the runtime command is issued.
- The composer adds an optimistic local message (desktop local id) to history;
  runtime pending echoes, acks, and failures are reconciled by outbox local id
  and the runtime local id.
- On restart, `App::load_cached_chat_list` restores outbox rows and
  `App::select_chat` re-inserts optimistic messages for the selected peer.
- On reconnect, pending/failed entries are replayed with a fresh runtime
  attempt and incremented attempts count; failures can be retried or discarded
  explicitly.
- The runtime does not persist id-0 optimistic messages directly; the outbox is
  the durable record until the server ack persists the real message.

## Consequences

- Offline text sends survive app restart and reconnect without duplicating the
  optimistic bubble.
- Attachment sends are not persisted in the outbox in Phase 7; Phase 8's upload
  pipeline owns durable media transfers (TD-224).
