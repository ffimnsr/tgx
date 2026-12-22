# Phase 0 — CI Baseline and Toolchain Notes

- **Phase:** 0 (TD-012)
- **Status:** CI workflow updated to the workspace-ready gate; local `iced`
  API/MSRV verification is blocked until `cargo fetch` runs on a networked
  machine.

## CI workflow changes

`.github/workflows/ci.yml` now runs:

- lint job: `cargo fmt --all -- --check`, then `cargo check --workspace
  --all-targets`, then
  `cargo clippy --workspace --all-targets -- -D warnings`;
- test job (Linux + macOS matrix): `cargo test --quiet --workspace`.

This matches the plan command set for the workspace and keeps test output
quiet on passing runs.

## Local baseline observed in this offline host

Before adding the Phase 0 optional desktop fetch dependencies:

- `cargo fmt --all -- --check` — exit `0`
- `cargo check --workspace --all-targets --offline` — exit `0`
- `cargo clippy -q --workspace --all-targets --offline -- -D warnings` — exit
  `0`
- `cargo test --quiet --offline` — exit `0` (49 unit + 9 integration passing
  before Phase 0 spikes; new spike tests are listed in `docs/phase-0/README.md`)

## Remaining work

1. Run `cargo fetch` with network access and commit the updated `Cargo.lock`
   (TD-001).
2. Verify the resolved `iced` feature names/API signatures assumed in ADR 0001
   and update the ADR to Accepted (TD-012).
3. Run the workspace CI gate after workspace extraction in Phase 1; current
   repository is still a single package and the new CI commands are
   workspace-ready.
4. Record actual Rust/toolchain version and MSRV decision once the resolved
   dependency graph is available.
