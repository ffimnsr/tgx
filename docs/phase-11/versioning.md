# tgx — Versioning, Release Profile, and Build Metadata

## Versioning policy (TD-350)

- Semantic Versioning (`MAJOR.MINOR.PATCH`) for the `tgx` binary and workspace
  crates; all workspace package versions stay synchronized.
- Release tags use `vX.Y.Z` and must match the `tgx-cli` package version in
  `crates/tgx-cli/Cargo.toml`.
- Changes are recorded in `CHANGELOG.md` under `[Unreleased]` and moved to the
  release version at tagging time.
- CLI JSON output schemas remain versioned separately
  (`tgx::output::JSON_SCHEMA_VERSION`) and must not change without a schema bump.

## Release profile

Root `Cargo.toml` uses:

```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = true
```

These settings favor smaller, reproducible release binaries; debug builds keep
fast incremental compilation.

## Binary metadata

- `tgx --version` comes from Cargo package metadata (clap).
- The desktop `AboutInfo` includes package version and build commit from
  `crates/tgx-desktop/build.rs` (`TGX_BUILD_COMMIT`, falling back to `unknown`
  when git metadata is unavailable), plus links, log location, licenses, and
  known limitations.
- Release workflows embed the tagged commit in the build environment; CI builds
  from the tagged checkout so the embedded commit matches the release.

## Checks

Before tagging:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --quiet --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --locked
cargo deny check
```

See `docs/RELEASE.md`, `docs/PATHS.md`, `docs/phase-11/manual-matrix.md`, and
`docs/RELEASE_CHECKLIST.md`.
