#!/usr/bin/env bash
# Builds the app on this Mac and puts it in /Applications.
#   scripts/install-mac.sh
# It needs Rust (rustup.rs), Node 24 or newer and Xcode's command line tools.
set -euo pipefail
cd "$(dirname "$0")/.."
name=Kikimimi
id=dev.imgabriel.meeting-recorder
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

[[ $(uname) == Darwin ]] || { echo "this one is for the Mac" >&2; exit 1; }
for tool in cargo npm codesign iconutil; do
  command -v "$tool" >/dev/null || { echo "$tool is missing" >&2; exit 1; }
done
if pgrep -x "$name" >/dev/null; then
  echo "$name is open. Quit it first, so that no recording is cut." >&2
  exit 1
fi

(cd page && npm ci --no-audit --no-fund && npm run build)
cargo build --release -p kikimimi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/$name.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/icon.iconset"
cp target/release/kikimimi "$app/Contents/MacOS/$name"
for size in 16 32 128 256 512; do
  sips -z $size $size crates/app/icons/app.png --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) crates/app/icons/app.png --out "$work/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/icon.icns"
# Without the two texts macOS ends the app when Meet asks for the camera or the microphone.
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>O Meet usa a câmera nas suas chamadas, e o Kikimimi grava a chamada neste Mac.</string>
  <key>NSMicrophoneUsageDescription</key><string>O Meet usa o microfone nas suas chamadas, e o Kikimimi grava a chamada neste Mac.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Signed for this Mac only. Each build is a new signature, so macOS asks for the camera and the microphone again.
codesign --force -s - "$app"
codesign --verify --strict "$app"

rm -rf "/Applications/$name.app"
ditto "$app" "/Applications/$name.app"
echo "installed: /Applications/$name.app"
