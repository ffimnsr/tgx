# Phase 10 — Accessibility Audit

## Checklist (TD-318)

| Area | Status | Evidence / notes |
|------|--------|------------------|
| Keyboard navigation | Pass (headless) | Auth focus order and shortcuts (`auth.rs`, `shortcuts.rs`); history keyboard navigation (`message_list/accessibility.rs`); overlays trap focus and close LIFO (`overlay.rs`) |
| Focus order and labels | Pass | Auth `focus_order()` and `accessibility_checklist()`; history focus order rebuilds after deletion and labels every message |
| Contrast | Pass | `theme.rs` exposes `contrast_ratio` and `ThemePalette::contrast_ok`; light/dark primary/secondary text, accent, and status colors meet 4.5:1 / 3:1 thresholds in tests |
| Scaling | Pass | Font scale clamps 75–150% and scales body/title/mono tokens (`theme.rs`, `settings/appearance.rs`) |
| Reduced motion | Pass (state) | `ThemeState::reduced_motion` and appearance persistence; animations are deferred with the `iced` rendering layer (TD-001), so consumers must honor the flag |
| RTL | Pass (state) | `ThemeState::right_to_left` / `text_direction()` (`TextDirection::{Ltr, Rtl}`) and appearance persistence; future `iced` layout must mirror spacing/direction |
| Screen-reader labels | Pass (headless) | Message history labels, auth focus labels, button/action message keys; live `iced` semantics deferred with renderer |
| Error announcements | Pass | Errors surface through toast/banner/settings status and auth error keys |

## Tests

- `theme::tests` and `phase10.rs` verify contrast thresholds, RTL direction,
  reduced-motion state, and font scaling.
- `message_list::accessibility::tests` verify keyboard-only history checklist.
- `auth` unit tests verify focus order and labels.
- `overlay.rs` tests verify focus trapping and escape/close behavior.

## Known limitations / follow-ups

- Actual rendered widget semantics, screen-reader bridge, focus rings, and
  reduced-motion animation behavior require the `iced` renderer (TD-001); they
  are represented in headless state now and must be wired when the renderer is
  enabled.
- Contrast audit covers palette tokens, not custom wallpaper overlays; custom
  wallpapers should be dimmed by the future renderer to preserve contrast.
