# ADR 0003: Design Tokens and Fluent Localization

- **Status:** Accepted
- **Date:** 2026-12-20
- **Phase:** 0 (TD-010)
- **Deciders:** tgx-desktop maintainers

## Context

The desktop UI must support light/dark/system themes, consistent spacing and
typography, live language switching, English fallback, and RTL layouts without
hardcoded dimensions or concatenated strings scattered through views. The plan
names Fluent (`.ftl`) with `unic-langid` and token categories in `theme.rs`.

## Decision

### Design tokens

Define token structs in `tgx-desktop/src/theme.rs`; views reference tokens and
must not hardcode dimensions where a token exists.

Categories:

- **Palette:** window background, surface, elevated surface, border, primary
  text, secondary/muted text, accent, accent-hover, selection, link, danger,
  warning, success, bubble-in, bubble-out, bubble-in-text, bubble-out-text,
  wallpaper overlay.
- **Spacing scale:** 4, 8, 12, 16, 24 px; component padding uses the
  scale.
- **Radii:** none, small (4), medium (8), large (12), pill.
- **Typography:** body, UI label, caption, title, mono; font weights and line
  heights; message text uses body.
- **Control metrics:** heights for buttons/inputs/composer rows, chat-list row
  and avatar sizes, message media thumbnail sizes, icon sizes, focus-ring
  width.
- **Motion:** fast/base/slow durations; reduced-motion mode sets non-essential
  durations to zero.

Theme modes:

- `Light`, `Dark`, `System`; `System` resolves from OS appearance and reacts
  to live OS theme events from the runtime/platform layer.
- Theme switch updates the token palette without restart.
- Optional accent color and chat wallpaper are settings, with safe defaults.
- Deterministic avatar fallback derives a token palette color from peer id.

### Localization with Fluent

- Use `fluent-bundle` with `unic-langid` and `fluent-langneg` (if needed for
  negotiation); English (`en`) is the fallback bundler and always loaded.
- Locale fallback chain: `xx-YY` -> `xx` -> `en`; missing message falls back
  to `en`, then to a visible key marker in debug builds.
- All user-facing strings live in `.ftl` files; no concatenated sentences and
  no string formatting in view code. Use Fluent variables, plural, and select.
- Server error codes remain separate from translated text: map stable codes to
  Fluent keys with a generic fallback plus expandable raw details.
- Language switch is live and persists globally; per-account language can be
  added later without changing keys.
- RTL: layout direction is a token/state derived from locale; mirror row
  direction, alignment, and directional icons where needed. Maintain a
  pseudo-RTL locale (`qps-ploc`/`ar` smoke) for layout tests.
- Diagnostics and logs never pass user message text through localization
  formatting; logs stay redacted.

## Consequences

- Views depend on `Theme`/token structs rather than raw colors or spacing.
- Fluent keys are the contract between state/view code and translators.
- Accessibility and RTL checks become explicit review/test items rather than
  afterthoughts.
