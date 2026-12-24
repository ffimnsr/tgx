# tgx — Release Process

## Versioning and tagging (TD-350)

- Follow SemVer; keep all workspace crate versions aligned with the
  `tgx-cli` package version in `crates/tgx-cli/Cargo.toml`.
- Update `CHANGELOG.md`, run the full check suite, commit, then create a signed
  or annotated tag `vX.Y.Z`.
- Release workflows derive the artifact version from the tag and embed the
  commit in desktop build metadata (`crates/tgx-desktop/build.rs`).

## Pre-release checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --quiet --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --locked
cargo deny check
```

CI runs the same checks across Linux/macOS/Windows (`.github/workflows/ci.yml`).

## Artifacts and packaging (TD-351..353, TD-356)

- Linux: `scripts/package-linux.sh` stages the binary, `.desktop` entry, SVG
  icon, README, LICENSE, and checksum into a tar.gz. Install metadata lives in
  `packaging/linux/`.
- macOS: `scripts/package-macos.sh` creates `tgx.app` from
  `packaging/macos/Info.plist`, optionally signs with `codesign`, and zips it.
  Notarization (`notarytool`) requires Apple credentials; see the script header
  and manual matrix.
- Windows: `scripts/package-windows.ps1` creates a portable zip; optional WiX
  installer source is in `packaging/windows/tgx.wxs` (requires WiX Toolset and
  a signing certificate).
- Release workflow builds target binaries, invokes platform packaging where
  available, writes `.sha256` files, and uploads artifacts/checksums to GitHub
  Releases.

## Signing and notarization

- Linux: checksum is published; distro packaging may add signatures.
- macOS: set `MACOS_SIGN_IDENTITY` and `APPLE_ID`/`APPLE_TEAM_ID`/
  `APPLE_APP_PASSWORD` secrets for signing/notarization; without them the build
  is an unsigned development artifact.
- Windows: set `WINDOWS_CERT_PFX`/`WINDOWS_CERT_PASSWORD` for Authenticode
  signing; without them the portable zip is unsigned and must be treated as a
  development artifact.

## Update security (TD-307)

No unsigned auto-update. See `docs/adr/0011-update-security.md`; any future
updater must verify a signed manifest and artifact hashes before installation.

## Dependency policy (TD-306)

- CI runs `EmbarkStudios/cargo-deny-action` with `deny.toml`.
- Disallowed advisories, licenses, wildcard dependencies, unknown registries, or
  git sources fail the gate.
- Update process: review `cargo deny check` output, upgrade/patch dependencies
  in `Cargo.lock`, rerun tests and the dependency gate, and record notable
  license/security changes in `CHANGELOG.md`. Do not ignore advisories without a
  dated comment and follow-up issue.

## Release checklist

See `docs/RELEASE_CHECKLIST.md` and `docs/phase-11/manual-matrix.md`.
