# tgx — Paths, Storage, and CLI Migration

This document records the actual paths resolved by the CLI/core and the
desktop/store layers. Platform directories come from the `dirs` crate.

## CLI and core

| Item | Default path | Notes |
|------|--------------|-------|
| Config directory | `dirs::config_dir()/tgx` (Linux `~/.config/tgx`, macOS `~/Library/Application Support/tgx`, Windows `%APPDATA%\tgx`) | `session::default_config_dir()` |
| Config file | `<config dir>/config.toml` | API ID/hash; `resolve_config_path()` |
| Session file | `<config dir>/session` | `resolve_session_path(None)`; override with `--session <path>` |
| Session lock | `<session path>.lock` (e.g. `session.lock`) | Stale timeout and `--force-unlock` supported; removed by logout/clear |

## Store and desktop data

| Item | Default path | Notes |
|------|--------------|-------|
| Store data dir | `dirs::data_dir()/tgx` | Linux `~/.local/share/tgx`, macOS `~/Library/Application Support/tgx`, Windows `%APPDATA%\tgx` |
| SQLite database | `<data dir>/store.db` | WAL mode, single-writer actor, versioned migrations; account/chat/message/outbox/cache metadata |
| Store settings JSON | `<data dir>/settings.json` | Atomic versioned settings file |
| Media cache dir | `dirs::cache_dir()/tgx/media` | Linux `~/.cache/tgx/media`, macOS `~/Library/Caches/tgx/media`, Windows `%LOCALAPPDATA%\tgx\media`; per-account subdirectory, `.part` files, LRU limit |
| Desktop UI settings | sibling of `config.toml`: `ui-settings.json` | Encrypted `TGXE1` envelope when passcode is enabled |
| Desktop window state | sibling of `config.toml`: `window-state.json` | Size/position/maximized; clamped to displays |
| Passcode record | sibling of `config.toml`: `passcode.json` | Salt, verifier, encrypted verifier, failed-attempt metadata; never stores passcode/key |

## File permissions

- Store and config directories/files use private permissions on POSIX where the
  store API creates them (`0700` dirs, `0600` files).
- Session files are created by `grammers-session`; the CLI does not loosen
  permissions.

## CLI compatibility and migration

- The CLI package lives in `crates/tgx-cli` (package `tgx-cli`) and builds
  the `tgx` binary; library modules (`tgx::auth`, `tgx::config`,
  `tgx::session`, `tgx::link`, `tgx::download`, `tgx::output`,
  `tgx::manifest`, `tgx::doctor`) keep their paths and behavior.
- JSON output envelopes retain `tgx::output::JSON_SCHEMA_VERSION`.
- `tgx` is a rename of `tw-dl`; existing installations keep files under the old
  state directory until migrated manually. To migrate, move the old config
  directory to `<config dir>/tgx` (config/session files) and move any old data
  directory to `<data dir>/tgx`; verify with `tgx doctor`.
- Desktop passcode recovery: if the passcode is lost, delete `passcode.json` and
  encrypted `ui-settings.json`/media cache files to reset app-owned settings;
  the SQLite store/session DB are not encrypted by the passcode (see ADR 0010).
