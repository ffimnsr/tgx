# Phase 0 — Security Threat Model

- **Phase:** 0 (TD-009)
- **Scope:** `tgx-desktop` credentials, sessions, local cache, media, logs, and
  optional passcode lock.
- **Assumption:** protects against casual local inspection, accidental log
  leakage, malicious message content, path traversal, and unsafe
  auto-open/auto-execute. It is **not** a defense against a compromised OS,
  kernel, or memory-reading attacker.

## Assets

| Asset | Where it lives | Why it matters |
|---|---|---|
| Telegram API ID/hash | `config.toml`, env | account API credential |
| Session DB + auth keys | grammers `SqliteSession` file | full account access if stolen |
| Phone, login code, 2FA password, email code | memory / UI input only | account takeover |
| Message text, entities, media metadata | SQLite cache, memory | private user data |
| Drafts, settings, contacts/peers | SQLite/JSON settings | private user data |
| Media cache / downloaded files | cache/download dirs | private user data |
| Logs / crash diagnostics | optional log file/stderr | accidental secret/content leakage |
| Passcode key / encrypted store key | memory, optional OS storage | protects app-owned cache/settings |

## Trust boundaries

1. **User/UI -> app state:** all text, clipboard, drag/drop, deep links, and
   imported files are untrusted input.
2. **App -> runtime actors:** iced update loop sends typed commands; protocol
   tokens (`LoginToken`, password token, code hash) stay in actors, never in UI
   state or logs.
3. **Runtime -> Telegram:** grammers owns TLS/MTProto; no certificate-check
   disabling; enforce timeouts, flood-wait pacing, and bounded retries.
4. **Store -> filesystem:** SQLite/cache/settings paths are app-owned; POSIX
   directory mode `0700`, file mode `0600` where supported; session lock is the
   single-writer guard.
5. **Media -> filesystem/OS:** decoded bytes and downloaded files are untrusted;
   path sanitization, decode limits, no auto-execute/auto-open.
6. **Platform edges:** clipboard, notifications, deep links, tray, file picker
   cross into OS-controlled surfaces; validate schemes/hosts and hide previews
   when locked.
7. **Logs/metrics:** only redacted diagnostics leave the process; no remote
   telemetry by default.

## Threats and controls

| Threat | Controls | Verification |
|---|---|---|
| Local reader steals API hash/session/cache | `0600` config/session/DB, `0700` dirs; never display API hash after entry; optional passcode encryption for app-owned data; document OS disk-encryption limits | permission tests, session lock tests |
| Logs leak secrets/content | `tracing` spans include account/request IDs + operation only; redact API hash, phone, code, password, tokens, session keys, message text, file content, tokens in URLs; no debug-print of protocol structs | redaction unit tests, log review |
| Malicious message content (HTML/markup/links) | render text/entities as data; no markup execution; allowlist URL schemes (`https`, `tg`, `t.me` hosts as applicable); reject/ignore unsafe schemes | entity/link parser tests |
| Path traversal / bad filenames | reuse `tgx` sanitizer; reject `..`, separators, NUL, Windows reserved names, absolute paths; enforce destination root; collision policy | traversal/collision tests |
| Decompression bombs / bad media | image dimension and pixel caps; decode off UI thread in `tgx-media`; bounded caches; streaming chunks; isolate decode failures | decode-limit tests, malformed media fixtures |
| Unsafe auto-open/execute | never execute files; no auto-open after download; `Open` runs only on explicit user action after showing type/size | UI/state tests |
| Untrusted deep links | parse `t.me`/`tg://`; validate host/scheme and route to in-app handlers; unknown links open externally only after confirmation | link parsing tests |
| Flood waits / retry storms | honor `FLOOD_WAIT_x` exactly; show countdown; no early retry; bounded jittered backoff for transient failures; no retry for auth/permission/validation/not-found | retry/flood tests |
| Session revocation/reconnect loops | on `SESSION_REVOKED`/`AUTH_KEY_UNREGISTERED` clear stale secondary DC keys, stop reconnect loop, require re-login; never silently delete local data | client lifecycle tests |
| Passcode data loss / bad crypto | Argon2id + vetted AEAD; encrypt only app-owned cache/settings; clear recovery/reset UX; never invent crypto; do not claim grammers session DB encryption unless implemented | ADR + recovery tests |
| Account cross-leak | per-account dirs, store keys include `account_id`, handles scoped to account; logout/cache-clear explicit | multi-account isolation tests |
| Supply-chain risk | committed `Cargo.lock`; `cargo audit`/`cargo deny` in CI; license review; minimal deps | CI audit/deny jobs |
| Sensitive notifications | preview setting; lock screen hides content; defaults conservative | notification settings tests |
| Clipboard/file-drop leakage | explicit paste/drop handling; no logging contents; clear copied image/text only on user action | behavior/manual checks |

## Passcode decision boundary

- Phase 0 accepts Argon2id + AEAD (for example `argon2` +
  `chacha20poly1305`) for app-owned cache/settings as the beta-gate design.
- OS keyring may be used as an optional unlock seam where available.
- Grammers session DB protection relies on file permissions/OS disk encryption
  unless a separate encryption design is verified; the product must not claim
  otherwise.

## Residual risks (accepted for MVP)

- Compromised OS/user account or process memory reader can access decrypted
  data and keys.
- Telegram server/MTProto trust assumptions remain with grammers/Telegram.
- Downloads opened by the OS may be handled by unsafe external applications.
- Native platform integrations (notifications, clipboard, tray, file dialogs)
  depend on OS/DE behavior and need per-platform manual validation.
- No live network/account was available in this offline Phase 0 session;
  redaction/live tests must run before beta.

## Required test hooks (land in later phases)

- Redaction tests for logs/error display.
- Path traversal, Windows reserved name, and collision tests.
- Session lock and stale-lock tests.
- Malformed entity/link and image decode-limit fixtures.
- Account isolation and logout/cache-clear tests.
