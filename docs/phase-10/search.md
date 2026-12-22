# Phase 10 — Search

## Local search (TD-300)

- Store search uses FTS5 when available (`messages_fts`, `bm25` relevance then
  newest-first tie-break) and an indexed `LIKE` fallback with escaped wildcards.
- `search_messages_page` supports deterministic paging with `LIMIT/OFFSET`;
  `count_search_matches` is available for totals.
- Runtime `SearchLocal` fetches up to 200 hits from the store and resolves
  messages not present in the in-memory snapshot via `get_message`, instead of
  dropping them. This removes the prior snapshot-only N+1 gap.
- Desktop `MessageSearchState` implements a 120 ms debounce, request-id tracking,
  stale-result rejection, page slices (20 rows), selection, and snippet
  highlighting (`highlight_text`/`highlight_snippet`).
- `App::open_search_result` selects the chat, jumps immediately when the cached
  history contains the message, and otherwise returns `Command::LoadMessage`
  while remembering a pending jump that completes on the next history/message
  event.

## Server search and cancellation (TD-301)

- `SearchScope::{Local, Global, InChat(PeerId)}` maps to `SearchLocal`,
  `SearchGlobal`, and `SearchInChat`.
- `grammers` backend implements global search and in-chat search; `FakeBackend`
  provides deterministic results for tests.
- Runtime tracks the actual scope per request (`search_scopes`) so in-chat
  results are emitted even when no chat is currently marked active, and cancels
  a previous search in the same scope when a new query starts.
- `App::cancel_message_search` cancels the pending runtime request and resets
  the search state.

## Tests

- `crates/tgx-desktop/tests/phase10.rs`:
  `search_local_global_in_chat_highlight_paging_and_jump` covers local FTS
  paging/highlighting, jump-to-message cached and uncached, global and in-chat
  fake-backend search, debounce, and cancellation.
- Existing `chat_list` tests cover chat-list local search and stale results.
