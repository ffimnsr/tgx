# Phase 6 — Message History

`crates/tgx-desktop/src/message_list/` implements the deterministic message
history state machine. The Phase 0 iced shell wires the virtualized-list widget
prototype (`src/widgets/virtual_list.rs`) into chat history rendering; advanced
media/GPU polish remains a follow-up. Every Phase 6 concern is pure state, wired
into `MainState`/`App`, and covered by unit and headless integration tests.

## Module map

| Module | Ownership |
|--------|-----------|
| `mod.rs` | `MessageListState`: selection, reducer events, history pagination, gap recovery, actions, read scheduling, unread divider/jumps, item building |
| `virtualize.rs` | Fixed-height `VirtualList` with overscan, viewport/range math, scroll anchor preservation, `scroll_by`/`scroll_to_*` |
| `rows.rs` | Bubble view models, sender/avatar/time/edited/reply/forward/outbound footer, date separators, service messages, album grouping |
| `rich_text.rs` | Entity rendering for bold/italic/code/pre/underline/strike/spoiler/quote/text_url/mention/hashtag/bot_command and UTF-16 link hit routing |
| `media.rs` | Placeholder/thumbnail/downloading/downloaded/failed states, progress, download/save affordances |
| `actions.rs` | Context-menu action routing (`Copy`, `Reply`, `Edit`, `Forward`, `Delete`, `Download`, `Select`), destructive delete confirmation |
| `selection.rs` | Selection set, select-all/toggle/clear, selected copy text |
| `read.rs` | Visible-message mark-read scheduler with bounded debounce and max-id progress |
| `accessibility.rs` | History focus order, keyboard scroll/copy/context-menu/selection handling, checklist |
| `perf.rs` | Deterministic 10k-message fixture measuring build duration, bounded visible window, and memory estimate |

## Reducer and pagination

- `MessageListState::apply_event` handles pending/acked/failed sends, upserts,
  edits, deletes, history pages, gap detection, typing/presence/read receipts,
  media download events, and upload-finished messages.
- History pages merge by message id, keep chronological ordering, preserve the
  viewport anchor on prepend, deduplicate overlap, clear `has_more` on empty
  pages, and expose `loading_older`/`loading_newer` state.
- `HistoryGapDetected` marks the gap and returns a `LoadHistory` reconciliation
  command; the next page clears the gap.

## Wiring

- `MainState` embeds `MessageListState` as `ChatPaneState` and `ChatHeaderState`;
  `App::select_chat` loads cached history immediately, restores drafts and
  optimistic outbox messages, and returns `LoadHistory` + `MarkRead`.
- `App` exposes history commands (`load_older_history`, `load_newer_history`,
  `recover_history_gap`), read-receipt polling (`poll_read_receipts`), message
  actions (`perform_message_action`, `confirm_delete`, `cancel_delete`), context
  menu opening, history key handling, header toggles, viewport scrolling, and
  unread/bottom/message jumps.
- `MainState::apply_event` routes runtime events through the reducer; `App`
  reconciles outbox pending/acked/failed events before the reducer runs.

## Tests

- Unit tests cover virtualized 10k window/anchor, rich-text entities and link
  hit routing, bubble header/footer variants, date/service/album grouping, media
  states, reducer dedupe/order/edit/delete/pending reconciliation, pagination
  overlap/empty/gap, actions/selection, unread divider/jumps, read debounce,
  accessibility checklist, and the 10k performance fixture.
- `crates/tgx-desktop/tests/message_history.rs` exercises the full App path:
  cached history then live page, header presence/typing, media events, read
  receipts, delete confirmation, reply banner, jumps, and pagination/gap
  commands against the scripted runtime.

## Known follow-ups

- Full GPU/layout timing and variable-height message polish remain follow-ups.
- Runtime media transfer commands remain Phase 8 (`DownloadMedia`/`UploadFile`
  currently report unsupported in the runtime actor).
