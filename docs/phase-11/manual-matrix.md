# Phase 11 — Beta Manual Matrix

Environment used for this pass: offline Linux host (no macOS/Windows runners,
no Apple/Windows signing credentials, no live Telegram network).

| Area | Linux | macOS | Windows | Notes |
|------|-------|-------|---------|-------|
| Workspace fmt/check/clippy/tests/doc | Pass (offline) | CI matrix configured | CI matrix configured | Local validation commands recorded in final summary |
| CLI build (`tgx --version`, `--help`) | Pass | CI build configured | CI build configured | Release profile enabled |
| Linux package script | Pass (staged tar.gz + sha256) | n/a | n/a | `packaging/linux/tgx.desktop`, SVG icon, `x-scheme-handler/tg` |
| macOS `.app` bundle script | n/a | Script + `Info.plist` added; signing/notarization requires macOS + credentials | n/a | Unsigned dev artifact only; see `scripts/package-macos.sh` |
| Windows portable/WiX packaging | n/a | n/a | Portable script + WiX source added; signing requires Windows + cert | Unsigned dev artifact only |
| Dependency audit gate | `deny.toml` + CI cargo-deny configured | CI | CI | `cargo deny` binary not installed on offline host; CI gate is authoritative |
| Desktop flows | Pass (headless fake backend/store/runtime tests; iced shell binary smoke-launched on Wayland host) | Same headless code | Same headless code | `iced` shell + virtual list prototype added (TD-001/005); OS adapters deferred (ADR 0009) |
| Passcode lock/encryption | Pass | Same headless code | Same headless code | Session/store DB not encrypted (ADR 0010) |
| Multi-account switch/removal | Pass | Same headless code | Same headless code | Session files/locks cleaned on removal |
| Search local/global/in-chat | Pass | Same headless code | Same headless code | Fake backend + store search |
| Deep links/URL scheme | Headless parser pass; Linux desktop entry registers `tg` | `Info.plist` URL scheme | WiX `tg` ProgId | Live OS forwarding deferred to platform adapters |
| Live Telegram login/session | Harness implemented; live smoke needs operator credentials | Not exercised | Not exercised | Fake backend integration + `phase0_login` harness |
| Signing/notarization | Checksum only | Requires Apple credentials | Requires Authenticode cert | Documented in `docs/RELEASE.md` |

## Sign-off

Headless, packaging metadata/scripts, CI matrix, dependency policy, and release
docs are complete for this environment. Live OS-specific launch/signing checks
are explicitly listed as residual verification items because this host cannot
run macOS/Windows or access signing credentials; CI and release workflows carry
the same commands for those platforms.
