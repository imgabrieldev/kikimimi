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
closed() {
  if pgrep -x "$name" >/dev/null; then
    echo "$name is open. Quit it first, with Cmd-Q, so that no recording is cut." >&2
    exit 1
  fi
}
closed

# One of the parts is written for a Rust as new as this.
if (( $(rustc --version | sed -E 's/^rustc 1\.([0-9]+).*/\1/') < 92 )); then
  command -v rustup >/dev/null || { echo "Rust 1.92 or newer is needed" >&2; exit 1; }
  rustup update stable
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
# Without the texts macOS ends the app when Meet asks for the camera or the microphone. Here they are in English.
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>pt-BR</string></array>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>Meet uses the camera in your calls, and Kikimimi records the call on this Mac.</string>
  <key>NSMicrophoneUsageDescription</key><string>Meet uses the microphone in your calls. Kikimimi records you in them and in your Slack huddles, on this Mac.</string>
  <key>NSAudioCaptureUsageDescription</key><string>In a Slack huddle, Kikimimi records what Slack plays, which is the other people. It hears nothing else of this Mac.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>Kikimimi saves the video of a recording there when you click Download.</string>
</dict>
</plist>
PLIST
portuguese=$app/Contents/Resources/pt-BR.lproj
mkdir "$portuguese"
cat > "$portuguese/InfoPlist.strings" <<STRINGS
NSCameraUsageDescription = "O Meet usa a câmera nas suas chamadas, e o Kikimimi grava a chamada neste Mac.";
NSMicrophoneUsageDescription = "O Meet usa o microfone nas suas chamadas. O Kikimimi grava você nelas e nos seus huddles do Slack, neste Mac.";
NSAudioCaptureUsageDescription = "Num huddle do Slack, o Kikimimi grava o que o Slack toca, que são as outras pessoas. Ele não ouve mais nada deste Mac.";
NSDownloadsFolderUsageDescription = "O Kikimimi salva o vídeo de uma gravação ali quando você clica em Baixar.";
STRINGS
plutil -lint "$app/Contents/Info.plist" "$portuguese/InfoPlist.strings"
if ! scripts/sign-mac.sh "$app"; then
  echo "it could not be signed to stay, so macOS asks again for everything it has to allow" >&2
  codesign --force -s - "$app"
  codesign --verify --strict "$app"
fi

# The build takes minutes, and somebody may have opened it for a call meanwhile.
closed
rm -rf "/Applications/$name.app"
ditto "$app" "/Applications/$name.app"
echo "installed: /Applications/$name.app"
if [[ ! -x /opt/homebrew/bin/ffmpeg && ! -x /usr/local/bin/ffmpeg && ! -x /opt/local/bin/ffmpeg ]]; then
  echo "to make one video of each recording it also needs ffmpeg: brew install ffmpeg"
fi
