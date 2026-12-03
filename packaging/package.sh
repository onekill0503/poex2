#!/usr/bin/env bash
# Cross-build the single-exe Windows release from macOS/Linux into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
export WINDRES="${WINDRES:-x86_64-w64-mingw32-windres}"
TARGET=x86_64-pc-windows-gnu
VER=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys;print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="poex2"))')
cargo build --release --target "$TARGET"
NAME="poex2-$VER-windows-x64"
STAGE="dist/$NAME"
rm -rf "$STAGE" "dist/$NAME.zip" "dist/$NAME.exe"
mkdir -p "$STAGE"
cp "target/$TARGET/release/poex2.exe" "dist/$NAME.exe"
cp "target/$TARGET/release/poex2.exe" LICENSE-MIT LICENSE-APACHE NOTICE README.md "$STAGE/"
(cd dist && zip -qr "$NAME.zip" "$NAME")
rm -rf "$STAGE"
echo "dist/$NAME.exe dist/$NAME.zip"
