# Phase 8 and 9 checkpoint

- Phase 8 (TD-220..TD-230) and Phase 9 (TD-250..TD-267) implemented and ticked in `ISSUES.md` after second-pass review.
- Phase 8: `media/{cache,decode,viewer,transfer,upload,security,perf}.rs`, `media_shell.rs`, runtime media backend/commands/events, store cache limit/usage, shared `tgx_core::filename` CLI reuse, tests in `crates/tgx-desktop/tests/media.rs` and runtime/store tests. Audio/video playback deferred in ADR 0008.
- Phase 9: `settings/{mod,profile,appearance,persistence}.rs`, `settings_shell.rs`, `notifications.rs`, `toast.rs`, `about.rs`, `deep_links.rs`, `platform.rs`, `LocaleCatalog` in `i18n.rs`, `QuickSettings` persistence, tests in `crates/tgx-desktop/tests/settings.rs`. Platform adapters/network/tray deferrals in ADR 0009.
- Validation passed (exit 0):
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --offline -- -D warnings`
  - `cargo test --quiet --workspace --offline`
  - `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline`
  - `git diff --check`
- No commit performed.
