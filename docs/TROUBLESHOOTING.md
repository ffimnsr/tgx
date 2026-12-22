# tgx — Troubleshooting

## Login and session issues

- `tgx doctor` validates config, session file, lock, and authorization.
- Stale lock: `tgx --force-unlock ...` or remove `<session>.lock` after ensuring
  no other `tgx` process is running.
- Corrupt session: use `tgx session repair` (re-authenticates) or `tgx logout`
  then `tgx login`.
- API credentials: copy `.env.example` to `.env` or set
  `TGX_TELEGRAM_API_ID`/`TGX_TELEGRAM_API_HASH`; run `tgx config set` if needed.

## Download issues

- `--resume` reuses `.part` files; `--keep-partial` preserves failed partials.
- Collision policies: `--skip-existing`, `--overwrite`, `--resume`.
- Flood waits: retry after the server-provided wait; pacing adapts automatically.
- Check disk space and write permissions for the output directory.
- JSON output and schema version: see `docs/PATHS.md` and CLI `--help`.

## Desktop (`tgx-desktop` iced shell)

- Boot errors enter the recovery screen; Retry, Clear cache, or Quit are
  available. Store corruption creates a backup before recovery.
- Offline start shows cached chat list; network commands are deferred and
  failures surface as banner/toast without blocking cached rows.
- Media cache can be cleared from Settings/Data & Storage or the app menu;
  clearing cache preserves accounts, settings, drafts, outbox, and history.
- Passcode forgotten: delete `passcode.json` and encrypted `ui-settings.json`
  and media cache under the cache directory to reset app-owned settings. The
  SQLite store and session DB are not encrypted by the passcode (ADR 0010).
- Proxy settings are deferred until `grammers` supports them.
- Audio/video playback and folder editing are deferred; see known limitations.
- The iced shell provides boot/config/auth/main chat list, virtualized message
  history, composer dispatch, and settings/about; full OS notification/file
  dialog/tray adapters remain deferred.

## Build issues

- `cargo install --locked` is required because of the pinned dependency graph.
- If the cargo registry source directory is read-only, use a writable
  `CARGO_HOME` or vendored sources.
- `iced` 0.14.0 is pinned for the `tgx-desktop` binary; platform adapters
  (`notify-rust`, `rfd`, `arboard`, tray) remain deferred behind ADR 0009.
- If the desktop window cannot open on a minimal Linux host, check X11/Wayland
  runtime libraries and GPU/Vulkan drivers; the software renderer fallback is
  included in iced's default feature set.

## Logs and privacy

- Runtime logs redact phone numbers, login codes, passwords, and message text.
- Attach logs to bug reports only after reviewing them for local paths or
  account identifiers.
