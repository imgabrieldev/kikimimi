#!/usr/bin/env bash
# Installs the app on a Mac with scripts/get-mac.sh and has it update itself, from a server on that Mac which answers as
# GitHub does. The next version has to come by itself, one that does not start has to give way to the one before it and
# not be tried again, and the one after that has to come all the same. It comes back as it was: in front, behind another
# app, or without its window. At the end it is installed once more without the tools of Apple's that few people have.
#   scripts/mac-update.sh <folder for what came of it>
# ⚠️ For a Mac that nobody uses, such as the ones that GitHub lends. It puts the app in /Applications, and a recording
# where the user's are.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${CI:-} != true ]]; then
  echo "This takes over the whole Mac. It is for one that nobody uses." >&2
  exit 1
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
app=/Applications/Kikimimi.app
data="$HOME/Library/Application Support/dev.imgabriel.meeting-recorder"
port=8765
releases=http://127.0.0.1:$port
bundle=$work/made/Kikimimi.app
failures=0
wrong() { echo "WRONG $1"; failures=$((failures + 1)); }

# What tells why, when something is wrong. macOS writes down whether it let the app change what is in Applications.
leave() {
  kill "$server" 2>/dev/null || true
  ls -lA /Applications "$data" > "$out/what-is-there.txt" 2>&1 || true
  ditto "$HOME/Library/Logs/DiagnosticReports" "$out/broke-off" 2>/dev/null || true
  log show --last 30m --style compact --predicate 'eventMessage CONTAINS "SystemPolicyAppBundles"' \
    > "$out/app-management.txt" 2>/dev/null || true
}
server=
trap leave EXIT

# Both processors, as a release has them.
KIKIMIMI_RELEASES=$releases scripts/bundle-mac.sh "$work/made" --both
ditto "$bundle/Contents/MacOS/Kikimimi" "$work/starts"
cc -x c -DTRIES="\"$work/tries\"" -o "$work/ends" - << 'END'
#include <stdio.h>
int main(void) {
  FILE *tries = fopen(TRIES, "a");
  if (tries) { fputs("once\n", tries); fclose(tries); }
  return 1;
}
END
touch "$work/tries"

# Makes this the newest release, with a program that starts or with one that ends at once.
release() {
  ditto "$work/$2" "$bundle/Contents/MacOS/Kikimimi"
  plutil -replace CFBundleShortVersionString -string "$1" "$bundle/Contents/Info.plist"
  plutil -replace CFBundleVersion -string "$1" "$bundle/Contents/Info.plist"
  scripts/pack-mac.sh "$bundle" "$work/releases/download/v$1"
  echo "$1" > "$work/releases/newest"
}
cat > "$work/server.py" << 'END'
import functools, http.server, pathlib, sys
port, folder = int(sys.argv[1]), sys.argv[2]


