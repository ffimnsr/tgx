# ADR 0004: SQLite store, WAL mode, and single-writer actor

## Status

Accepted (Phase 2).

## Context

`tgx` needs local persistence for the desktop application and future shared
runtime: account registry, peers/dialogs/folders, messages with pagination,
drafts, sync state, downloads, media cache, and settings. The store must remain
compatible with the existing CLI session/config files, work offline with the
repository's cached crates, and never block the UI thread on disk I/O.

## Decision

1. **SQLite via `rusqlite` with the `bundled` feature.** Bundled SQLite avoids a
   system dependency, keeps behavior consistent across Linux/macOS/Windows, and
   is already available in the offline cargo cache (`rusqlite 0.41`,
   `libsqlite3-sys`).
2. **WAL mode with `synchronous=NORMAL`, foreign keys ON, and a busy timeout.**
   WAL allows concurrent readers while a writer is active and gives crash-safe
   transactions with better throughput for chat/message updates.
3. **Single-writer `StoreActor`.** One connection lives on a dedicated OS thread.
   Requests arrive over a bounded Tokio `mpsc` channel and reply through
   oneshots. Writes execute inside transactions on that thread; reads are
   dispatched through the same handle. This serializes writes without exposing
   SQLite locking errors to callers and keeps the async/UI runtime free of
   blocking SQLite calls. The bounded channel provides backpressure when the
   queue is full.
4. **Versioned migrations.** `schema_migrations` records each applied migration;
   every migration runs in its own transaction. `migrate_to` supports upgrade
   tests from every previous schema version.
5. **Search.** FTS5 is created when the SQLite build supports it; otherwise the
   store records `meta.search_backend = like` and uses a documented `LIKE`
   fallback over `messages.search_text`. Message upserts/deletes keep the FTS
   index in sync.
6. **Settings.** `AppSettings` is stored as a versioned JSON file with defaults
   for missing fields and unknown fields ignored on load. Saves use temp file +
   `fsync` + atomic rename.
7. **Cache recovery and maintenance.** Corruption is detected with
   `PRAGMA quick_check`; recovery backs up the corrupt DB/WAL/SHM, recreates the
   schema, and signals `needs_rebuild_from_server` without touching the session
   file. Maintenance performs `wal_checkpoint(TRUNCATE)` and policy-based
   `VACUUM` through the actor, plus DB/cache size reporting.
8. **Passcode hook boundary.** `crypto::EncryptionHook` encrypts only app-owned
   settings/cache payloads. The grammers session database remains unencrypted by
   this store interface; full passcode encryption is tracked in TD-302/TD-303.

## Consequences

- The store is an app-owned cache/mirror; authoritative chat state remains on
  Telegram and can be rebuilt after corruption or cache clearing.
- CLI compatibility paths (`~/.config/tgx/session`, `config.toml`) stay owned by
  `tgx-core`/grammers; `compat` detects and reports lock conflicts but never
  mutates the session.
- All repository APIs take `&Connection` for direct tests, while production
  callers use `StoreHandle` for non-blocking access.
