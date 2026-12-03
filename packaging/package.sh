#!/usr/bin/env bash
# Cross-build the Windows release from macOS/Linux and zip it into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
export WINDRES="${WINDRES:-x86_64-w64-mingw32-windres}"
TARGET=x86_64-pc-windows-gnu
VER=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys;print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="poex2"))')
cargo build --release --target "$TARGET"
NAME="poex2-$VER-windows-x64"
STAGE="dist/$NAME"
rm -rf "$STAGE" "dist/$NAME.zip"
mkdir -p "$STAGE/assets"
cp "target/$TARGET/release/poex2.exe" "$STAGE/"
cp -R assets/items "$STAGE/assets/items"
cp -R parser/data "$STAGE/data"
cp data/mods.json data/bases.json data/README "$STAGE/data/"
cp LICENSE-MIT LICENSE-APACHE NOTICE README.md "$STAGE/"
(cd dist && zip -qr "$NAME.zip" "$NAME")
echo "dist/$NAME.zip"
