# Phase 9 — Settings, i18n, Notifications, Links

## Delivered

- **Settings framework (`settings/`)**: 8-section registry, row registry,
  case-insensitive section/row search, and bounded navigation history.
- **Account/profile (`settings/profile.rs`, `settings_shell.rs`)**: first/last
  name and bio editor with validation, `Command::UpdateProfile`, live
  `Event::SelfUpdated` reconciliation, and hidden unsupported username field.
- **Appearance (`settings/appearance.rs`, `theme.rs`)**: live theme mode,
  accent, wallpaper, and clamped font scale (75–150%) applied to `ThemeState`
  palette and persisted.
- **Notifications (`notifications.rs`)**: settings (enable/preview/sound/mute),
  active-chat suppression, chat mute suppression, grouping counters,
  click-to-focus, fake backend, and preview. OS adapter is deferred with no
  dead UI; see ADR 0009.
- **Privacy/security**: session list (`LoadSessions`/`SessionListUpdated`),
  terminate-other-session confirmation (`TerminateSession`), and local passcode
  entry point (state only; actual lock lands in Phase 10 TD-302/TD-303).
- **Data/storage**: cache limit, download directory, retention days, clear-cache
  and usage integration through `StoreHandle::{clear_cache, enforce_cache_limit,
  media_cache_usage}` and `App::{clear_media_cache, enforce_media_cache_limit,
  media_cache_usage}`.
- **Language (`i18n.rs`)**: `LocaleCatalog` loads embedded English FTL, supports
  live pseudo-locale (`en-XA`) switching and on-disk FTL reload, persists locale,
  and validates key completeness/unused keys/plural forms.
- **About (`about.rs`)**: package version, links, log location, MIT/license
  summary, and known limitations.
- **Toasts (`toast.rs`)**: bounded queue, timed expiry, dismissal, and actions.
- **Deep links (`deep_links.rs`, `platform.rs`)**: safe `tg://`/`t.me` parsing
  for resolve/openmessage/join, external URL confirmation, unsafe/unsupported
  rejection, OS registration descriptors, and single-instance argument
  forwarding.
- **Platform boundaries (`platform.rs`)**: fake file dialog and clipboard with
  App wiring for pick/save/copy/paste; real OS adapters deferred with docs and
  manual checks (ADR 0009).
- **Persistence (`app.rs` `QuickSettings`)**: appearance, notifications, and
  storage sections round-trip across restart.

## Validation

- `cargo test --quiet -p tgx-desktop --lib settings:: --offline`
- `cargo test --quiet -p tgx-desktop --test settings --offline`
- `cargo test --quiet -p tgx-desktop --lib locale_tests --offline`
- `cargo test --quiet -p tgx-desktop --lib notifications:: --offline`
- `cargo test --quiet -p tgx-desktop --lib deep_links:: --offline`
- Full workspace fmt/clippy/test/doc checks recorded in the phase summary.

## Deferred / boundaries

- Proxy/network settings: deferred until grammers capability support exists
  (TD-258, TD-413). The Network section shows an explanatory read-only row.
- Tray icon/unread badge: deferred (TD-261).
- Native `notify-rust`, `rfd`, and `arboard` adapters: deferred offline; fake
  implementations and platform descriptors cover headless tests/manual checks.
- OS URL-scheme registration and single-instance forwarding: metadata and pure
  parser/forwarder delivered; installer/desktop-entry wiring is packaging work
  (TD-264/TD-351–TD-353).
