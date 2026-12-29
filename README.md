<img src="docs/pictures/kikimimi.png" width="440" alt="ききみみ, Kikimimi: a fox in lavender with one ear up">

# Kikimimi

An ear pricked up to listen. A desktop app that opens Google Meet inside itself and records the calls taken there: one
video of everybody, the sound and each camera in a file of its own, and a transcript with everyone's name, read from
Meet's captions. It records the huddles of Slack's app too, and writes them down on your Mac. Everything stays on the
computer, unless you send a recording to a Discord or Slack channel, or have copies kept in a folder that Google Drive
keeps in step. No bot joins the call, and there is no server.

It is for macOS 14 or newer, in English and in Brazilian Portuguese: as the computer is, unless you choose in Settings.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/home-dark.png">
  <img src="docs/pictures/home.png" alt="The home screen: the day's meetings with the next one to join, the week, and the last recordings with a Slack huddle among them">
</picture>

> **Ask everybody first.** From the first launch on, the app records every call you join and every huddle in Slack's app
> until you turn that off in Settings, and it tells nobody there. In many places the law asks for the consent of the
> people you record, and your employer may have rules of its own.

It is in daily use, on real calls. It reads Meet's own page and Slack's window, so it may stop working whenever Google
or Slack changes them. What was not tried yet is under "Known gaps" in [how it is
built](docs/architecture/ARCHITECTURE.md).

## Install

