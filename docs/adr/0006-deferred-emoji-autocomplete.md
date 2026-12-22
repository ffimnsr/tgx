# ADR 0006: Defer emoji picker and mention autocomplete

## Status

Accepted for the Phase 7 release; tracked as post-MVP.

## Context

Phase 7 TD-197 asks for a basic emoji picker with recent emoji (or an explicit
deferral) and TD-198 asks for a mention/hashtag/command autocomplete boundary
(or an explicit deferral with a documented gap).

The offline workspace has no emoji dataset, no rendering layer (`iced` is
deferred under Phase 0 TD-001), and no network access to fetch metadata. Adding
a picker/autocomplete UI without the rendering layer would be an unreachable
helper rather than an end-to-end feature.

## Decision

- Defer the emoji picker and recent-emoji persistence.
- Defer mention/hashtag/command autocomplete UI and query plumbing.
- Keep the composer fully usable: plain text, multiline, reply/edit, drafts,
  attachments, and send-boundary entity extraction for mentions/hashtags/
  commands/URLs/markdown still work.
- Record the deferral in Phase 7 documentation and the post-MVP backlog.

## Consequences

- Users type emoji and mentions manually in this release.
- When the rendering layer and emoji dataset are available, the picker and
  autocomplete can attach to `ComposerState` without changing send semantics.
