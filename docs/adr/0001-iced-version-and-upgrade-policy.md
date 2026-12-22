# ADR 0001: `iced` Version, Feature Flags, and Upgrade Policy

- **Status:** Proposed — blocked until `cargo fetch` resolves `iced` into `Cargo.lock`
- **Date:** 2026-12-20
- **Phase:** 0 (TD-001)
- **Deciders:** tgx-desktop maintainers

## Context

`tgx-desktop` uses `iced` for the desktop UI. The plan requires a pinned
`iced` release, an explicit feature set, and a conservative upgrade policy so
that API drift in `iced` does not leak across the UI crate. The build host used
for Phase 0 has no cached `iced` crate and no DNS access to crates.io, so the
exact resolved patch version cannot yet be recorded in `Cargo.lock`.

## Decision

1. **Require `iced` 0.14.x** in the root manifest for the Phase 0 fetch; the
   exact resolved patch release must be recorded in `Cargo.lock` and treated as
   the pinned version.
2. Use `iced`'s **default feature set** for the first resolution. Extra
   features (for example `multi-window`, `advanced`, or extra renderers) are
   added only by a follow-up ADR after TD-012 verifies the named APIs and
   feature names present in the resolved crate.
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
4. APIs assumed by this plan and verified in TD-012 after fetch:
   - `iced::application`, `iced::Task`, `iced::Subscription`, `iced::Element`
   - `iced::widget` (container, row, column, scrollable, text, text input,
     button, image, svg, mouse_area, stack, space)
   - window resize/close/file-drop events, keyboard shortcuts, image/SVG
     handles, and `time::every` timers.

## Consequences

- `Cargo.lock` is the authority for the exact `iced` version once fetch runs.
- Until the fetch completes, TD-001 cannot be marked done: the evidence
  requirement explicitly names `Cargo.lock` and verified APIs.
- UI code must stay behind `tgx-desktop` so a future `iced` upgrade does not
  touch core/store/media crates.

## Evidence / Follow-up

- Pending: `cargo fetch` on a networked machine, then confirm
  `rg -n 'name = "iced"' Cargo.lock`, record the version, and update this ADR
  status to Accepted.
- TD-012 then confirms the exact feature names and API signatures in the
  resolved crate before feature flags are tightened.
