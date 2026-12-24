# tgx — Developer Guide

## Build and run

```bash
# CLI
cargo build --release
./target/release/tgx --help

# Desktop shell (iced)
cargo run -p tgx-desktop --bin tgx-desktop

# Workspace checks (offline cache supported with --offline)
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --quiet --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```

## Workspace map

| Path | Role |
|------|------|
| `crates/tgx-cli` | `tgx-cli` CLI (binary `tgx`, library `tgx`) and compatibility library surface |
| `crates/tgx-core` | config/session paths, link parser, auth, model, command/event API, raw TL boundary, filename helpers |
| `crates/tgx-store` | SQLite WAL store, migrations, actor, repositories, search, cache, passcode crypto |
| `crates/tgx-runtime` | runtime actor, grammers/fake backends, account manager, upload/download, reconnect/flood |
| `crates/tgx-desktop` | `tgx-desktop` iced shell (`src/main.rs`, `src/desktop/`), virtualized-list widget prototype, plus headless boot/auth/main shell, chat list, message history, composer, media, settings, notifications, deep links, accounts, search, passcode, performance fixtures |

See `docs/ARCHITECTURE.md` for the module map and `docs/PLAN-telegram-desktop.md`
for phase boundaries.

## Testing conventions

- Use `cargo test --quiet` (or targeted `cargo test --quiet <name>`).
- Use `tempfile::TempDir` or unique paths; no fixed sleeps; bounded waits;
  shut down runtimes/stores; use fake backends.
- Offline builds: `--offline`; the cargo registry cache is read-only on some
  hosts, so a writable `CARGO_HOME` with symlinked `cache`/`index` may be needed
  for newly locked crates.
- CLI integration tests live in `crates/tgx-cli/tests/`; desktop integration
  tests live in `crates/tgx-desktop/tests/`; Phase 10 coverage is in
  `crates/tgx-desktop/tests/phase10.rs`.

## Debugging

- Runtime tracing is redacted; use `--log-file` for CLI structured logs.
- `tgx doctor` checks config, session, lock, and authorization.
- About screen shows log path, build commit, and known limitations.
- Troubleshooting: `docs/TROUBLESHOOTING.md`.

## Contributions

- Keep modules cohesive and under the 1,000 LOC threshold; split new modules
  before growing existing ones.
- Add tests for behavior changes; update `CHANGELOG.md` and relevant phase docs.
- Do not commit credentials, session files, or `.env`.
