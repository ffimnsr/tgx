# Phase 4 — Boot and Auth UI

`crates/tgx-desktop` owns the deterministic boot/auth state machine and view
models. The `iced` rendering layer and `fluent-bundle` loader are deferred
because neither crate is present in the offline workspace cache (Phase 0
TD-001 remains open); no network fetch is available in this environment. The
state machine, validation, message keys, runtime wiring, and headless tests are
complete so the rendering layer can be added without changing auth behaviour.

## Screens and transitions

- `App::new_booting` starts in `Screen::Boot`; `complete_boot` loads
  `config.toml` and transitions to:
  - `Screen::Config` when credentials are missing or invalid;
  - `Screen::Main` (auto-login) when config exists, an active local account
    exists, and the runtime reports authorized;
  - `Screen::Intro` otherwise.
- `ConfigForm` validates positive API ID and 32-hex API hash, writes a
  compatible `config.toml` via `tgx_core::config::write_config`, and keeps
  invalid input inline with a `MessageKey`.
- `IntroState` holds language/theme quick settings persisted atomically in
  `ui-settings.json` next to `config.toml`. Phone login and deferred QR entry
  are exposed; QR returns `qr-deferred` and keeps phone fallback available.
- `AuthFlow` implements phone -> code -> password, plus explicit deferred
  sign-up/email/QR states. Phone input normalizes to E.164 with a country
  picker; existing local accounts matching the normalized phone are detected
  and can be switched to.
- Code input auto-submits at `CODE_LENGTH = 5`, accepts sanitized paste input,
  exposes resend/call affordances, maps invalid/expired/flood/offline errors,
  and ticks a flood countdown.
- Password input is masked (`password_masked = true`), shows the 2FA hint,
  clears immediately on submit, maps wrong-password/flood errors, and retries.
- Sign-up returns the explicit unsupported state; required-email is documented
  as deferred and never shown as a dead end; QR is deferred per ADR 0005.
- Back/cancel clears busy flags, request ids, code, password, errors, and
  flood state; the caller receives `Command::CancelAuth` when a request was in
  flight.
- Login completion persists the account through the store actor, activates it,
  requests `LoadSelf`, and transitions to `Main`. Session revocation transitions
  back to auth with `session-revoked` copy without deleting store data.
- Logout is confirmation-gated: cancel is a no-op; confirm sends
  `LogoutAccount`, shuts down the runtime (releasing the session lock), clears
  the session file, and optionally removes the account record when clear-local
  data is selected.

## Localization and accessibility

- Every user-facing auth label/error is a `MessageKey`; `locales/en/auth.ftl`
  contains an entry for every key. Unknown locales fall back to English, and
  plural count messages are covered by tests.
- View models expose focus order, labels, keyboard submit/back handling,
  code paste, and IME-safe digit sanitization. `AccessibilityChecklist` passes
  for phone, code, password, and sign-up screens.

## Tests

`crates/tgx-desktop/tests/auth_flow.rs` covers boot/config, phone validation
and existing-account switch, code auto-submit/paste/error mapping/flood,
password masking/retry, signup/email/QR deferrals, back/cancel cleanup,
session-revoked retention, logout confirmation/clear-data, keyboard
accessibility, and fake-runtime flows for happy path, 2FA, wrong code retry,
flood, offline, sign-up unsupported, and cancellation.
