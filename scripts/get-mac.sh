#!/usr/bin/env bash
# Downloads the newest release and puts it in /Applications. It needs nothing that is not on every Mac.
#   curl -fsSL https://raw.githubusercontent.com/imgabrieldev/kikimimi/main/scripts/get-mac.sh | bash
# KIKIMIMI_RELEASES has it look for releases at another address.
# ⚠️ Everything is in functions, and the last line starts the first of them: of a script that came only in part, bash runs
# nothing. It is written for the bash of macOS, which is 3.2.
set -euo pipefail

get() {
  releases=${KIKIMIMI_RELEASES:-https://github.com/imgabrieldev/kikimimi/releases}
  name=Kikimimi
  place=/Applications/$name.app
  [[ $(uname) == Darwin ]] || stop "$name is an app for the Mac."
  local system
  system=$(sw_vers -productVersion)
  ((${system%%.*} >= 14)) || stop "$name needs macOS 14 or newer, and this is macOS $system."
  closed

  work=$(mktemp -d)
  is_placed=
  trap tidy EXIT
  download
  sign

  # The download takes a while, and somebody may have opened it for a call meanwhile.
  closed
  replace
  echo "installed: $place, version $version"
  if [[ ! -x /opt/homebrew/bin/ffmpeg && ! -x /usr/local/bin/ffmpeg && ! -x /opt/local/bin/ffmpeg ]]; then
    echo "to make one video of each recording, and the sound of a huddle, it also needs ffmpeg: brew install ffmpeg"
  fi
}

stop() {
  echo "$1" >&2
  exit 1
}

closed() {
  if pgrep -x "$name" >/dev/null; then
    stop "$name is open. Quit it first, with Cmd-Q, so that no recording is cut."
  fi
}

# Leaves the app of the newest release in $app, as it was made, and its version in $version.
download() {
  local file bytes sha256
  curl -fsSL "$releases/latest/download/latest.json" -o "$work/latest.json" ||
    stop "The newest release could not be looked up."
  version=$(told version '[0-9]+\.[0-9]+\.[0-9]+')
  file=$(told file '[A-Za-z0-9._-]+')
  bytes=$(told bytes '[0-9]+')
  sha256=$(told sha256 '[0-9a-f]{64}')

  echo "$name $version, $((bytes / 1000000)) MB"
  curl -fL --progress-bar "$releases/download/v$version/$file" -o "$work/archive.zip" ||
    stop "$name $version could not be downloaded."
  if (($(wc -c < "$work/archive.zip") != bytes)) ||
    [[ $(shasum -a 256 "$work/archive.zip" | cut -d ' ' -f 1) != "$sha256" ]]; then
    stop "What came is not what was released. Try again."
  fi
  ditto -x -k "$work/archive.zip" "$work/new"
  app=$work/new/$name.app
}

# What latest.json says of this, when it is written like this.
told() {
  local value
  value=$(plutil -extract "$1" raw -o - "$work/latest.json") || value=
  [[ $value =~ ^$2$ ]] || stop "The newest release does not say its $1 in a way that this understands."
  echo "$value"
}

sign() {
  if ! bash "$app/Contents/Resources/sign-mac.sh" "$app" </dev/null; then
    echo "it could not be signed to stay, so macOS asks again for everything it has to allow" >&2
    codesign --force -s - "$app" ||
      stop "It could not be signed. If Apple's command line tools are missing, get them with: xcode-select --install"
    codesign --verify --strict "$app"
  fi
}

replace() {
  if [[ -e $place ]]; then
    mv "$place" "$work/before.app" || stop "$place could not be moved. Is this user an administrator of the Mac?"
  fi
  if ! mv "$app" "$place"; then
    rm -rf "$place"
    stop "$name could not be put in /Applications."
  fi
  is_placed=yes
}

# The app that was there comes back when the new one did not take its place.
tidy() {
  if [[ -e $work/before.app && ! $is_placed ]]; then
    # Half of the new one, when it was stopped there.
    rm -rf "$place"
    if ! mv "$work/before.app" "$place"; then
      echo "the one that was there is in $work/before.app" >&2
      return
    fi
  fi
  rm -rf "$work"
}

get
