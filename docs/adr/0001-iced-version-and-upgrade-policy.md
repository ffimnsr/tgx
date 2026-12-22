# ADR 0001: `iced` Version, Feature Flags, and Upgrade Policy

- **Status:** Accepted
- **Date:** 2026-12-22
- **Phase:** 0 (TD-001, TD-012)
- **Deciders:** tgx-desktop maintainers

## Context

`tgx-desktop` uses `iced` for the desktop UI. The plan requires a pinned
`iced` release, an explicit feature set, and a conservative upgrade policy so
that API drift in `iced` does not leak across the UI crate. The original Phase 0
host had no network access to crates.io; the pinned graph is now resolved in
`Cargo.lock`.

## Decision

1. **Pin `iced = "0.14.0"`** in `crates/tgx-desktop/Cargo.toml`; the resolved
   graph in `Cargo.lock` records `iced 0.14.0` (and matching 0.14.x patch
   releases of its split crates: `iced_widget 0.14.2`, `iced_winit 0.14.1`,
   `iced_tiny_skia 0.14.1`).
2. **Feature flags:** keep `iced`'s default feature set (`wgpu`, `tiny-skia`,
   `crisp`, `web-colors`, `thread-pool`, `linux-theme-detection`, `x11`,
   `wayland`) and enable:
   - `image` and `svg` for image/SVG handles assumed by the plan;
   - `tokio` so iced tasks share the Tokio runtime used by `tgx-runtime` and
     Grammers.
3. **Upgrade policy:**
   - Patch upgrades within the pinned minor line require only a lockfile
     refresh, `cargo test --quiet --workspace`, clippy, and fmt.
   - Minor or major upgrades require a new ADR with the API migration notes
     and a manual pass over auth, chat list, history, composer, and overlay
     views.
   - No `*` requirements, no automatic `cargo update` in CI, and no use of
     private or undocumented `iced` APIs.
   - Security releases may be adopted quickly, but still require the validation
     gate above.
4. **Verified APIs** (TD-012; compile-verified by
   `crates/tgx-desktop/tests/phase0_iced_api.rs` and exercised by the desktop
   binary and `src/widgets/virtual_list.rs`):
   - `iced::application`, `iced::Task`, `iced::Subscription`, `iced::Element`,
     `iced::Theme`
   - `iced::widget` (container, row, column, scrollable, text, text_input,
     button, image, svg, mouse_area, stack, space)
   - `iced::window::events` (resize/close/file-drop), `iced::keyboard::listen`,
     `iced::system::theme_changes`, image/SVG handles, and `iced::time::every`
   - `iced::widget::operation::scroll_to` and `scrollable::Viewport` for
     programmatic scroll-anchor restoration (virtualized-list prototype uses
     standard iced widgets plus the tested `VirtualList` range math).
5. **Toolchain/MSRV:** `iced 0.14.0` declares `rust-version = "1.88"`; the
   workspace MSRV is recorded as Rust 1.88. Local validation used
   `rustc 1.100.0` / `cargo 1.100.0`.

## Consequences

- `Cargo.lock` is the authority for the exact `iced` and iced-split-crate
  versions.
- UI code stays behind `tgx-desktop` so a future `iced` upgrade does not touch
  core/store/runtime crates.
- Adding `image`/`svg`/`tokio` is part of the accepted feature baseline; any
  further feature additions require a follow-up ADR.

## Evidence

- `cargo fetch` updated `Cargo.lock` with `iced 0.14.0` and its 0.14.x crates.
- `cargo check -p tgx-desktop --all-targets` passes with the pinned features.
- `crates/tgx-desktop/tests/phase0_iced_api.rs` verifies the API surface;
  `crates/tgx-desktop/src/widgets/virtual_list.rs` provides the iced widget
  prototype and 10,000-row benchmark test.
- `crates/tgx-desktop/src/main.rs` builds the `tgx-desktop` binary and smoke-
  launches the iced application shell.
