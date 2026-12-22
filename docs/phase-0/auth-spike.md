# Phase 0 — Auth Login Spike (`AppClient` outside CLI)

- **Phase:** 0 (TD-003)
- **Harness:** `src/bin/phase0_login.rs`
- **Result:** harness implemented and compile-checked offline; live sign-in
  remains **blocked** in this environment (no network/test account).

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

- **Implemented:** harness compiles and env-validation/unit tests pass.
- **Not yet proven:** live phone + code + 2FA sign-in and session reopen with a
  real Telegram test account.
- **Blocker:** this host has no DNS/network to Telegram and no test credentials.
  Re-run the harness with a test account on a networked machine; capture a
  redacted transcript and then tick TD-003.
