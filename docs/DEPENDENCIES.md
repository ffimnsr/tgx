# Dependency Policy and Audit Baseline

## Principles

- Keep dependencies minimal; prefer the standard library and already-vetted
  workspace crates before adding a new crate.
- New dependencies must be justified in the PR/commit description, work with the
  repository's offline cargo cache, and be recorded in `Cargo.lock`.
- Avoid unused dependencies; `cargo check` treats unused dependencies as
  warnings and CI runs with clippy `-D warnings`.
- No git or unknown-registry dependencies; only crates.io releases.
- Security fixes are prioritized; `cargo deny` checks advisories and licenses in
  CI.

## License allowlist

`deny.toml` allows permissive licenses used by the current tree: MIT,
Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC,
Unicode-3.0, Zlib, MPL-2.0, BSL-1.0, CC0-1.0, Unlicense, 0BSD, and
CDLA-Permissive-2.0. A new dependency with a different license requires an
explicit policy update.

## CI checks

`.github/workflows/ci.yml` runs:

- `cargo deny check` (licenses, bans, advisories, sources) using `deny.toml`.
- `cargo check --workspace --all-targets`, clippy, fmt, and tests.

Local/offline equivalent while CI network access is unavailable:

```bash
cargo tree --workspace --offline
cargo metadata --format-version 1 --offline
# When installed:
cargo deny check
```

## Baseline notes

- `tgx-cli` keeps `grammers-client`, `grammers-session`, `clap`, `tokio`,
  `indicatif`, `serde`, `serde_json`, `dirs`, `anyhow`, `rpassword`, `regex`,
  `dotenvy`, `toml`, `sha2` and `tempfile` (dev), and depends on `tgx-core`.
- `tgx-core` owns auth/client/retry/config/session dependencies.
- `tgx-store` uses `rusqlite` (bundled SQLite), `serde`/`serde_json`, `dirs`,
  `tokio`, `thiserror`, and `tracing`.
- `tgx-desktop` uses `iced` 0.14.0 (default features plus `image`, `svg`, and
  `tokio`; see ADR 0001) for the `tgx-desktop` binary and widget
  prototype, plus `sha2`, `argon2` 0.5, and `chacha20poly1305` 0.10 for
  passcode-derived encryption of app-owned settings/cache (TD-303).
- Remaining optional platform/i18n crates (`fluent-bundle`, `arboard`, `rfd`,
  `notify-rust`, etc.) stay deferred behind the platform boundary (ADR 0009).
- Update process and dependency audit gate are documented in `docs/RELEASE.md`
  and enforced by `deny.toml` + cargo-deny in CI.
