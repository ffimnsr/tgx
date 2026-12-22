# ADR 0010 — Local Passcode Lock and App-Owned Encryption

## Status

Accepted (Phase 10, TD-302/TD-303).

## Context

The desktop app needs a local passcode gate with idle lock, minimize lock, and
restart lock, plus encryption of app-owned settings and media cache. The
Telegram session database is owned by `grammers-session` and the SQLite store is
separate; encrypting both without changing the protocol/session boundary would
require invasive storage changes.

## Decision

- Use `argon2` 0.5 with Argon2id (19 MiB, 2 iterations, 1 lane) and a random
  16-byte salt to derive a 32-byte key from the passcode.
- Store only a salt, an Argon2id verifier tag, and encrypted verifier in
  `passcode.json`; never persist the passcode or derived key.
- Use XChaCha20-Poly1305 (`chacha20poly1305` 0.10) with distinct associated data
  for the passcode verifier, encrypted UI settings envelope (`TGXE1`), and
  media cache payloads.
- Keep a failed-attempt counter with a timed lockout (5 failures, 30 seconds)
  and require a valid unlock before enabling/disabling the passcode.
- Lock automatically after the configured idle timeout, on window minimize, and
  on boot when a passcode is configured.
- Encrypt `ui-settings.json` when a passcode is configured; decrypt after unlock
  and re-save plaintext after disabling. Clear encrypted media cache files when
  disabling because they are no longer decryptable.
- Do not claim the SQLite store or `grammers` session DB are encrypted by the
  passcode. This is a documented limitation (TD-303, TD-309); use full-disk
  encryption or an OS keyring for at-rest protection of those files.

## Consequences

- App-owned settings and media cache are protected at rest when the passcode is
  enabled.
- Forgetting the passcode requires deleting `passcode.json` and the encrypted
  settings/cache files; local chat history remains in the store DB (documented
  recovery limitation).
- Argon2id parameters are centralized in `crypto.rs` so future upgrades can
  version the envelope without breaking stored records.
- `PasscodeState` and cipher types use redacted `Debug` implementations so
  passcodes, derived keys, and entry buffers do not leak through logs.
