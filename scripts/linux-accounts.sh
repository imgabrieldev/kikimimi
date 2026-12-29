#!/usr/bin/env bash
# Goes through the accounts in the real app, on a virtual screen on Linux, where Google is a stand-in (page/sim/google.mjs):
# connects two, reads both, opens a call with the one that has it, opens the app again, and removes one.
#   scripts/linux-accounts.sh <folder for the pictures>
# It runs in a network of its own, which leads nowhere. The app for macOS has another engine: this shows that the window,
# its pages and the core work together, and not how that engine behaves.
set -euo pipefail
cd "$(dirname "$0")/.."
shots=$(realpath -m "$1")
if [[ -z ${ALONE:-} ]]; then
  (cd page && npm ci --silent --no-audit --no-fund && npm run -s build)
  cargo build -q -p kikimimi
  mkdir -p "$shots"
  ALONE=1 exec unshare --user --map-root-user --net --mount --pid --fork --kill-child "$0" "$shots"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ip link set lo up
printf '127.0.0.1 localhost meet.google.com accounts.google.com\n' > "$work/hosts"
mount --bind "$work/hosts" "$(readlink -f /etc/hosts)"
# Names are asked of a service of the computer when it has one, and that one is in the other network.
for service in /run/nscd /var/run/nscd; do [[ -d $service ]] && mount -t tmpfs none "$service"; done
(
  cd "$work"
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=A stand-in" -keyout ca.key -out ca.crt \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign"
  openssl req -newkey rsa:2048 -nodes -subj "/CN=meet.google.com" -keyout key.pem -out request.pem
  openssl x509 -req -in request.pem -CA ca.crt -CAkey ca.key -CAcreateserial -days 2 -out certificate.pem \
    -extfile <(printf 'subjectAltName=DNS:meet.google.com,DNS:accounts.google.com\nextendedKeyUsage=serverAuth')
) 2>/dev/null
node page/sim/google.mjs "$work/certificate.pem" "$work/key.pem" > "$work/visits" & google=$!
mkfifo "$work/display"
Xvfb -displayfd 3 -screen 0 1280x860x24 3> "$work/display" >/dev/null 2>&1 & screen=$!
read -r display < "$work/display"
export DISPLAY=:$display GDK_BACKEND=x11 XDG_DATA_HOME=$work/data XDG_CACHE_HOME=$work/cache LANG=en_US.UTF-8
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 SSL_CERT_FILE=$work/ca.crt NIX_SSL_CERT_FILE=$work/ca.crt
# On Linux a file of the desktop says where Downloads is.
export XDG_CONFIG_HOME=$work/config
mkdir -p "$XDG_CONFIG_HOME" "$work/Downloads"
echo "XDG_DOWNLOAD_DIR=\"$work/Downloads\"" > "$XDG_CONFIG_HOME/user-dirs.dirs"
data=$work/data/dev.imgabriel.meeting-recorder
app=0 failures=0
wrong() { echo "WRONG $1"; failures=$((failures + 1)); }
open_app() { target/debug/kikimimi & app=$!; }
shot() { import -window root "$shots/$1.png"; }
# Without a window manager the keys go nowhere, so everything is clicked. The pointer then leaves the window: where it
# stays, a hint comes up and covers what is under it.
click() { xdotool mousemove "$1" "$2" click 1 mousemove 1240 820; sleep "${3:-2}"; }
visited() { grep -qxF "$1" "$work/visits"; }
# Waits for something to be so, for as long as a page of the app may take.
until_so() {
  local what=$1; shift
  for _ in $(seq 40); do
    "$@" && return
    kill -0 $app 2>/dev/null || { echo "WRONG the app ended by itself"; exit 1; }
    sleep 1
  done
  wrong "$what"; shot "wrong-$failures"
}
knows() { grep -q "\"$1\"" "$data/accounts.json" 2>/dev/null; }
forgot() { ! knows "$1"; }

open_app
until_so "the first account is read when the app opens" visited "nobody accounts/v3/signin/identifier"
sleep 8; shot nobody

# "Connect an account", which goes one account down once there is one, and "Google" in the window that it opens.
click 110 304 1; shot connect
click 640 309 1; shot signing-in
until_so "Ana is connected" knows ana@example.com
# The window of the sign-in goes there too, once.
read_after_it() { (($(grep -cxF "home meet/landing" "$work/visits") >= 2)); }
until_so "and read" read_after_it
sleep 8; shot one
click 110 344 1; click 640 309 1
until_so "and Ana at work beside her" knows ana@work.example
knows ana@example.com || wrong "both are there"
sleep 10; shot two

# The first meeting is only hers at work, and Meet's page has no code for it: its card is clicked there.
click 602 247 1
until_so "a meeting opens with the account that has it" visited "work meet/ccc-cccc-ccc"
sleep 3; shot call
click 100 60; shot beside-a-call

kill $app; wait $app 2>/dev/null || true
before=$(grep -c . "$work/visits")
open_app; sleep 25; shot again
tail -n +$((before + 1)) "$work/visits" | sort -u | grep -v "^ready" > "$work/again" || true
[[ $(cat "$work/again") == $'home meet/landing\nwork meet/landing' ]] || wrong "both are read again without a sign-in: $(tr '\n' ',' < "$work/again")"

click 120 360; shot settings
# The button asks once more in its own place.
click 967 265 1; shot removing
click 967 265 1
until_so "an account that is removed is gone" forgot ana@work.example
visited "work accounts/Logout" || wrong "and its session ended at Google"
sleep 3; shot removed
[[ ! -e $data/sessions/2 && -d $data/sessions/1 ]] || wrong "here only hers at home is left: $(ls "$data/sessions")"
knows ana@example.com || wrong "and Ana is still there"

echo "--- visits"; cat "$work/visits"; echo "--- accounts"; cat "$data/accounts.json"; echo
kill -0 $app && echo "still running"
kill $app $google $screen 2>/dev/null || true
if [[ $failures != 0 ]]; then
  echo "$failures things are wrong"
  exit 1
fi
echo "the accounts are right"
