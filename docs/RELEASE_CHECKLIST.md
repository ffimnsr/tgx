# tgx — 1.0 / Beta Release Checklist

## MVP and beta gates

- [x] Phase 1–9 implemented and ticked in `ISSUES.md`.
- [x] Phase 10 search, multi-account, passcode, hardening, performance,
      accessibility, and flake audit implemented and ticked.
- [x] Phase 11 versioning, packaging metadata/scripts, paths/migration docs,
      CI matrix, dependency policy, release docs, and user/developer docs.
- [x] Security review checklist recorded in
      `docs/phase-10/security-audit.md`; residual risks filed/documented.
- [x] `docs/adr/0011-update-security.md` and release docs agree: no unsigned
      auto-update.
- [x] Known limitations documented in About screen and docs (audio/video,
      tray/proxy/native adapters, iced renderer, folder editing, session DB
      passcode limitation).
- [x] `docs/PATHS.md` matches actual config/data/cache/session paths and lock
      behavior.
- [x] Manual matrix recorded in `docs/phase-11/manual-matrix.md`; platform
      signing/live launch residuals called out.

## Validation commands

Run before tagging:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --quiet --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --locked
cargo deny check
git diff --check
```

CI runs the same suite on Linux/macOS/Windows plus dependency policy.

## Packaging artifacts

- [x] Linux tar.gz includes binary, `.desktop`, SVG icon, README/CHANGELOG/LICENSE,
      install note, and `.sha256`.
- [x] macOS `.app` bundle script + `Info.plist` + URL scheme; optional signing
      and notarization commands documented.
- [x] Windows portable zip script + WiX installer source + URL scheme registry;
      optional signing documented.
- [x] Release workflow builds all targets, packages artifacts, publishes
      checksums, and uploads to GitHub Releases.

## Sign-off notes

- Signed macOS/Windows artifacts and live installs on clean macOS/Windows VMs
  require platform runners and signing credentials unavailable on the offline
  Linux host. These are release-engineering follow-ups, not code gaps; CI
  workflow definitions are in place.
- `cargo deny` and platform packaging scripts are wired into CI; Linux package
  script was exercised locally with a staged binary and checksum.
