# Phase 5 — Main Shell and Chat List

`crates/tgx-desktop` owns the deterministic main-shell state machine and view
models. The Phase 0 iced shell renders the main panes, chat list, settings, and
logout flow over this state; platform/OS adapters remain deferred (ADR 0009).
Every Phase 5 concern is implemented as pure state, wired to `App`, the runtime
events, and the store actor, and covered by headless tests.

## Layout and navigation

- `layout.rs` defines `LayoutMode` breakpoints: wide >= 1100px, medium
  760..1099px, narrow < 760px. `LayoutPlan` selects folder rail placement
  (side / compact top / hidden), info panel placement (side / overlay / narrow
  pane), and split-view behaviour.
- `main_state.rs` owns the top-level navigation state: folder rail, chat list,
  chat pane, info panel, settings pane, and the narrow back stack. `MainState::apply_width`
  re-evaluates the breakpoint and preserves context in the narrow stack;
  `MainState::back` unwinds narrow panes and closes wide/medium panels in order.
- `MainState::visible_panes` returns the exact panes visible for the current
  mode and selection state.

## Overlays, banner, shortcuts, menu, window, theme

- `overlay.rs` provides `OverlayStack`: LIFO push/close, focus trapped inside
  the top overlay, Tab cycling within its focusables, Esc closes the top
  overlay, and `close_top` returns the entry so focus can be restored to its
  opener. Main shell Esc closes overlays, then the menu, then panels, then the
  narrow back stack.
- `banner.rs` maps runtime `ConnectionChanged`, `FloodWaitStarted`, and
  `Reconnected` events to offline/connecting/reconnecting/flood-wait banners.
  The banner hides when connected and the flood countdown ticks down.
- `shortcuts.rs` resolves Ctrl/Cmd+K (search), Ctrl/Cmd+, (settings),
  Ctrl/Cmd+Tab / Shift+Tab (next/previous chat), Esc (close overlay), and
  Enter / Ctrl+Enter send behavior (configurable).
- `menu.rs` defines the app/profile menu actions and routes them to overlays,
  settings sections, or the logout prompt.
- `window.rs` persists `window-state.json` next to `config.toml` with atomic
  write, clamps restored geometry to display bounds, and rejects invalid sizes
  and off-screen positions safely.
- `windows.rs` owns the multi-window registry: main, detached chat, and
  detached account windows with stable logical ids, per-window geometry,
  focus tracking, cascade defaults, detach deduplication, and a bounded
  detached-window limit. `App::fork_detached_chat` / `App::fork_detached_account`
  create independent per-window state that shares the account runtime/store
  handles; the iced daemon root (`desktop/root.rs`) keeps one `Desktop` per OS
  window and fans runtime events, timers, and window resize/close events to the
  right window. Right-clicking a chat row opens a Telegram-style context menu
  (open in new window, archive, pin/unpin, mute/unmute, mark read/unread, add
  to folder, leave group/channel); the chat header overflow menu also opens the chat in a new
  window; account rows in the drawer open a detached account window.
- `theme.rs` defines light/dark token palettes and `ThemeState` for live
  system/light/dark switching from quick settings and OS theme events without a
  restart.
- `view_state.rs` defines loading skeletons, empty states, and blocking error
  states for every main pane.
- `error_boundary.rs` defines startup/store/runtime failure recovery screens
  with Retry, Quit, and ClearCache actions. `App::recover` routes clear-cache
  through the store actor and returns to boot on retry.

## Chat list

`chat_list/` splits the chat list into focused modules:

- `rows.rs`: row view models (avatar initials/color, name, last message, time,
  unread, pinned, mute, typing), folder matching, and context action routing.
- `virtualize.rs`: fixed-height virtualized range math with overscan; a 10k
  dialog fixture renders bounded visible rows.
- `search.rs`: local search debounce (120ms), cancellation on query change,
  stale request/query result rejection, and idle/searching/results/no-results
  states.
- `mod.rs`: `ChatListState` holds dialogs, peers, previews, folders, active
  folder, ordering, search, and connection/cache state. Live message/edit/
  delete/read/unread/typing events update rows and reorder incrementally with a
  single move; only initial load, folder switch, and search rebuild the order.
  Offline cached startup shows cached rows with an offline banner and no
  blocking spinner; refresh is refused offline with the retry affordance.

Folder selection is persisted in store settings under
`chat_list.active_folder` and restored by `App::load_cached_chat_list`.

Chat selection (`App::select_chat`) validates the chat exists, focuses the
composer, loads cached history from the store immediately, then returns
`LoadHistory` and `MarkRead` commands. Live `HistoryPageLoaded` events merge
into the pane. Context actions route `MarkRead` to `Command::MarkRead` and
defer pin/mute/archive with an explicit unavailable message.

## Runtime and store seams

- `Event::DialogsLoaded` now carries the peer summaries from the dialog page so
  the chat list can render names/avatars from live runtime events.
- `StoreHandle::list_peers` and `StoreHandle::clear_cache` expose cached peer
  metadata and recovery cache clearing through the single-writer actor.

## Tests

- Unit tests in each new module cover breakpoints, pane transitions, overlay
  focus/close ordering, banner events, shortcuts, window clamping/persistence,
  theme switching, menu routing, view states, recovery, virtualization, folder
  filtering/counts, search debounce/cancellation/stale results, incremental
  ordering, offline cached state, and context actions.
- `crates/tgx-desktop/tests/chat_list.rs` covers cached offline startup and
  folder persistence, runtime dialogs/folders/typing/reconnect refresh, cached
  and uncached selection with mark-read/composer focus, local search through
  the runtime, window/theme/menu/overlay wiring, recovery actions with corrupt
  store detection and cache clearing, and 10k-dialog virtualization plus
  context-action routing.
