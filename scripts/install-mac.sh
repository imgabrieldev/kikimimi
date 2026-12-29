#!/usr/bin/env bash
# Builds the app on this Mac and puts it in /Applications.
#   scripts/install-mac.sh
# It needs Rust (rustup.rs), Node 24 or newer and Xcode's command line tools.
set -euo pipefail
cd "$(dirname "$0")/.."
name=Kikimimi

[[ $(uname) == Darwin ]] || { echo "this one is for the Mac" >&2; exit 1; }
closed() {
  if pgrep -x "$name" >/dev/null; then
    echo "$name is open. Quit it first, with Cmd-Q, so that no recording is cut." >&2
    exit 1
  fi
}
closed

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/$name.app
scripts/bundle-mac.sh "$work"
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
