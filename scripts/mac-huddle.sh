#!/usr/bin/env bash
# Installs the app on a Mac, takes a huddle in a stand-in for Slack (page/sim/slack), and measures what the app made of
# it: who was there, what each of them said, that the user is not taken for the others, and that every camera and the
# shared screen are in the film of the huddle's window when they were there. That window is a window of its own, which
# another app covers for a while and which is put away for some seconds. Then it signs the app a second time with
# something else in it, as a newer version has, and does it all again with the app's window closed: what macOS allowed
# has to hold, and the app has to go on without its window. There the huddle is a part of Slack's large window, and
# nothing else of that may be in the film.
#   scripts/mac-huddle.sh <folder for what came of it>
# TALKS=3 has them say the same three times, which tells more of what a sound system that stumbles does to it.
# ⚠️ For a Mac that nobody uses, such as the ones that GitHub lends. It puts a stand-in where Slack is, changes the
# sound devices, and writes what the user would allow into macOS's own lists, which System Integrity Protection does not
# let it.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${CI:-} != true ]]; then
  echo "This takes over the whole Mac. It is for one that nobody uses." >&2
  exit 1
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
app=/Applications/Kikimimi.app slack=/Applications/Slack.app
data="$HOME/Library/Application Support/dev.imgabriel.meeting-recorder"

command -v ffmpeg > /dev/null || brew install --quiet ffmpeg
# What is played goes straight into the microphone, as it does without headphones.
brew install --quiet switchaudio-osx blackhole-2ch
sudo killall coreaudiod
sleep 5
for kind in output input; do SwitchAudioSource -t "$kind" -s "BlackHole 2ch"; done

scripts/install-mac.sh

npm install --prefix "$work" --loglevel=error --no-audit --no-fund electron@45
"$work/node_modules/.bin/install-electron"
rm -rf "$slack"
ditto "$work/node_modules/electron/dist/Electron.app" "$slack"
ditto page/sim/slack "$slack/Contents/Resources/app"
# What covers the huddle's window is Electron as it comes, so macOS and the app take it for another app.
another="$work/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron"
slack_id=com.tinyspeck.slackmacgap
plutil -replace CFBundleIdentifier -string "$slack_id" "$slack/Contents/Info.plist"
for helper in "$slack"/Contents/Frameworks/*Helper*.app; do
  plutil -replace CFBundleIdentifier -string "$slack_id.helper" "$helper/Contents/Info.plist"
done
codesign --force --deep -s - "$slack"
# macOS knows an app once it was opened, and Slack has been wherever somebody uses it.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$slack"

# Allows an app these things, as the user does in System Settings: for whatever is signed as it is signed now.
allow() {
  local id requirement service row list
  id=$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")
  codesign -d -r- "$1" 2>/dev/null | sed -n 's/^.*designated => //p' | tee /dev/stderr | csreq -r- -b "$work/requirement"
  requirement=$(xxd -p "$work/requirement" | tr -d '\n')
  shift
  for service in "$@"; do
    row="INSERT OR REPLACE INTO access
      (service, client, client_type, auth_value, auth_reason, auth_version, csreq, indirect_object_identifier, flags)
      VALUES ('kTCCService$service', '$id', 0, 2, 4, 1, X'$requirement', 'UNUSED', 0)"
    # There is one list for the Mac and one for the user, and each service looks in one of them.
    for list in "$HOME/Library" /Library; do
      list="$list/Application Support/com.apple.TCC/TCC.db"
      sqlite3 "$list" "$row" 2>/dev/null || sudo sqlite3 "$list" "$row"
    done
  done
}
allow "$slack" Microphone
allow "$app" Microphone Camera AudioCapture Accessibility ScreenCapture

# Since macOS 15 the system asks about once a month whether an app that is allowed may go on filming, and nobody is here
# to answer. In this file it keeps for each program when it asked last. How it is written has changed before and is told
# nowhere, so the app gets what is there for another program, with every date in it far ahead. Where there is none,
# nothing is written.
approvals="$HOME/Library/Group Containers/group.com.apple.replayd/ScreenCaptureApprovals.plist"
asked_lately() {
  python3 - "$approvals" "$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")" \
    "$1/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$1/Contents/Info.plist")" << 'END'
import datetime, plistlib, sys

path, *names = sys.argv[1:]
with open(path, "rb") as file:
    kept = plistlib.load(file)


def ahead(its):
    if isinstance(its, dict):
        return {key: ahead(value) for key, value in its.items()}
    return datetime.datetime(2099, 1, 1) if isinstance(its, datetime.datetime) else its


# Newer versions have several things for each program, and the older ones only a date.
forms = [its for kind in (dict, datetime.datetime) for its in kept.values() if isinstance(its, kind)]
kept.update({name: ahead(forms[0]) for name in names})
with open(path, "wb") as file:
    plistlib.dump(kept, file, fmt=plistlib.FMT_BINARY)
END
  # They have what was in it before.
  killall cfprefsd replayd
}
# macOS can hold up whoever reads a file of another app, until somebody has answered. Nothing waits for that here.
within() {
  local seconds=$1 its
  shift
  "$@" & its=$!
  while kill -0 "$its" 2> /dev/null && ((seconds-- > 0)); do sleep 1; done
  kill "$its" 2> /dev/null || true
}
approved() { echo "--- $1" && within 20 plutil -p "$approvals"; }
{
  approved "before"
  within 20 asked_lately "$app"
  approved "after"
} > "$out/approvals.txt" 2>&1

# One voice of macOS says everything: nobody is told from somebody else by how they sound. Luciana is on every Mac, and
# clearer than the others that speak Portuguese.
voices=$(say -v '?' | sed -nE 's/ +pt_BR .*//p')
voice=$(grep -m1 Luciana <<< "$voices" || head -n1 <<< "$voices")
echo "$voice, out of: ${voices//$'\n'/, }"
# Apple's recogniser listens for the language of the computer unless it is told another.
mkdir -p "$data"
echo '{ "caption_language": "pt-BR" }' > "$data/settings.json"
turns=0
says() {
  local who=$1 text=$2 sound="$work/$turns.wav"
  say -v "$voice" -o "$sound" --data-format=LEI16@48000 "$text"
  printf '%s\t%s\t%s\n' "$who" "$sound" "$text" >> "$work/says"
  turns=$((turns + 1))
}
for _ in $(seq "${TALKS:-1}"); do
  says "Ana Lima" "Bom dia, gente. Hoje nós vamos fechar o painel novo e depois olhar os alertas que chegaram de madrugada."
  says "Davi" "Pode deixar comigo. Eu termino o relatório até o fim da tarde e mando para vocês antes do jantar."
  says "Caio Reis" "Perfeito. Então amanhã a gente apresenta o resultado para o cliente e combina os próximos passos."
  says "Ana Lima" "Combinado. Obrigada pela ajuda de todos, e até a próxima semana."