There is no ready-made app to download: it is built on your own Mac, which takes some minutes. It needs
[Rust](https://rustup.rs), Node 24 or newer and Xcode's command line tools.

```bash
git clone https://github.com/imgabrieldev/kikimimi
cd kikimimi
scripts/install-mac.sh
```

The script puts `Kikimimi.app` in `/Applications`. For a newer version, quit the app with ⌘Q, then `git pull` and run
the script again.

On the first launch, connect your Google account. A passkey does not work inside the app: choose the password. macOS
asks for the camera and the microphone. What you answer holds for the next version too: the script signs the app with a
certificate that it makes once, on your Mac.

The one video of each call is made by `ffmpeg`: `brew install ffmpeg`. On a Mac with an Intel chip Homebrew builds it
from its source, which takes an hour or more. Without it the app records and plays a call the same, and has nothing to
download or to send. Until it is there a huddle has no sound, no words and no copy in Drive, and goes on taking the
700 MB an hour that it is recorded in.

## Accounts

"Connect an account", beside the screens or in Settings, asks what to connect: Google, as many accounts as you have
there, or Slack, for its huddles. Discord, Microsoft Teams and Zoom stand there too, as not supported yet.

The app opens Meet's first page with each Google account by itself, every ten minutes and where you do not see it, and
shows the day's meetings of all of them in one list. A meeting of that list opens with the account that has it, and a
link that you paste with the one you pick beside it. During a call no other page is opened.

Meet's page is in sight only in a call, or when you ask for it.

## Where things are

In `~/Library/Application Support/dev.imgabriel.meeting-recorder/`:

| | |
|---|---|
| `recordings/<when>-<code>/` | one folder a call: `video.mp4`, `sound.mp4`, `camera-NN.mp4`, `transcript.md`, `transcript.json` and the log it is made from, `events.jsonl`, when each piece arrived, `pieces.jsonl`, and `recording.json`. While a huddle goes on, its two sides are apart, in `others.pcm` and `own.pcm` |
| `catalog.db` | the index of the list and the search. Deleting it is safe: it is made again from the folders |
| `settings.json` | what is chosen in Settings: the name, the languages, light or dark, the backup folder |
| `accounts.json` | the number, the name and the address of each account |
| `sending.json` | the channels, which meeting goes to which, and how each sending went. **It has the keys of the channels**, and only you can read it |
| `speech/` | the speech model that writes huddles down (below). When it is deleted it is fetched again |
| `sending/` | the videos that are being made or are on their way to a channel. None stays there |
| `google-client.json` | put there by hand, for the calendar (below) |
| `google-token.json` | the calendar's permission, read only |
| `signing/` | the certificate that the app is signed with, its key and its password. **With them a program can pass for this one before macOS**, and only you can read them. When it is deleted, macOS asks for everything again after the next install |
| `slack-windows.txt` | how Slack's windows are built when Slack makes a sound and the app finds nobody in them: which parts they have, with no text and no name. It is for teaching the app what it does not know yet, and deleting it is safe |

The Google session of each account is kept by WebKit, in the user's Library. **It opens the whole account**, to any
program that runs as the same user. "Remove", in Settings, ends it at Google and erases it here.

## A recording

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/recording-dark.png">
  <img src="docs/pictures/recording.png" alt="A recording: everybody's camera side by side, who spoke when, and the transcript, which follows">
</picture>

After each call the app makes one `.mp4` with everybody in it, and shows how far it is. It stops during another call,
and goes on after it. "Download" puts a copy in Downloads. Where no camera is on, the picture has the day and the hour.

**A recording is kept until you delete it.** The app never does that by itself. An hour of call takes up to about 560 MB
for the video alone.

While Meet has you muted, your microphone is silent in the video. Meet hides its buttons when the pointer rests, and the
app cannot see then whether you are muted. Of those moments the video has only what you said that got a caption. A guest
who types "You" as their name and has no camera on is taken for you: their words stand under your name, and in those
moments they let your microphone in. **`sound.mp4` may still have what you said while muted.**

The copy in Google Drive is a folder there called `Meeting Recorder`. It has the sound, the cameras and the transcript,
and not the video.

## Sending to Discord or Slack

A meeting that was recorded on two days shows up in Meetings, under "Meetings that repeat". Pick a channel there, and
from then on the video of each recording of it is posted when the call ends, with the transcript if you turn it on. Any
recording can also be sent by hand, from its own page. Everybody in the channel can watch it. With the video go the
meeting's name, when it was and who spoke, and never its Meet link.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/meetings-dark.png">
  <img src="docs/pictures/meetings.png" alt="The meetings that repeat, each with the channel that its recordings go to">
</picture>

Channels are added in Settings:

- **Discord**: in the channel's settings, Integrations, Webhooks, make one and paste its address. A file there has up
  to 20 MB, so a long call goes in several. For one thread, or a post of a forum, end the address with
  `?thread_id=` and the thread's id.
- **Slack**: a button opens Slack's page for making a bot, with everything filled in. Install it in your workspace and
  paste the token that starts with `xoxb-`. Some workspaces need an administrator to approve it. In a private channel,
  write `/invite @Kikimimi` first.

A call shorter than a minute, or that nobody else joined, is not posted automatically.

## Slack huddles

Slack runs huddles in an app of its own, and Kikimimi records them there from the outside, by itself: what Slack plays
is the others, your microphone is you, and Slack's window says who is there and who speaks. No other sound of the Mac is
in it. You start and answer huddles in Slack, as before.

It needs macOS 14.2 and Slack's own app, not a browser. macOS asks for two things more than for a call: to hear what
Slack plays, and to read its window, for the names. Settings has a button for each, and says what is missing without it.
Use headphones, or your microphone hears the others too. The names are in the huddle's own window, so leave that open:
without it the recording goes on, and whoever speaks is "Others".

Kikimimi has to be open, but its window does not: closing it ends a Meet call, and the app goes on listening for
huddles. A click on it in the Dock brings the window back, and ⌘Q quits.

The words come after the huddle, from a speech model on your Mac. It is fetched once, by itself, when you have Slack's
app: about 670 MB. It knows Portuguese, English and 23 more languages, and tells by itself which one it hears.
Portuguese with an accent can come out as English.

A huddle has no pictures. None goes to a channel by itself: open it and press "Send". What you send, download or copy
has your voice and your words only where Slack showed you speaking, since your microphone is recorded while you are
muted too. The recording has all of it, and so has its copy in Drive. An hour takes about 700 MB while it goes on, and
about 70 MB after, with its video.

## The calendar

The day's meetings come from Meet's own first page, with each account that is connected. There is nothing to set up.
That page gives titles and times, and no guests.

If you want the guests too, or a list that does not depend on how Meet's page looks, you can connect Google Calendar. It
is of one Google account: the meetings of the others go on coming from Meet's page. You make a client for it yourself:

1. In the [Google Cloud console](https://console.cloud.google.com), create a project and turn on the Google Calendar
   API.
2. In the consent screen, add your own account as a test user. While that screen says "Testing", Google ends the
   permission after seven days, and the app asks you to connect again.
3. Create an OAuth client of the type **Desktop app** and download its JSON.
4. Save it as `google-client.json` in the folder above, and press Connect in Settings.

The button is only there once the file is.

## Work on it

```bash
cargo test                                       # the core
(cd page && npm ci && npm test)                  # the script that reads Meet's page, and the screens
scripts/simulate.sh --hl=pt --keep=/tmp/calls    # a call of three people in Chromium, recorded and measured
scripts/simulate.sh --dead --keep=/tmp/calls     # another, in which a camera stops
(cd page && npm run screens -- /tmp/calls)       # the app's screens over those two recordings
scripts/video.sh /tmp/calls                      # one video of each, sent to a stand-in and measured
scripts/huddle.sh turns.tsv /tmp/speech          # a huddle that is played to the core, written down and measured
scripts/mac-huddle.sh /tmp/huddles               # the app beside a stand-in for Slack, on a Mac that nobody uses
scripts/linux-app.sh /tmp/calls /tmp/pictures    # the app itself on Linux over those recordings, a picture of each tab
scripts/linux-accounts.sh /tmp/pictures          # the same with two accounts, where Google is a stand-in
scripts/mutants.py                               # breaks the rules one by one and says which tests notice
```

What `turns.tsv` has is at the top of `scripts/huddle.sh`. The Mac that nobody uses is one that GitHub lends: that run
is in `.github/workflows/mac.yml`. Beside it `tests.yml` runs the tests, the calls and the screens on Linux, and both
run at every push. All but `npm test` and the two for Linux need `ffmpeg`, and the calls and the screens need Chromium
too. Where that has another name, say which: `CHROMIUM="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"`.
The two for Linux need the libraries that Tauri builds on there (WebKitGTK), Xvfb, xdotool and ImageMagick. The one with
accounts also needs openssl, and a system where a user may make namespaces.

The people in the pictures above are drawn. `cargo build -p recorder-core` and
`(cd page && npm run pictures -- ../docs/pictures)` take them again.

[How it is built](docs/architecture/ARCHITECTURE.md) says how the parts go together, what was decided and why, and what
is still wrong.

## License and credits

[MIT](LICENSE). Parts of what reads Meet's page come from meeting-assistant, by
[Lucas Henrique Diniz](https://github.com/LucasHenriqueDiniz), with permission, and from
[MeetCat](https://github.com/onevcat/MeetCat), by Wei Wang. How a huddle is heard and its window read was learned from
[hex](https://github.com/anomalyco/hex), by Christopher Langton. The speech model is NVIDIA's
[Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3). The names in the videos are written in Inter. `NOTICE`
has the terms of each.

Kikimimi is not made or endorsed by Google, Discord or Slack.
