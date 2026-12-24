#!/usr/bin/env bash
# Package a Linux release archive with desktop entry, icon, docs, and checksum.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep '^version = ' crates/tgx-cli/Cargo.toml | head -n1 | cut -d '"' -f2)"
TARGET="${TARGET:-x86_64-unknown-linux-gnu}"
BIN="${BIN:-target/release/tgx}"
if [[ ! -x "$BIN" && -x "target/${TARGET}/release/tgx" ]]; then
  BIN="target/${TARGET}/release/tgx"
fi
if [[ ! -x "$BIN" ]]; then
  echo "missing release binary: $BIN (run cargo build --release -p tgx-cli --bin tgx)" >&2
  exit 1
fi

STAGE="dist/tgx-${VERSION}-linux-${TARGET}"
rm -rf "$STAGE"
mkdir -p "$STAGE/usr/bin" "$STAGE/usr/share/applications" "$STAGE/usr/share/icons/hicolor/scalable/apps" "$STAGE/usr/share/doc/tgx"
cp "$BIN" "$STAGE/usr/bin/tgx"
chmod 0755 "$STAGE/usr/bin/tgx"
cp packaging/linux/tgx.desktop "$STAGE/usr/share/applications/tgx.desktop"
cp packaging/linux/tgx.svg "$STAGE/usr/share/icons/hicolor/scalable/apps/tgx.svg"
cp README.md CHANGELOG.md LICENSE "$STAGE/usr/share/doc/tgx/"
cat > "$STAGE/INSTALL.md" <<'EOF'
# tgx Linux package

Install files:

```bash
sudo cp -r usr/* /usr/
sudo update-desktop-database /usr/share/applications
sudo gtk-update-icon-cache -f /usr/share/icons/hicolor 2>/dev/null || true
```

The desktop entry registers `x-scheme-handler/tg` for `tg://` links.
EOF

mkdir -p dist
tar -C "$STAGE" -czf "dist/tgx-${VERSION}-linux-${TARGET}.tar.gz" .
if command -v sha256sum >/dev/null 2>&1; then
  (cd dist && sha256sum "tgx-${VERSION}-linux-${TARGET}.tar.gz" > "tgx-${VERSION}-linux-${TARGET}.tar.gz.sha256")
else
  (cd dist && shasum -a 256 "tgx-${VERSION}-linux-${TARGET}.tar.gz" > "tgx-${VERSION}-linux-${TARGET}.tar.gz.sha256")
fi
echo "packaged dist/tgx-${VERSION}-linux-${TARGET}.tar.gz"
