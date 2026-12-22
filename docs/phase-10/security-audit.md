# Phase 10 — Security Audit and Hardening

## Scope and threat model

Assets: Telegram sessions, account data, message content, local settings,
passcode, media cache, downloaded files, deep links, logs.

Threats considered: local file disclosure, untrusted filenames/paths, unsafe
URL schemes, malicious media headers, log leakage, dependency supply chain,
unsigned updates, cross-account data leaks, orphaned files/tasks on logout or
account removal.

## Implemented controls

| Area | Control | Evidence |
|------|---------|----------|
| Passcode lock | Argon2id + XChaCha20-Poly1305; verifier, encrypted settings/cache envelopes; failed-attempt lockout; idle/minimize/restart lock | `crypto.rs`, `passcode.rs`, `passcode_shell.rs`, `phase10.rs` tests |
| Session DB limitation | Session/store DB encryption is not claimed; documented in ADR 0010 and known limitations | `docs/adr/0010-passcode-lock.md`, `about.rs` |
| Logs/errors | Runtime tracing redaction test rejects phone/code/password/message text; passcode/cipher `Debug` redacted; desktop modules avoid tracing secrets | `runtime/tests/tracing_redaction.rs`, `phase10.rs` redaction checks |
| Untrusted input | Filename sanitization rejects traversal/reserved/NUL; deep links reject unsafe schemes/control chars/traversal; media blocks executables and validates MIME/header/dimension/pixel limits | `tgx-core/src/filename.rs`, `deep_links.rs`, `media/security.rs`, `phase10.rs` |
| Cache/logout scopes | Clear cache removes only cache tables/files; logout-delete removes account/session/local data/cache with confirmation; logout-keep preserves account data | `security_shell.rs`, `app.rs::confirm_logout`, `phase10.rs` |
| Multi-account isolation | Per-account runtime/store/session lock; switching resets main state and banner; removal shuts down runtime and deletes session files; local-data cleanup scoped before shutdown | `accounts_shell.rs`, `runtime/accounts.rs`, `phase10.rs` |
| Update security | No unsigned auto-update; checksummed CI artifacts; future updater requires signed manifest/hash | `docs/adr/0011-update-security.md`, `docs/RELEASE.md` |
| Dependency policy | `deny.toml` + cargo-deny CI gate for advisories, licenses, bans, sources; update process documented | `.github/workflows/ci.yml`, `deny.toml`, `docs/RELEASE.md` |
| Folder editing | Deferred explicitly; `UpdateFolderFilter` returns unsupported | `docs/adr/0012-folder-management-deferred.md` |

## Audit checklist (TD-304/305/306/307/308/309)

- [x] No hardcoded secrets/tokens in desktop or new store/runtime paths.
- [x] No `println!`/`tracing::` of passcodes, message content, or phone numbers in desktop modules; runtime redaction test passes.
- [x] Path traversal, Windows reserved names, NUL names, unsafe URL schemes, executable MIME, malformed/large images tested.
- [x] Passcode-derived encryption uses vetted crates (`argon2`, `chacha20poly1305`), random salts, separate AAD domains, redacted Debug.
- [x] Clear-cache and logout-delete confirmations tested for accurate scope.
- [x] Account removal cancels/shorts runtime tasks via shutdown, removes session/lock files, and clears selected local data/cache.
- [x] Dependency policy gate configured in CI with documented update process.
- [x] Update policy ADR and release checklist agree (no unsigned auto-update).
- [x] Threat-model review completed; residual risks recorded below.

## Residual risks / filed follow-ups

- Session DB and SQLite store are not encrypted by the passcode (ADR 0010; TD-303/TD-309).
- Passcode recovery is destructive to encrypted settings/cache (delete `passcode.json`); local store DB remains (documented in ADR 0010 and troubleshooting docs).
- The `iced` shell was added in Phase 0 (TD-001); OS adapters and Fluent bundle loading remain deferred (ADR 0009), so OS-level boundary checks still rely on headless state boundaries.
- Folder editing deferred (TD-312, ADR 0012).
- Platform code signing/notarization requires release credentials and clean OS hosts; see manual matrix and release checklist.
- Future updater must follow ADR 0011 before shipping.

## Sign-off

Security review completed for headless/runtime/store scope. Residual platform and
rendering risks are documented and tracked; no unmitigated secret-leak or path
traversal issue found in the audited code paths.
