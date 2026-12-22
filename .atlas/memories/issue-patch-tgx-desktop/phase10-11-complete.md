# Phase 10 & 11 Complete

## Phase 10 — Search, Multi-Account, Hardening (TD-300..TD-319)

- Search: store FTS5 BM25+recency ranking / LIKE fallback with paged search
  (`search_messages_page`, `count_search_matches`), runtime local search
  resolves store hits not in snapshot (200 cap), runtime tracks per-request
  search scope so in-chat results emit without active chat, desktop search
  debounce/paging/highlighting/jump-to-message/cancel; tests in
  `crates/tgx-desktop/tests/phase10.rs`.
- Passcode: Argon2id + XChaCha20-Poly1305 envelopes (`crypto.rs`), verifier-only
  `passcode.json`, lockout/idle/minimize/restart lock, encrypted
  `ui-settings.json` and media cache, plaintext restore + cache clear on
  disable; session/store DB encryption explicitly not claimed (ADR 0010).
- Accounts: switcher/ordering/add/remove flows (`accounts.rs`,
  `accounts_shell.rs`), manager attachment, switch resets main state/banner,
  removal shuts runtime/cancels tasks and deletes session/lock files, logout
  clears selected local data/cache before store shutdown; multi-account doc.
- Hardening: filename/path traversal/reserved/NUL rejection, deep-link unsafe
  scheme rejection, executable MIME/image dimension limits, redacted passcode
  Debug, runtime log redaction test; security audit/checklist in
  `docs/phase-10/security-audit.md`; `deny.toml` + cargo-deny CI; update
  security ADR 0011; folder management deferred ADR 0012.
- Performance/accessibility/flake: `performance.rs` fixtures (10k dialogs, 100k
  messages, 8 MiB streaming media, cold start/cached paint metrics), bounded
  toast/media/message/chat-list memory tests, theme contrast/RTL/reduced-motion
  state, docs in `docs/phase-10/`.
- `ISSUES.md` TD-300..TD-319 ticked after second pass and validation.

## Phase 11 — Packaging and Release (TD-350..TD-359)

- Versioning: `CHANGELOG.md`, root `[profile.release]` (thin LTO, 1 CGU,
  strip), package metadata, `crates/tgx-desktop/build.rs` embeds
  `TGX_BUILD_COMMIT`; About shows version + commit.
- Packaging: Linux `.desktop` + SVG icon + `scripts/package-linux.sh` (verified
  staged tar.gz + sha256 locally), macOS `Info.plist` +
  `scripts/package-macos.sh` (signing/notarization steps documented), Windows
  portable `scripts/package-windows.ps1` + WiX source `tgx.wxs`.
- CI/release: `.github/workflows/ci.yml` lint/fmt/clippy/doc + Linux/macOS/
  Windows test matrix + cargo-deny; `.github/workflows/release.yml` builds all
  targets, packages per OS, publishes artifacts + checksums.
- Docs: `docs/PATHS.md`, `docs/RELEASE.md`, `docs/RELEASE_CHECKLIST.md`,
  `docs/DEVELOPER.md`, `docs/TROUBLESHOOTING.md`,
  `docs/phase-11/versioning.md`, `docs/phase-11/manual-matrix.md`, README links.
- `ISSUES.md` TD-350..TD-359 ticked after second pass and validation.

## Validation evidence

- `cargo fmt --all -- --check` -> exit 0
- `cargo clippy --workspace --all-targets --offline -- -D warnings` -> exit 0
- `cargo test --quiet --workspace --offline` -> exit 0 (run twice for flake
  audit; phase10 suite 7 tests pass)
- `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline` -> exit 0
- `cargo build --offline` + `BIN=target/debug/tgx bash scripts/package-linux.sh`
  -> tar.gz + sha256 verified (`sha256sum -c` OK)
- `git diff --check` -> exit 0

## Residual risks / deferred

- Session/store DB not encrypted by passcode (ADR 0010).
- `iced` rendering + Fluent bundle loader, OS notification/file-dialog/clipboard
  adapters, tray/proxy, audio/video playback, folder editing remain deferred
  (TD-001, ADRs 0008/0009/0012).
- macOS/Windows signing/notarization and live clean-VM installs require
  platform runners/credentials unavailable on this offline Linux host; CI and
  release workflows carry the commands and `manual-matrix.md` records the
  residual verification items.
- `cargo deny check` not run locally (cargo-deny unavailable offline); CI gate
  configured with `deny.toml`.

## Commit message (if user later commits)

`feat: implement search, passcode hardening, multi-account, and release packaging`

- add paged FTS search, scope-aware runtime search, desktop search state/jump
- add passcode lock with Argon2id/XChaCha20-Poly1305 app settings/cache encryption
- add multi-account switch/removal flows, banner reset, scoped local-data cleanup
- add security audit, dependency policy, update/folder ADRs, performance fixtures
- add versioning/changelog, Linux/macOS/Windows packaging, CI matrix, release docs
- tick Phase 10/11 in ISSUES.md

Signed-off-by: Edward Fitz Abucay <29743013+ffimnsr@users.noreply.github.com>
