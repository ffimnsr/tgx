# Phase 10 — Performance, Startup, Memory, and Flake Audit

## Fixtures (TD-314)

`crates/tgx-desktop/src/performance.rs` provides deterministic fixtures:

- 10,000 dialogs with stable sort keys and peers.
- 100,000 messages (sorted insertion, 14 visible items in a 720 px viewport).
- 8 MiB streaming media source (32 KiB chunks, coalesced progress).
- Cold-start boot (`App::new_booting` + `complete_boot`) with no network.
- Cached-paint measurement (`measure_cached_paint`) with a seeded store.

Observed on this offline Linux host (`cargo test -p tgx-desktop --test phase10
performance_fixtures_and_memory_bounds_are_bounded -- --nocapture`):

| Metric | Observed |
|--------|----------|
| Dialog fixture build (10k, sort + state) | ~141 ms |
| Visible dialog rows (720 px) | 14 |
| Message fixture build (100k, state + items) | ~1.45 s |
| Visible message items | 14 |
| Estimated message fixture bytes | ~37.9 MB |
| Large media chunks / progress updates | 256 / 32 (8 MiB) |
| Cold start (no config/network) | ~0.6 ms |

Numbers are environment-dependent; assertions check bounded counts and progress
coalescing rather than wall-clock thresholds to avoid CI flakes.

## Startup optimization (TD-315)

- `App::new_booting` performs only local file reads (config paths, quick
  settings unless passcode-locked, window state, passcode record).
- `complete_boot` loads config and chooses the target screen; passcode lock is
  applied without loading encrypted settings until unlock.
- `load_cached_chat_list` reads cached dialogs/peers/folders/outbox from the
  store before any network command; `initialize_main` returns `LoadFolders` and
  `LoadDialogs` as deferred commands for the runtime.
- `App::startup_metrics` records `boot_started_at` and
  `first_cached_paint_at`; `measure_cached_paint` returns the duration and
  deferred command list (`deferred_network_commands = 2`).
- No synchronous network calls occur during boot.

## Message-list and store profiling notes (TD-316)

- Local message search previously resolved hits only against the in-memory
  snapshot and used a fixed limit of 50; hits for unloaded messages were dropped
  and store lookups were not paged. It now uses paged store search (200-hit
  local cap) and `get_message` only for hits missing from the snapshot.
- FTS5 results use `bm25` ranking plus recency tie-break; the LIKE fallback
  stays on `search_text` with escaped wildcards.
- Chat list rendering uses `visible_range` so 10k dialogs only materialize ~14
  rows for the viewport; message list uses virtualized visible range (14 items).
- Store operations are single-writer actor calls; no per-render SQLite query is
  performed by the virtualized list helpers.

## Memory bounds (TD-317)

- Toast queue: capacity 5, oldest evicted (`toast.rs`, tested with 100 pushes).
- Media cache: configured byte limit with LRU eviction and streaming large-file
  source (8 MiB test writes bounded chunks; progress coalesced to 32 updates).
- Message list fixture 100k stays bounded to ~37.9 MB estimate and 14 visible
  items; chat list 10k stays at 14 visible rows.
- Runtime channels are bounded (`COMMAND_CHANNEL_CAPACITY = 64`,
  `EVENT_CHANNEL_CAPACITY = 256`); search request scope map is cleared on
  cancel/completion.
- Outbox is durable and user-driven; composer upload chunks are bounded by the
  upload pipeline chunk size.

## Flake audit (TD-319)

- Tests use `tempfile::TempDir` or unique paths; no fixed filesystem paths.
- Runtime async tests use fake backends and bounded waits; no shell retries.
- Search integration tests set `search_debounce = Duration::ZERO` and use a
  bounded 5-second deadline with informative panic state.
- Passcode tests use explicit `Instant` values (no wall-clock sleeps).
- Background tasks in tests shut down runtimes and stores; media transfer tests
  use atomic cancellation flags.
- Repeated quiet workspace test runs are performed as final validation; see
  `docs/phase-11/manual-matrix.md` for recorded runs.
