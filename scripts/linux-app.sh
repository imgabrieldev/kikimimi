#!/usr/bin/env bash
# Opens the app on a virtual screen, on Linux, over a folder of recordings, and takes pictures of the tabs.
# It shows that the window, the two web views and the commands work together. The app itself is for macOS.
#   scripts/linux-app.sh <folder of recordings> <folder for the pictures>
set -euo pipefail
cd "$(dirname "$0")/.."
calls=$1 shots=$2
(cd page && npm ci --silent --no-audit --no-fund && npm run -s build)
cargo build -q -p kikimimi
work=$(mktemp -d) data=$work/data
app='' screen=''
trap 'kill $app $screen 2>/dev/null || true; rm -rf "$work"' EXIT
mkdir -p "$data/dev.imgabriel.meeting-recorder/recordings" "$work/config" "$work/Downloads" "$shots"
cp -r "$calls"/*/ "$data/dev.imgabriel.meeting-recorder/recordings/"
# On Linux a file of the desktop says where Downloads is.
echo "XDG_DOWNLOAD_DIR=\"$work/Downloads\"" > "$work/config/user-dirs.dirs"
mkfifo "$work/display"
Xvfb -displayfd 3 -screen 0 1280x860x24 3> "$work/display" >/dev/null 2>&1 & screen=$!
read -r display < "$work/display"
export DISPLAY=:$display GDK_BACKEND=x11 XDG_DATA_HOME=$data XDG_CONFIG_HOME=$work/config LANG=en_US.UTF-8
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1
target/debug/kikimimi & app=$!
sleep 15
shot() { import -window root "$shots/$1.png"; }
shot start
# Without a window manager the keys go nowhere, so the tabs are clicked. The pointer then leaves the window: where it
# stays, a hint comes up.
click() { xdotool mousemove "$1" "$2" click 1 mousemove 1240 820; sleep "${3:-3}"; }
click 100 100 8; shot call
click 100 140; shot library
click 500 200 4; shot recording
click 100 180; shot agenda
click 100 220; shot settings
kill -0 "$app" && echo "still running"
find "$data" -maxdepth 2 | sed "s|$data||"
