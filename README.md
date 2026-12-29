<p align="center">
  <img src="docs/pictures/kikimimi.png" width="440" alt="ききみみ, Kikimimi: a fox in lavender with one ear up">
</p>

# Kikimimi

Records and transcribes your Google Meet calls and Slack huddles. Free, self-hosted, no subscription.

It is an app for the Mac, and what it records stays there. No bot joins your calls. The name, ききみみ, is an ear pricked
up to listen.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/home-dark.png">
  <img src="docs/pictures/home.png" alt="The home screen: the day's meetings with the next one to join, the week, and the last recordings with a Slack huddle among them">
</picture>

## What it does

- Opens Google Meet inside itself, and makes one video of everybody from each call you take there.
- Records the huddles of Slack's app by itself: the sound, the words, and the cameras and shared screens that Slack
  shows.
- Writes a transcript with everyone's name.
- Works with several Google accounts at once, and shows the day's meetings of all of them in one list.
- Sends a recording to a Discord or Slack channel, also by itself for meetings that repeat.
- Keeps everything on your Mac until you delete it. Copies go to a folder of Google Drive only if you choose one.
- Is in English and in Brazilian Portuguese.

> **Ask everybody first.** From the first launch on, the app records every call you join and every huddle in Slack's app
> until you turn that off in Settings, and it tells nobody there. In many places the law asks for the consent of the
> people you record, and your employer may have rules of its own.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/imgabrieldev/kikimimi/main/scripts/get-mac.sh | bash
```

This puts the newest version of `Kikimimi.app` in `/Applications`. It needs:

- macOS 14 or newer, and 14.2 for huddles. Apple's transcription needs macOS 26 and an Apple chip, and
  [on other Macs](docs/guide.md#the-transcript) the transcripts are made in another way
- `ffmpeg`, which makes the videos and the sound of huddles ([without it](docs/guide.md#without-ffmpeg)):
  `brew install ffmpeg`

On the first launch:

- Connect your Google account. A passkey does not work inside the app: choose the password.
- macOS asks for the camera and the microphone. For huddles it also asks to hear what Slack plays, to read its window
  and to film it. Your answers hold for the next versions too.

From then on the app updates itself. You can turn that off in Settings.

You can also [build it yourself](CONTRIBUTING.md#build-it-yourself).

## Read more

- [The guide](docs/guide.md): accounts, recordings, channels, huddles, where the files are, and how to make
  `google-client.json` for Google Calendar.
- [How it is built](docs/architecture/ARCHITECTURE.md): the parts, the decisions, and what is still wrong or was not
  tried yet, under "Known gaps".
- [Contributing](CONTRIBUTING.md): how to build it, the tests and the tools.

The app is in daily use, on real calls. It reads Meet's own page and Slack's window, so it may stop working whenever
Google or Slack changes them.

## License and credits

[MIT](LICENSE). Parts of what reads Meet's page come from meeting-assistant, by
[Lucas Henrique Diniz](https://github.com/LucasHenriqueDiniz), with permission, and from
[MeetCat](https://github.com/onevcat/MeetCat), by Wei Wang. How a huddle is heard and its window read was learned from
[hex](https://github.com/anomalyco/hex), by Christopher Langton. The speech model that the app fetches is NVIDIA's
[Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3). The names in the videos are written in Inter.
[NOTICE](NOTICE) has the terms of each.

Kikimimi is not made or endorsed by Google, Discord or Slack.
