#!/usr/bin/env bash
# Build PoEx2.app (universal: Apple Silicon + Intel) and dist/poex2-<version>-macos.zip.
# TARGETS="aarch64-apple-darwin" builds one architecture only.
set -euo pipefail
cd "$(dirname "$0")/.."
TARGETS="${TARGETS:-aarch64-apple-darwin x86_64-apple-darwin}"
VER=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys;print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="poex2"))')
BINS=()
for t in $TARGETS; do
  cargo build --release --target "$t"
  BINS+=("target/$t/release/poex2")
done
APP=dist/PoEx2.app
rm -rf "$APP" "dist/poex2-$VER-macos.zip"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create "${BINS[@]}" -output "$APP/Contents/MacOS/poex2"
sips -s format icns assets/logo/poex2-256.png --out "$APP/Contents/Resources/poex2.icns" >/dev/null
cp LICENSE NOTICE "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>PoEx2</string>
  <key>CFBundleDisplayName</key><string>PoEx2</string>
  <key>CFBundleIdentifier</key><string>io.github.onekill0503.poex2</string>
  <key>CFBundleExecutable</key><string>poex2</string>
  <key>CFBundleIconFile</key><string>poex2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundleVersion</key><string>$VER</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
# Ad-hoc signature: required to run on Apple Silicon. Not notarized, so the first start needs
# right-click > Open (or System Settings > Privacy & Security > Open Anyway).
codesign --force --deep -s - "$APP"
(cd dist && ditto -c -k --keepParent PoEx2.app "poex2-$VER-macos.zip")
echo "dist/poex2-$VER-macos.zip"
