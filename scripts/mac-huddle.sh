#!/usr/bin/env bash
# Installs the app on a Mac, takes a huddle in a stand-in for Slack (page/sim/slack), and measures what the app made of it:
# who was there, what each of them said, and that the user is not taken for the others. Then it signs the app a second
# time with something else in it, as a newer version has, and does it all again with the app's window closed: what macOS
# allowed has to hold, and the app has to go on without its window.
#   scripts/mac-huddle.sh <folder for what came of it>
# TALKS=3 has them say the same three times, which tells more of what a sound system that stumbles does to it.
# ⚠️ For a Mac that nobody uses, such as the ones that GitHub lends. It puts a stand-in where Slack is, changes the sound
# devices, and writes what the user would allow into macOS's own list, which System Integrity Protection does not let it.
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
allow "$app" Microphone Camera AudioCapture Accessibility

# One voice of macOS says everything: nobody is told from somebody else by how they sound. Luciana is on every Mac, and
# clearer than the others that speak Portuguese.
voices=$(say -v '?' | sed -nE 's/ +pt_BR .*//p')
voice=$(grep -m1 Luciana <<< "$voices" || head -n1 <<< "$voices")
echo "$voice, out of: ${voices//$'\n'/, }"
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
node page/sim/huddle.mjs write "$work/says" "$work/huddle.json"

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
round() {
  open --stdout "$out/$1-app.txt" --stderr "$out/$1-app.txt" "$app"
  sleep 10
  has_windows 1 || wrong "the app did not open its window"
  if [[ $1 == closed ]]; then
    of_the_app 'click (first button of window 1 whose subrole is "AXCloseButton")' || true
    sleep 5
    has_windows 0 || wrong "the window did not close, or the app ended with it"
  fi
  open -n -W --stdout "$out/$1-slack.txt" --stderr "$out/$1-slack.txt" "$slack" --args "$work/huddle.json" & local huddle=$!
  # The card, and then the huddle.
  sleep 15
  screencapture -x "$out/$1-card.png" || true
  sleep 25
  screencapture -x "$out/$1.png" || true
  wait "$huddle" || wrong "the stand-in for Slack did not end well"
  # The card that rang is no huddle, and the app noted how it is built.
  ditto "$data/slack-windows.txt" "$out/$1-windows.txt" || true
  grep -q '"answer"' "$out/$1-windows.txt" || wrong "the card that rang was not noted"
  node page/sim/huddle.mjs check "$data/recordings" "$work/huddle.json" "$out/$1-slack.txt" || wrong "the $1 huddle"
  # A click on the app in the Dock says the same to it.
  open "$app"
  sleep 3
  has_windows 1 || wrong "the window did not come back"
  screencapture -x "$out/$1-after.png" || true
  # The recording opens, and the app goes on answering.
  press "#deploy" || wrong "the recording is not in the list"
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
# What macOS writes down of a program that broke off.
trap 'ditto "$HOME/Library/Logs/DiagnosticReports" "$out/broke-off" 2>/dev/null || true' EXIT
round open
plutil -replace CFBundleVersion -string "0.0.2" "$app/Contents/Info.plist"
scripts/sign-mac.sh "$app" || wrong "the app could not be signed to stay"
codesign -d -r- "$app"
round closed
[[ $failures == 0 ]] && echo "the huddles are right"
exit "$failures"