done
# The user has closed the huddle's window and is still in it. Nobody can tell who this is. No sentence has a number: the
# model writes some of them as figures.
says "Others" "Só mais uma coisa: eu vou chegar um pouco mais tarde amanhã, mas podem começar sem mim."
node page/sim/huddle.mjs write "$work/says" "$work/open.json"
node page/sim/huddle.mjs write "$work/says" "$work/closed.json" inside

failures=0
wrong() { echo "WRONG $1"; failures=$((failures + 1)); }
of_the_app() { osascript -e "tell application \"System Events\" to tell process \"Kikimimi\" to $1"; }
has_windows() { [[ $(of_the_app "count windows") == "$1" ]]; }
# What the app's window has for a screen reader, one part a line. With words, it presses the first button that has them.
parts() {
  osascript - "${1:-}" << 'END'
on run {soughtText}
  set allText to ""
  tell application "System Events" to tell process "Kikimimi"
    repeat with onePart in (get entire contents of window 1)
      try
        set partText to role of onePart
        try
          set partText to partText & " " & (name of onePart as text)
        end try
        try
          set partText to partText & " " & (value of onePart as text)
        end try
        try
          set partText to partText & " " & (description of onePart as text)
        end try
        set allText to allText & partText & linefeed
        set isButton to partText starts with "AXButton" or partText starts with "AXRadioButton"
        if soughtText is not "" and isButton and partText contains soughtText then
          click onePart
          return "pressed " & partText
        end if
      end try
    end repeat
  end tell
  return allText
end run
END
}
# What is asked for while the page draws itself again can be missing.
press() {
  local _
  for _ in 1 2 3; do
    if parts "$1" | grep -q "^pressed"; then return; fi
    sleep 3
  done
  return 1
}
# If macOS asks all the same, this presses "Allow", as somebody would who sits there, and says so. It answers nothing
# else: what the user allowed an app has to hold.
answers() {
  exec osascript << 'END'
repeat
  delay 3
  tell application "System Events"
    repeat with asking in (every process whose name is "UserNotificationCenter")
      try
        set asked to (value of static texts of window 1 of asking) as text
        if asked contains "window picker" then
          click (first button of window 1 of asking whose name starts with "Allow")
          log "It asked, and was allowed: " & asked
        end if
      end try
    end repeat
  end tell
end repeat
END
}
# The screen, a moment after the stand-in told this. Never when it ended without.
shot() {
  until grep -q "^[0-9]* $2\$" "$out/$1-slack.txt" 2> /dev/null; do
    kill -0 "$huddle" 2> /dev/null || return 0
    sleep 0.2
  done
  sleep 1
  screencapture -x "$out/$1-$3.png" || true
}
# A Mac that has just built the app and got two new ones goes on being busy with them, and is too slow to tell anything
# by. This waits until less is going on than it has processors, for some minutes at the most.
calms_down() {
  local _ load
  for _ in $(seq 40); do
    load=$(sysctl -n vm.loadavg | awk '{ print $2 }')
    if awk "BEGIN { exit !($load < $(sysctl -n hw.ncpu)) }"; then break; fi
    sleep 6
  done
  echo "the load is $load, with $(sysctl -n hw.ncpu) processors"
}
round() {
  local huddle called
  calms_down
  open --stdout "$out/$1-app.txt" --stderr "$out/$1-app.txt" "$app"
  sleep 10
  has_windows 1 || wrong "the app did not open its window"
  if [[ $1 == closed ]]; then
    of_the_app 'click (first button of window 1 whose subrole is "AXCloseButton")' || true
    sleep 5
    has_windows 0 || wrong "the window did not close, or the app ended with it"
  fi
  open -n -W --stdout "$out/$1-slack.txt" --stderr "$out/$1-slack.txt" "$slack" --args "$work/$1.json" "$another" & huddle=$!
  # The card, and then the huddle.
  sleep 15
  screencapture -x "$out/$1-card.png" || true
  shot "$1" "Ana Lima camera on" cameras
  if [[ $1 == open ]]; then
    shot "$1" "window covered" covered
  else
    shot "$1" "window stands" moved
  fi
  shot "$1" "Ana Lima screen on" screen
  if [[ $1 == open ]]; then
    shot "$1" "window minimised" minimised
    shot "$1" "window back" back
  fi
  shot "$1" "Davi camera off" camera-off
  wait "$huddle" || wrong "the stand-in for Slack did not end well"
  # The card that rang is no huddle, and the app noted how it is built.
  ditto "$data/slack-windows.txt" "$out/$1-windows.txt" || true
  grep -q '"answer"' "$out/$1-windows.txt" || wrong "the card that rang was not noted"
  node page/sim/huddle.mjs check "$data/recordings" "$work/$1.json" "$out/$1-slack.txt" || wrong "the $1 huddle"
  # A click on the app in the Dock says the same to it.
  open "$app"
  sleep 3
  has_windows 1 || wrong "the window did not come back"
  screencapture -x "$out/$1-after.png" || true
  # The recording opens, and the app goes on answering.
  # Nothing in Slack's large window says whom the huddle is with, so the recording has no name of its own there.
  [[ $1 == open ]] && called="#deploy" || called="Slack huddle ·"
  press "$called" || wrong "the recording is not in the list"
  sleep 5
  screencapture -x "$out/$1-opened.png" || true
  parts > "$out/$1-opened.txt" || true
  grep -q "termino o relatório" "$out/$1-opened.txt" || wrong "the recording did not open"
  press "Settings" || wrong "there is no way to the settings"
  sleep 5
  screencapture -x "$out/$1-settings.png" || true
  parts > "$out/$1-settings.txt" || true
  grep -q "Every huddle with somebody else" "$out/$1-settings.txt" || wrong "the settings did not open"
  ditto "$data/recordings" "$out/$1" || true
  pkill -x Kikimimi || wrong "the app was not open any more"
  rm -rf "$data/recordings" "$data/slack-windows.txt"
}
answers > "$out/asked.txt" 2>&1 & answering=$!
ends() {
  kill "$answering" 2> /dev/null || true
  # What macOS writes down of a program that broke off.
  ditto "$HOME/Library/Logs/DiagnosticReports" "$out/broke-off" 2> /dev/null || true
}
trap ends EXIT
round open
plutil -replace CFBundleVersion -string "0.0.2" "$app/Contents/Info.plist"
scripts/sign-mac.sh "$app" || wrong "the app could not be signed to stay"
codesign -d -r- "$app"
round closed
approved "at the end" >> "$out/approvals.txt" 2>&1 || true
cat "$out/approvals.txt" "$out/asked.txt"
[[ $failures == 0 ]] && echo "the huddles are right"
exit "$failures"
