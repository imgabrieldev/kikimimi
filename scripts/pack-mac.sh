#!/usr/bin/env bash
# Makes the two files of a release out of an app: Kikimimi-<version>.zip, and latest.json, which says how large that is and
# what its checksum is. An app that is open and scripts/get-mac.sh read the second to know about the first.
#   scripts/pack-mac.sh <Kikimimi.app> <folder>
set -euo pipefail
app=$1 folder=$2
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
file=Kikimimi-$version.zip
mkdir -p "$folder"
ditto -c -k --keepParent "$app" "$folder/$file"

# What comes out of it has to be the app that went in, and each of these has to be a program there.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ditto -x -k "$folder/$file" "$work"
diff -r "$app" "$work/Kikimimi.app"
for program in MacOS/Kikimimi MacOS/kikimimi-speech Resources/sign-mac.sh; do
  [[ -x $work/Kikimimi.app/Contents/$program ]] || { echo "$file has no program in $program" >&2; exit 1; }
done

bytes=$(($(wc -c < "$folder/$file")))
sha256=$(shasum -a 256 "$folder/$file" | cut -d ' ' -f 1)
printf '{ "version": "%s", "file": "%s", "bytes": %d, "sha256": "%s" }\n' "$version" "$file" "$bytes" "$sha256" |
  tee "$folder/latest.json"
