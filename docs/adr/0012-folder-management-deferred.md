# ADR 0012 — Folder Management Deferred

## Status

Accepted (Phase 10, TD-312).

## Context

Phase 5 shipped read-only folder tabs and active-folder filtering. TD-312 asks
for folder create/edit/delete/reorder if the raw TL adapter supports it,
otherwise an explicit deferral.

The `grammers` 0.9 high-level client exposes folder retrieval, but the local
raw TL boundary only exposes read helpers and peer resolution. Implementing
folder mutations would require new raw TL calls (`messages.UpdateDialogFilter`),
peer input resolution for every included/excluded peer, conflict handling with
server folder limits, and a new command/event API surface. That is a separate
feature-sized change beyond the Phase 10 hardening scope.

## Decision

- Folder management (create/edit/delete/reorder) remains deferred.
- Existing folders stay read-only for management, but chat rows can toggle
  membership in an existing folder through the context menu `Add to folder`
  submenu (`Command::SetFolderPeer` and `messages.UpdateDialogFilter`).
- `Command::UpdateFolderFilter` returns a clear unsupported error rather than a
  silent no-op.
- No dead UI controls are added for create/edit/delete/reorder.
- A future implementation should add typed folder commands, raw TL mapping,
  optimistic/error reconciliation, and round-trip integration tests.

## Consequences

- Users can view and filter by existing folders but cannot edit them in this
  release.
- The deferral is recorded here and referenced from the security/known
  limitations docs.
