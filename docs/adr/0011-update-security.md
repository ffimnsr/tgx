# ADR 0011 — Update Security Policy

## Status

Accepted (Phase 10, TD-307).

## Context

The desktop app is distributed as release artifacts from CI. There is no
in-app updater in the current scope, and shipping an unsigned or self-updating
channel would create a supply-chain risk.

## Decision

- No unsigned auto-update. The application does not download or execute update
  payloads at runtime.
- Releases are built by CI from tagged commits and published with SHA-256
  checksums alongside archives (`release.yml`).
- If an updater is added later, it must:
  1. Verify a signed manifest (minimum Ed25519 or platform code-signing
     equivalent) before downloading.
  2. Verify artifact SHA-256 and platform signature before installation.
  3. Fail closed on missing, expired, or invalid signatures.
  4. Use HTTPS with certificate validation and explicit user consent.
- Platform signing/notarization steps are documented in
  `docs/RELEASE.md` and `docs/phase-11/manual-matrix.md`; unsigned builds are
  development artifacts only.
- The release checklist and ADR must agree; changing this policy requires a new
  ADR.

## Consequences

- Users update manually by installing a newer signed/checksummed release.
- CI release assets always include checksums; publishing without a checksum is
  a release blocker.
