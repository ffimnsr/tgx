# Phase 0 — Auth Login Spike (`AppClient` outside CLI)

- **Phase:** 0 (TD-003)
- **Harness:** `crates/tgx-cli/src/bin/phase0_login.rs`
- **Result:** harness implemented, compile-checked, and unit-tested; the
  interactive/live Telegram smoke run requires an operator API ID/hash and test
  account.

## What it exercises

The harness uses `tgx::auth::build_client` directly instead of `cmd_login`:

1. reads `TGX_API_ID`, `TGX_API_HASH`, `TGX_SESSION_PATH`,
   `TGX_PHONE`, optional `TGX_CODE`, optional `TGX_PASSWORD`;
2. builds `AppClient` with `SessionOptions::default()` (session lock + SQLite
   session persistence);
3. reports already-authorized sessions via `is_authorized` + `get_me`;
4. requests a login code with `request_login_code`;
5. signs in with `sign_in`;
6. handles `SignInError::PasswordRequired(PasswordToken)` by calling
   `check_password` with `TGX_PASSWORD` and reporting the 2FA hint;
7. maps `SignUpRequired` to the explicit official-client limitation;
8. re-checks authorization and prints the signed-in user without printing the
   API hash, phone, code, or password.

## Error reporting

- Missing/invalid env vars fail before any network call with a short usage
  error and non-zero exit.
- `SignInError::InvalidCode`, `Expired`, `PasswordRequired`, `SignUpRequired`
  are reported as distinct user-facing cases.
- Secret values are never printed; errors include operation context only.
- Session path is printed only after success or existing authorization.

## Gate status

- **Implemented:** harness compiles; env-validation/parse unit tests pass.
- **Live smoke command:** set `TGX_API_ID`, `TGX_API_HASH`, `TGX_SESSION_PATH`
  (and phone/code/password for first login), then run
  `cargo run --bin phase0_login`.
- **Environment note:** no Telegram test account credentials are stored in the
  repository, so live credential entry remains an operator manual step, not a
  code blocker.
