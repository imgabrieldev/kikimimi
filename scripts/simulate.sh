#!/usr/bin/env bash
# Builds the core and the page, and plays the simulated call. It needs Chromium and ffmpeg.
#   scripts/simulate.sh --hl=pt --keep=/tmp/one-call
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q -p recorder-core
cd page
npm ci --silent --no-audit --no-fund
npm run -s build
npm run -s sim -- "$@"
