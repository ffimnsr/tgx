# Phase 0 — CI Baseline and Toolchain Notes

- **Phase:** 0 (TD-012)
- **Status:** **Complete** — iced 0.14 APIs verified against the resolved
  graph; CI workspace gate covers fmt, check, clippy, docs, tests, and
  dependency policy.

## CI workflow changes

`.github/workflows/ci.yml` runs:

- lint job: `cargo fmt --all -- --check`, then `cargo check --workspace
  --all-targets --locked`, then
  `cargo clippy --workspace --all-targets --locked -- -D warnings`, then
  `cargo doc --no-deps --workspace --locked` with `RUSTDOCFLAGS="-D warnings"`;
- test job (Linux + macOS + Windows matrix): `cargo test --quiet --workspace
  --locked`;
- dependency-policy job: `cargo deny check`.

## Verified toolchain and APIs

- Local toolchain: `rustc 1.100.0` / `cargo 1.100.0`.
- Resolved UI crate: `iced 0.14.0` (`iced_widget 0.14.2`,
  `iced_winit 0.14.1`, `iced_tiny_skia 0.14.1` in `Cargo.lock`).
- Declared MSRV: Rust **1.88** (iced 0.14 requirement), recorded in the
  workspace package manifests.
- API compile check: `crates/tgx-desktop/tests/phase0_iced_api.rs` verifies
  `iced::application`, `Task`, `Subscription`, `Element`, `Theme`,
  `widget::{text_input, button, row, column, container, scrollable, space,
  mouse_area, stack, image, svg}`, `window::events`, `keyboard::listen`,
  `system::theme_changes`, image/SVG handles, and `time::every`.
- Desktop shell build/run:
  `cargo build -p tgx-desktop --bin tgx-desktop` and
  `cargo run -p tgx-desktop --bin tgx-desktop`; a smoke launch with isolated
  `XDG_*` directories stayed alive on the Wayland desktop host.

## Local baseline observed

- `cargo fmt --all -- --check` — exit `0`
- `cargo check --workspace --all-targets` — exit `0`
- `cargo clippy -q --workspace --all-targets -- -D warnings` — exit `0`
- `cargo test --quiet --workspace` — exit `0`
- `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace` — exit `0`
