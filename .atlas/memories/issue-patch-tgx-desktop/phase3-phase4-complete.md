# Phase 3 and 4 complete checkpoint

Date: 2026-11-05 (workspace session)

## Scope

- Phase 3 — Runtime and Telegram Service (TD-060..TD-080).
- Phase 4 — Boot and Auth UI (TD-090..TD-105).

## Implemented

- `crates/tgx-runtime`: per-account actor, grammers + fake backends, bounded
  command/event channels, request correlation/cancellation, update ingestion,
  gap reconciliation, dialog/history paging, optimistic send/ack/retry, edit/
  delete/forward error mapping, debounced mark-read/search, typing/presence,
  reconnect/backoff/flood/session-revoked transitions, auth commands with token
  cleanup, folder/search/profile/session/account lifecycle, fake runtime,
  tracing correlation/redaction, graceful shutdown.
- Runtime actor split under 1,000 LOC: `actor.rs`, `actor/commands.rs`,
  `actor/events.rs`, `actor/persistence.rs`, `actor/support.rs`; integration
  tests split into `tests/runtime_core.rs` and `tests/runtime_auth.rs`.
- `crates/tgx-desktop`: headless boot/config/intro/auth/main state machine,
  API credential validation and compatible config.toml writes, persisted
  language/theme quick settings, phone/country validation and existing-account
  switch, auto-submitting code input with paste/flood/error mapping, masked 2FA
  password with immediate clear and retry, explicit deferred signup/email/QR
  states, back/cancel cleanup, login persistence/LoadSelf/Main transition,
  session-revoked re-login without data deletion, confirmation-gated logout
  with clear-local-data option, Fluent message keys + English fallback FTL
  catalog, view models, accessibility checklist, and fake-runtime tests.
- Docs: `docs/phase-3/runtime.md`, `docs/phase-4/auth-ui.md`,
  `docs/adr/0005-qr-login-deferred.md`, architecture/README updates.
- `ISSUES.md`: Phase 3 and Phase 4 checklist items ticked.

## Known deferral

`iced` rendering and `fluent-bundle` loading are deferred because those crates
are absent from the offline cache (Phase 0 TD-001 remains open). Desktop logic
is implemented as a tested headless state machine/view-model layer so the
rendering layer can be added without auth behaviour changes.

## Validation evidence (exit 0)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --quiet --workspace --offline
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --offline
git diff --check
```

Observed workspace test suites all ok: 30, 3, 0, 9, 4, 2, 3, 47, 10, 11, 0, 7,
10, 5, 1, 33, 8, 0... (all passed). Max source file under 1,000 LOC; no git
commit performed.
