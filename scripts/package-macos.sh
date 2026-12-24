#!/usr/bin/env bash
# Build a macOS .app bundle (and zip + checksum). Run on macOS for signing and
# notarization; unsigned artifacts are development builds only.
#
# Optional environment:
#   MACOS_SIGN_IDENTITY="Developer ID Application: ..."
#   APPLE_ID / APPLE_TEAM_ID / APPLE_APP_PASSWORD for notarytool submission.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep '^version = ' crates/tgx-cli/Cargo.toml | head -n1 | cut -d '"' -f2)"
TARGET="${TARGET:-$(uname -m)-apple-darwin}"
BIN="${BIN:-target/release/tgx}"
if [[ ! -x "$BIN" && -x "target/${TARGET}/release/tgx" ]]; then
  BIN="target/${TARGET}/release/tgx"
fi
if [[ ! -x "$BIN" ]]; then
  echo "missing release binary: $BIN (run cargo build --release -p tgx-cli --bin tgx)" >&2
  exit 1
fi

STAGE="dist/tgx-${VERSION}-macos-${TARGET}"
APP="$STAGE/tgx.app"
rm -rf "$STAGE"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/tgx"
chmod 0755 "$APP/Contents/MacOS/tgx"
sed "s/@VERSION@/${VERSION}/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
if [[ -f packaging/macos/tgx.icns ]]; then
  cp packaging/macos/tgx.icns "$APP/Contents/Resources/tgx.icns"
fi
cp README.md CHANGELOG.md LICENSE "$APP/Contents/Resources/"

if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --sign "$MACOS_SIGN_IDENTITY" "$APP"
  if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
    ditto -c -k --keepParent "$APP" "$STAGE/tgx-notarize.zip"
    xcrun notarytool submit "$STAGE/tgx-notarize.zip" \
      --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait
    xcrun stapler staple "$APP"
    rm -f "$STAGE/tgx-notarize.zip"
  fi
fi

mkdir -p dist
ditto -c -k --keepParent "$APP" "dist/tgx-${VERSION}-macos-${TARGET}.zip"
(cd dist && shasum -a 256 "tgx-${VERSION}-macos-${TARGET}.zip" > "tgx-${VERSION}-macos-${TARGET}.zip.sha256")
echo "packaged dist/tgx-${VERSION}-macos-${TARGET}.zip"
