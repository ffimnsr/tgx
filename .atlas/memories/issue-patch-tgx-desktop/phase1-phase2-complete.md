---
id: phase1-phase2-complete
title: "Phase 1 and 2 implemented: workspace/core/store complete"
topic: issue-patch:tgx-desktop
scope: project
importance: high
tags:
  - phase-1
  - phase-2
  - status:complete
session_id: null
frontend: null
created_at: 2026-12-20T00:00:00Z
updated_at: 2026-12-20T00:00:00Z
source_id: null
links: []
metadata: {}
op_history: []
---
Phase 1 (TD-020..TD-030) and Phase 2 (TD-040..TD-055) implemented and ticked in ISSUES.md.

Phase 1:
- Root Cargo workspace members [".", "crates/tgx-core", "crates/tgx-store"], resolver 2; binary path src/main.rs unchanged.
- Removed unavailable desktop optional feature/deps (iced, fluent-bundle, etc.) to keep offline builds working; desktop crates return in later phase.
- crates/tgx-core: config, session paths/lock, link parsing, auth/client lifecycle, typed errors/categories, retry/pacing/timeouts/flood-wait, model IDs/peer/dialog/message/media/folder, Command/Event/TelegramApi contract, raw_tl boundary (only module importing grammers_client::tl).
- CLI wrappers preserve tgx::auth/config/session/link/download/output/manifest/doctor surfaces; CLI golden tests pass.
- Split oversized modules: src/download/transfer.rs + transfer_path.rs + transfer_stream.rs; src/download/batch/{mod,input,jobs}.rs. All source files <1000 LOC.
- Added docs/ARCHITECTURE.md, docs/DEPENDENCIES.md, deny.toml, CI dependency job, README workspace layout.

Phase 2:
- crates/tgx-store: rusqlite bundled WAL store, versioned migrations, account registry, peers/dialogs/folders, messages with dedupe/paging/FTS5 or LIKE fallback, drafts/settings/sync/downloads/media cache, single-writer StoreActor with bounded backpressure, atomic versioned settings, cache retention/clear/orphan/stale .part cleanup, POSIX 0700/0600 permissions, CLI compat session/lock detection, corruption detection + backup/recreate + rebuild-from-server flag preserving session, maintenance WAL checkpoint/vacuum/size, passcode encryption hook.
- docs/adr/0004-store-sqlite.md records SQLite/WAL/actor decision.
- crates/tgx-store/tests/store_integration.rs covers migrations, restart persistence, actor concurrency/backpressure, settings atomic/forward compat, cache cleanup, compat, corruption recovery, permissions.

Second-pass fixes:
- Fixed clippy derivable Default impls and field-reassign-with-default.
- Fixed doc links/HTML tags in rustdoc.
- Fixed cache bytes_freed double-count and added lexical path-traversal guard in media retention.
- Fixed nested transaction failure when adding an active account inside actor transaction via with_transaction helper.
- Hardened FTS5 query quoting and LIKE wildcard escaping; added operator-literal search test.
- Enforced private permissions on DB WAL/SHM siblings; settings temp files created with create_new + 0600; unique backup temp names.

Validation evidence (latest run):
- cargo fmt --all -- --check: exit 0.
- cargo clippy --workspace --all-targets --offline -- -D warnings: exit 0.
- cargo test --quiet --workspace --offline: exit 0; suites 30,3,0,9,4,2,3,47,33,8,0,0,0 tests all pass.
- RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline: exit 0.
- Source LOC max: src/output.rs 903 lines (<1000); all touched modules <1000.

Next: Phase 3 (TD-060+) runtime/Telegram service, or desktop dependency fetch when network available.
