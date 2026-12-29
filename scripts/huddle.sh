#!/usr/bin/env bash
# Plays a huddle to the core on any computer, has the real speech model write it down, and measures what came of it: once
# as with headphones on, and once with a microphone that hears the others too.
#   scripts/huddle.sh <turns> <folder of the speech model>
# Each line of <turns> has who speaks, a sound's file and what is said in it, with tabs between them. `Davi` is the user.
# Before a line of `Others` the huddle's window is closed, and nobody can tell who that is.
# A folder that does not have the model yet gets it: 670 MB.
set -euo pipefail
cd "$(dirname "$0")/.."
turns=$1
SPEECH=$(mkdir -p "$2" && cd "$2" && pwd)
export SPEECH
if [[ -e /etc/NIXOS ]]; then
  # What runs the model looks for the C++ library where other systems have it.
  LD_LIBRARY_PATH=$(dirname "$(cc -print-file-name=libstdc++.so.6)")
  export LD_LIBRARY_PATH
fi
cargo build -q -p recorder-core
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
node page/sim/huddle.mjs write "$turns" "$work/huddle.json"
failures=0
for echo in 0 0.3; do
  echo "--- $echo of the others in the microphone"
  mkdir "$work/$echo"
  node page/sim/huddle.mjs play "$work/$echo" "$work/huddle.json" "$echo" || failures=$((failures + 1))
done
exit "$failures"
