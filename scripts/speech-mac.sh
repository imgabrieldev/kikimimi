#!/usr/bin/env bash
# Makes the small program that has macOS's own recogniser write down what is said, or tries what of it needs none.
#   scripts/speech-mac.sh <program>
#   scripts/speech-mac.sh --test
# Only a Mac with a processor of Apple's has that recogniser, so the program is for no other. It needs tools that know
# macOS 26, and takes them from any Xcode that is here. When there are none this ends with 2.
set -euo pipefail
what=${1:?the program to make, or --test}
[[ $what == /* || $what == --test ]] || what=$PWD/$what
cd "$(dirname "$0")/../crates/core/src/adapters/driven/transcriber/apple"

tools=
while IFS= read -r some; do
  sdk=$(DEVELOPER_DIR=$some xcrun --sdk macosx --show-sdk-version 2>/dev/null || true)
  major=${sdk%%.*}
  if (( ${major:-0} >= 26 )); then tools=$some; break; fi
done < <(xcode-select -p; ls -d /Applications/Xcode*.app/Contents/Developer 2>/dev/null | sort -rV)
[[ $tools ]] || { echo "no tools here know macOS 26" >&2; exit 2; }
compile() { DEVELOPER_DIR=$tools xcrun --sdk macosx swiftc -parse-as-library -swift-version 5 -O "$@"; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [[ $what == --test ]]; then
  # A program begins in one place, and this one does in its test.
  sed '/^@main/,$d' speech.swift > "$work/speech.swift"
  compile -target "$(uname -m)-apple-macos14.0" -o "$work/test" "$work/speech.swift" test.swift
  "$work/test"
  exit
fi

# A program that is no app has these inside itself. macOS keeps the languages under the identifier.
id=dev.imgabriel.meeting-recorder.speech
cat > "$work/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>Kikimimi</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>macOS writes down what was said in your recordings, for Kikimimi. The sound stays on this Mac.</string>
</dict>
</plist>
PLIST
plutil -lint "$work/Info.plist"
compile -target arm64-apple-macos14.0 -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist \
  -Xlinker "$work/Info.plist" -o "$what" speech.swift
# The app around it cannot be signed while something in it is not.
codesign --force -s - --identifier "$id" "$what"
