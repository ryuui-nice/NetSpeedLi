#!/usr/bin/env bash
# NetSpeedLite build + packaging script (Linux/macOS cross-build host).
# Cross-compiles the Windows GUI exe and packs dist/netspeedlite-v<Version>-win-x64.zip.
# Usage: scripts/build-package.sh   (env: VERSION=1.0.0 TARGET=x86_64-pc-windows-gnu SKIP_TESTS=1)
set -euo pipefail

cd "$(dirname "$0")/.."
VERSION="${VERSION:-1.0.0}"
TARGET="${TARGET:-x86_64-pc-windows-gnu}"

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo not found. Install Rust via https://rustup.rs first." >&2
  exit 1
fi

if [ "${SKIP_TESTS:-0}" != "1" ]; then
  echo "== cargo test =="
  cargo test
fi

echo "== cargo build --release --target $TARGET =="
cargo build --release --target "$TARGET"

EXE="target/${TARGET}/release/netspeedlite.exe"
if [ ! -f "$EXE" ]; then
  echo "error: built exe not found: $EXE" >&2
  exit 1
fi

STAGE="dist/NetSpeedLite"
ZIP="dist/netspeedlite-v${VERSION}-win-x64.zip"
mkdir -p "$STAGE"
cp "$EXE" "$STAGE/netspeedlite.exe"
cp README.md "$STAGE/README.md"
rm -f "$ZIP"
if command -v zip >/dev/null 2>&1; then
  (cd dist && zip -r -q "../$ZIP" NetSpeedLite)
else
  (cd dist && python3 -m zipfile -c "../$ZIP" NetSpeedLite)
fi

echo "Done."
echo "Exe : $EXE"
echo "Zip : $ZIP"
sha256sum "$EXE" 2>/dev/null || shasum -a 256 "$EXE"
