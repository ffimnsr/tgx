# ADR 0002: Workspace Crate Boundaries and CLI Compatibility

- **Status:** Accepted
- **Date:** 2026-12-20
- **Phase:** 0 (TD-008)
- **Deciders:** tgx-desktop maintainers

## Context

The existing repository is a single `tgx` package: one CLI binary, a
compatibility library surface (`src/lib.rs`), and modules for config, auth,
session, links, media download, output, and manifests. The desktop plan adds
an `iced` application, local SQLite storage, and media workers. Mixing those
into the CLI package would make the CLI depend on UI and storage code and would
make tests slow and brittle.

## Decision

Adopt a Cargo workspace with the existing `tgx` package kept as both the
workspace root package and a member:

```text
Cargo.toml                 # workspace root + existing `tgx` package/binary
src/                       # existing CLI and compatibility library surface
crates/tgx-core/           # config, auth, session, links, typed errors,
                           # retry/pacing, model, command/event API, raw TL
crates/tgx-store/          # SQLite actor, migrations, repositories
crates/tgx-media/          # decode limits, thumbnails, cache, transfers
crates/tgx-desktop/        # `iced` app; binary `tgx-desktop`
```

### Dependency direction

```text
tgx-desktop -> tgx-core, tgx-store, tgx-media
tgx-store   -> tgx-core
tgx-media   -> tgx-core
tgx (CLI)   -> tgx-core (after Phase 1 extraction)
```

Rules:

- `tgx-core`, `tgx-store`, and `tgx-media` must not depend on `iced`.
- `tgx-desktop` must not call `grammers` or SQLite directly; it talks to
  `tgx-core` command/event handles and the store/media handles.
- `tgx-store` owns all SQLite access through one writer actor.
- `tgx-media` owns image decoding and transfer workers; UI never decodes large
  images on its update thread.
- Keep every touched source file under 1,000 LOC by splitting before growth.

### CLI compatibility surface

- Package name remains `tgx`; binary name and path remain `tgx` at
  `src/main.rs`.
- Existing `src/lib.rs` module exports remain available as re-exports where
  practical so existing users and tests do not break during extraction.
- Existing `config.toml` keys (`telegram_api_id`, `telegram_api_hash`) and the
  primary `session` path stay compatible with the desktop app.
- The session lock remains the single-writer guard between CLI and desktop.
- CLI behavior and golden JSON output must stay byte-identical through Phase 1
  unless a separate change explicitly updates them.

### Migration sequence

1. **Phase 0 (this phase):** keep the single package; declare temporary
   optional desktop dependencies in the root manifest so `cargo fetch` can
   retrieve crates needed by the spikes. Do not move production modules yet.
2. **Phase 1:** turn the root manifest into the workspace, create `tgx-core`,
   move config/auth/session/link/error/retry/pacing/model/api modules, make the
   CLI depend on `tgx-core`, and verify existing tests and CLI paths.
3. **Phase 2:** add `tgx-store`; **Phase 8:** add `tgx-media`; `tgx-desktop`
   grows from the Phase 0 app shell.

## Consequences

- The CLI keeps working during the migration; `cargo test --quiet --workspace`
  becomes the standard test gate.
- Temporary root-level optional dependencies are a Phase 0 bridge only and
  must move into the owning crate manifests in Phase 1.
- Dependency direction can be enforced in review and later in CI with
  `cargo tree` checks.

## Amendment (2026-12-24)

The CLI moved out of the workspace root into `crates/tgx-cli` with package
name `tgx-cli`. The user-facing binary name `tgx`, the library crate name
`tgx` (`crates/tgx-cli/src/lib.rs`), and all `tgx::*` compatibility exports
remain unchanged. The workspace root `Cargo.toml` is now a virtual manifest;
CLI integration tests live in `crates/tgx-cli/tests`.