class Releases(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        newest = "/latest/download/"
        if not self.path.startswith(newest):
            return super().do_GET()
        version = pathlib.Path(folder, "newest").read_text().strip()
        self.send_response(302)
        self.send_header("Location", f"http://127.0.0.1:{port}/download/v{version}/{self.path[len(newest):]}")
        self.send_header("Content-Length", "0")
        self.end_headers()


http.server.ThreadingHTTPServer(("127.0.0.1", port), functools.partial(Releases, directory=folder)).serve_forever()
END
release 0.2.0 starts
python3 "$work/server.py" "$port" "$work/releases" 2> "$out/server.txt" & server=$!
curl -fsS --retry 10 --retry-connrefused -o /dev/null "$releases/newest"

version() { plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist" 2>/dev/null; }
signer() { codesign -d -r- "$app" 2>/dev/null | sed -n 's/^.*designated => //p' || true; }
recording() { (cd "$data/recordings" && find . -type f -exec shasum -a 256 {} + | sort); }
# The processes that were started from Applications, and nothing that runs from somewhere else.
running() {
  local pid
  for pid in $(pgrep -x Kikimimi); do
    if [[ $(ps -o comm= -p "$pid") == "$app/Contents/MacOS/Kikimimi" ]]; then echo "$pid"; fi
  done
}
is_running() { [[ $(running) ]]; }
has_started_again() {
  local pid
  for pid in $(running); do
    if ! grep -qx "$pid" <<< "$before"; then return; fi
  done
  return 1
}
has_come() { [[ $(version) == "$1" ]] && has_started_again; }
has_windows() {
  [[ $(osascript -e 'tell application "System Events" to tell process "Kikimimi" to count windows' 2>/dev/null) == "$1" ]]
}
in_front() { osascript -e 'tell application "System Events" to name of first process whose frontmost is true' || true; }
is_in_front() { [[ $(in_front) == "$1" ]]; }
# Where its window is, and how large.
frame() {
  osascript -e 'tell application "System Events" to tell process "Kikimimi" to get {position, size} of window 1' || true
}
stands_at() { [[ $(frame) == "$1" ]]; }
# Puts its window there. One that has only just come may still refuse to be put anywhere, or to say where it is.
is_put_at() {
  osascript -e "tell application \"System Events\" to tell process \"Kikimimi\"
    set position of window 1 to {$1, $2}
    set size of window 1 to {$3, $4}
  end tell" 2>/dev/null
  stands_at "$1, $2, $3, $4"
}
has_said_that_it_opened() { [[ $(cat "$data/updates/opened" 2>/dev/null) == "$1" ]]; }
# Every other copy of the app, and what it was unpacked from. Applications has several Xcodes, which take long to go
# through.
copies() {
  { find /Applications -maxdepth 5 -not -path "$app/*"
    find "$data" "$HOME/Library/Caches" "${TMPDIR:-/tmp}" -not -path "*/${work##*/}/*"
  } 2>/dev/null | grep -E '/Contents/MacOS/Kikimimi$|/Kikimimi-[^/]*\.zip$' || true
}
has_no_copies() { [[ -z $(copies) ]]; }

# Says how many seconds something took, or that it did not come.
within() {
  local limit=$1 what=$2 from=$SECONDS
  shift 2
  until "$@"; do
    if ((SECONDS - from >= limit)); then
      wrong "$what: not in $limit s"
      return
    fi
    sleep 1
  done
  echo "$what: after $((SECONDS - from)) s"
}
# What comes after the name goes to the app, which then is not to come to the front.
start() {
  pkill -x Kikimimi || true
  sleep 3
  if (($# > 1)); then
    open -g --stdout "$out/$1-app.txt" --stderr "$out/$1-app.txt" "$app" --args "$2"
  else
    open --stdout "$out/$1-app.txt" --stderr "$out/$1-app.txt" "$app"
  fi
  within 60 "$1: the app opens" is_running
  before=$(running)
  sleep 3
  screencapture -x "$out/$1-opened.png" || true
}
check_signer() {
  local found
  codesign --verify --strict --deep "$app" || wrong "$1: the signature does not hold"
  found=$(signer)
  if [[ $found == "$signed" ]]; then echo "$1: signed by the same"; else wrong "$1: signed by another, $found"; fi
}
# What has to hold after each of them.
check() {
  local found
  within 60 "$1: its window is there" has_windows 1
  screencapture -x "$out/$1.png" || true
  within 180 "$1: nothing is left of another one" has_no_copies
  copies
  [[ $(version) == "$2" ]] || wrong "$1: the app is $(version), and not $2"
  check_signer "$1"
  found=$(find /Applications -maxdepth 1 -iname '*kikimimi*')
  if [[ $found == "$app" ]]; then echo "$1: one app in Applications"; else wrong "$1: in Applications is $found"; fi
  if [[ $(recording) == "$recorded" ]]; then echo "$1: the recording is as it was"; else wrong "$1: the recording"; fi
}
get() { KIKIMIMI_RELEASES=$releases bash < scripts/get-mac.sh; }

get
[[ $(version) == 0.2.0 ]] || wrong "get-mac.sh installed $(version), and not 0.2.0"
signed=$(signer)
echo "0.2.0 is installed, and signed as: $signed"
[[ $signed == *"certificate leaf"* ]] || wrong "it was not signed to stay"
id=20261223T143000Z-abc-defg-hij
mkdir -p "$data/recordings/$id"
head -c 100000 /dev/urandom > "$data/recordings/$id/sound.mp4"
cat > "$data/recordings/$id/recording.json" << END
{
  "id": "$id", "code": "abc-defg-hij", "title": "Design review", "started_at": 1798036200000, "duration": 60000,
  "state": "finished", "seekable": true,
  "tracks": [{ "name": "sound", "media": "sound", "mime": "audio/mp4", "offset": 0, "bytes": 100000, "end": 60000 }]
}
END
recorded=$(recording)

# By itself: nobody touches the Mac, and nobody allowed the app to change what is in Applications.
release 0.3.0 starts
start 0.3.0
within 400 "0.3.0: the app is the new one" has_come 0.3.0
within 30 "0.3.0: it is in front, as it was" is_in_front Kikimimi
check 0.3.0 0.3.0
if get > "$out/get-while-open.txt" 2>&1; then wrong "get-mac.sh went on while the app was open"; fi
grep -q "Kikimimi is open" "$out/get-while-open.txt" || wrong "get-mac.sh did not say that the app is open"

release 0.4.0 ends
start 0.4.0
within 400 "0.4.0: it was tried" test -s "$work/tries"
within 180 "0.4.0: the one before is back" has_come 0.3.0
check 0.4.0 0.3.0
tries=$(wc -l < "$work/tries")
start not-again
# Longer than the two minutes without a key or a click after which an update comes.
sleep 200
(($(wc -l < "$work/tries") == tries)) || wrong "0.4.0 was tried again"
is_running || wrong "the app did not stay open"
check not-again 0.3.0

# Somebody works in another app, and the window is there to be seen beside it.
release 0.5.0 starts
open -a TextEdit
within 30 "0.5.0: another app is in front" is_in_front TextEdit
start 0.5.0 --behind
is_in_front TextEdit || wrong "0.5.0: $(in_front) came to the front when the app opened behind"
within 30 "0.5.0: its window stands where the user put it" is_put_at 60 80 900 600
within 400 "0.5.0: the app is the new one" has_come 0.5.0
within 60 "0.5.0: its window is back" has_windows 1
sleep 5
is_in_front TextEdit || wrong "0.5.0: $(in_front) took the keyboard from the app in front"
within 10 "0.5.0: its window stands there again" stands_at "60, 80, 900, 600"
check 0.5.0 0.5.0

# Without its window. First whether the screens ask their first question there: an app that does not is taken for one
# that did not start.
pkill -x Kikimimi || wrong "the app was not open any more"
sleep 3
rm -f "$data/updates/opened"
printf 0.5.0 > "$data/updates/update"
start out-of-sight --out-of-sight
within 60 "out of sight: it says that it has opened" has_said_that_it_opened 0.5.0
has_windows 0 || wrong "out of sight: there is a window"
is_in_front TextEdit || wrong "out of sight: $(in_front) came to the front"
open "$app"
within 30 "out of sight: a click in the Dock brings the window" has_windows 1

# And an update that comes meanwhile, after two minutes in which nobody touched the Mac.
release 0.6.0 starts
start 0.6.0 --out-of-sight
within 400 "0.6.0: the app is the new one" has_come 0.6.0
within 180 "0.6.0: it stays" has_no_copies
has_windows 0 || wrong "0.6.0: there is a window"
[[ $(in_front) != Kikimimi ]] || wrong "0.6.0: the app came to the front"
open "$app"
check 0.6.0 0.6.0
pkill -x Kikimimi || wrong "the app was not open any more"
sleep 3

# Most people have none of Apple's tools for programmers, and this Mac has them several times. They do not come back.
sudo mv /Applications/Xcode*.app /Library/Developer/CommandLineTools "$work" || wrong "Apple's tools are still there"
sudo xcode-select --reset
get || wrong "get-mac.sh needs Apple's tools"
check_signer "without Apple's tools"
[[ $failures == 0 ]] && echo "the updates are right"
exit "$failures"
