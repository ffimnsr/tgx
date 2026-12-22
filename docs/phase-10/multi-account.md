# Phase 10 — Multi-Account

## Switcher and ordering (TD-310)

- `AccountSwitcherState` syncs `AccountRecord`s ordered by `sort_order` then id,
  masks phone numbers to the last two digits, exposes move up/down with
  sort-order updates, add limit (6), and remove confirmation.
- `App` stores the switcher, opens the `AccountSwitcher` overlay, and routes
  `move_account` through the store (`reorder_accounts` skips rows not present
  in per-account stores so cross-store ordering never corrupts data).
- `App::attach_account_manager` connects the runtime `AccountManager`; switching
  selects the account's runtime/store, resets main-shell state (chat list,
  chat pane, search, overlays, toasts), reinitializes media cache for the new
  account, loads cached chat list, and returns `LoadSelf` plus main commands.
- `App::begin_add_account`/`complete_add_account`/`add_account_with_backend`
  support the add-account flow and enforce the limit.

## Removal and cancellation (TD-311)

- `AccountManager::remove_account` removes the store account row, shuts down the
  runtime (cancelling in-flight request tokens/tasks), removes the session file
  and adjacent lock file, and selects the next active account.
- `App::confirm_remove_account(delete_local_data)` clears selected local data
  and cache before shutting down the account, updates accounts/active account,
  and resets to Intro when no accounts remain.
- `App::logout_active_account` provides logout with optional local-data deletion.

## Banners and isolation (TD-313)

- `ConnectionBanner` tracks disconnected/reconnecting/flood/session-revoked
  states; `SessionRevoked` produces a session-expiry banner and reconnecting
  clears it.
- Account switching resets the banner and main state so events from the
  previous runtime cannot leak into the new account view.
- Runtime/store/session locks remain isolated per account via
  `AccountManager` (covered by existing runtime account isolation tests).

## Tests

- `phase10.rs::accounts_switch_order_remove_and_banner_reset` covers switching,
  runtime/store selection, ordering, removal with session file deletion, and
  active-account fallback.
- `phase10.rs::clear_cache_and_logout_delete_local_data_have_scoped_effects`
  covers clear-cache and logout-delete scope.
- `runtime_flows.rs` covers account isolation and manager add/switch/remove.
