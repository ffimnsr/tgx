# ADR 0005: Defer QR Login and Sign-Up

## Status

Superseded for QR Login (TD-400) and Required-Email Verification (TD-401). Account sign-up remains deferred to official clients.

## Context

The Phase 0 capability matrix marks QR login and account sign-up as requiring
raw TL flows that are not covered by grammers-client 0.9 high-level APIs. The
MVP prioritises the existing-account phone + code + 2FA path. The runtime
command contract still reserves `RequestQrLogin` and `SignUp` so a future
implementation can be added without changing the command/event boundary.

## Decision

- QR login is explicitly deferred for the MVP. `RequestQrLogin` returns
  `AuthFailed` with `ApiError::Unsupported` and the UI presents a clear
  explanation plus a fallback to phone login.
- Account sign-up is explicitly deferred. `SignUp` returns `AuthFailed` with
  `ApiError::Unsupported`; the UI explains that a new account must be created
  with an official Telegram client before logging in here.
- Required-email verification is deferred with sign-up because it is only
  reachable from the deferred sign-up path. No dead-end email screen is shown.

## Consequences

- Phase 3/4 tests assert the unsupported paths explicitly rather than leaving
  dead buttons or network calls.
- Post-MVP follow-ups TD-400 (QR) and TD-401 (required email) remain open.
- Adding QR later means implementing raw TL token/poll/expiry handling in
  `tgx-core::api::raw_tl` and replacing the unsupported branch with token,
  refresh, timeout, success, and cancel tests.
