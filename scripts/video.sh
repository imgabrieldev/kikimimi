#!/usr/bin/env bash
# Plays the simulated call, sends the recording to a stand-in for Discord and measures the video that arrives. With a
# folder that `scripts/simulate.sh --keep` left, it plays nothing and sends those.
#   scripts/video.sh [<folder of recordings>] [--keep=<folder>]
set -euo pipefail
cd "$(dirname "$0")/.."
calls=${1:-}
if [[ -z "$calls" || "$calls" == --* ]]; then
  calls=$(mktemp -d)
  trap 'rm -rf "$calls"' EXIT
  scripts/simulate.sh --keep="$calls"
else
  shift
  cargo build -q -p recorder-core
fi
cd page
[[ -d node_modules ]] || npm ci --silent --no-audit --no-fund
npm run -s video -- "$calls" "$@"
