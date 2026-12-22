# Phase 5 complete checkpoint

Date: 2026-11-05 (workspace session)

## Scope

Phase 5 — Main Shell and Chat List (TD-120..TD-137).

## Implemented

- `crates/tgx-desktop`: responsive `layout` breakpoints, `MainState` top-level
  navigation and narrow back stack, `OverlayStack` focus trap/Esc/restore,
  connection banner from runtime events, keyboard shortcuts and send behavior,
  window-state persistence with display clamping, app/profile menu and settings
  routing, loading/empty/error pane states, startup/store/runtime recovery
  boundary, live system/light/dark theme switching, and chat list module
  (`rows`, `virtualize`, `search`, incremental event ordering, folder tabs and
  persisted active folder, debounced local search with stale-result rejection,
  cached/uncached chat selection with immediate cached history + mark-read +
  composer focus, MVP context actions with explicit deferrals, offline cached
  state and refresh affordance).
- `crates/tgx-core`: `Event::DialogsLoaded` carries peer summaries for chat
  list names/avatars.
- `crates/tgx-store`: `StoreHandle::list_peers` and `StoreHandle::clear_cache`
  actor operations for cached chat-list hydration and recovery clear-cache.
- Docs: `docs/phase-5/main-shell.md`, `docs/ARCHITECTURE.md` desktop module map.
- `ISSUES.md`: Phase 5 checklist items ticked.

## Known deferral

`iced` rendering and `fluent-bundle` loading remain deferred because the crates
are absent from the offline cache (Phase 0 TD-001 open). Main shell is a tested
headless state machine/view-model layer wired to runtime/store.

## Validation evidence (exit 0)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --quiet --workspace --offline
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline
git diff --check
```

All workspace test suites passed (tgx-desktop: 46 lib + 11 auth + 7 chat list).
Max source file 969 LOC (< 1,000). No git commit performed.
