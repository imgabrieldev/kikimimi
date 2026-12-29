# Guide

What to know after [installing Kikimimi](../README.md#install).

- [Accounts](#accounts)
- [A recording](#a-recording)
- [The transcript](#the-transcript)
- [Your microphone while you are muted](#your-microphone-while-you-are-muted)
- [Without ffmpeg](#without-ffmpeg)
- [Sending to Discord or Slack](#sending-to-discord-or-slack)
- [Slack huddles](#slack-huddles)
- [A copy in Google Drive](#a-copy-in-google-drive)
- [The calendar](#the-calendar)
- [Updates](#updates)
- [Where things are](#where-things-are)

The app is in the language of your computer, English or Brazilian Portuguese. You can also choose one in Settings.

## Accounts

"Connect an account" is beside the screens and in Settings. It asks what to connect:

- **Google**, for Meet. You can connect as many accounts as you have.
- **Slack**, for its huddles.
- Discord, Microsoft Teams and Zoom are in the list too, as not supported yet.

A passkey does not work inside the app. Choose the password when Google asks.

The app opens Meet's first page with each Google account by itself, every ten minutes and where you do not see it. It
shows the day's meetings of all of them in one list.

- A meeting of the list opens with the account that has it.
- A link that you paste opens with the account you pick beside it.
- During a call no other page is opened.
- Meet's page is in sight only in a call, or when you ask for it.

"Remove", in Settings, ends the account's session at Google and erases it on your Mac.

## A recording

<picture> <source media="(prefers-color-scheme: dark)" srcset="pictures/recording-dark.png"> <img
src="pictures/recording.png" alt="A recording: everybody's camera side by side, who spoke when, and the transcript,
which follows"> </picture>

A Meet call that you take inside the app is recorded with:

- the sound, and each camera in a file of its own
- who was there and who spoke when. Whoever has no camera on is in the player with the picture they have in Meet, or
  with their initials, and whoever speaks has a border
- [a transcript](#the-transcript) with everyone's name
- one `.mp4` with everybody in it, which the app makes after the call

The app shows how far that video is. It stops making it during another call, and goes on after it. Whoever
has no camera on is in it with their picture or their initials, and whoever speaks has a border. "Download" puts a copy
in Downloads.

**A recording is kept until you delete it.** The app never does that by itself. An hour of call takes up to about 560 MB
for the video alone.

## The transcript

What was said is written down after the call or the huddle ends, on your Mac, and the video waits for that. Nothing of a
recording goes to Apple or to anybody else for it. In Settings, under "Transcription", you choose who does it:

| | what it needs |
|---|---|
| **Apple's transcription**, unless you choose another | macOS 26 and an Apple chip. macOS fetches the language once |
| **Kikimimi's own**, which is NVIDIA's Parakeet | about 670 MB, which the app fetches once |
| **Meet's captions** | nothing. A huddle has none, so Kikimimi's own writes that down |

**Apple's does not work with an Intel chip or with an older macOS,** nor in a language that it does not know or that
macOS cannot fetch. Calls keep Meet's captions then, and Kikimimi's own writes the huddles down. Settings say so, and
you can choose Kikimimi's own for the calls too. When Apple's works and goes wrong with a single recording, Kikimimi's
own writes that one down, if the app has fetched it already.

**Choose the language people speak,** in the same place. Meet's captions and Apple's listen for that one, and with
another the transcript comes out wrong. Kikimimi's own tells by itself what it hears. It knows Portuguese, English and
23 more languages, and Portuguese with an accent can come out as English.

**In every call the app turns Meet's captions on,** because they say who is speaking. They are also the transcript until
the call is written down, and stay there when that goes wrong.

**To have a recording written down again,** open it and press "Write it down again" below the transcript. It is done by
what you have chosen in Settings at that moment. If that is Meet's captions, a call goes back to them. Older recordings
stay as they are until you do this.

## Your microphone while you are muted

While Meet has you muted, your microphone is silent in the video, and what you say is not in the text that you send or
copy. **`sound.mp4` may still have it, and so may the transcript on your Mac.** Both are in
[the copy in Google Drive](#a-copy-in-google-drive) too.

Two things to know about the video and that text:

- Meet hides its buttons when the pointer rests, and the app cannot see then whether you are muted. Of those moments
  they have only what you said that got a caption.
- A guest who types "You" as their name and has no camera on is taken for you. Their words can stand under your name,
  and in those moments they let your microphone in.

For huddles, see [what has your voice](#what-has-your-voice).

## Without ffmpeg

`ffmpeg` makes the one video of each call, and the sound and the pictures of a huddle. Install it with
`brew install ffmpeg`. On a Mac with an Intel chip Homebrew builds it from its source, which takes an hour or more.

Until it is there:

- A call is recorded and plays the same, and has nothing to download or to send. Its transcript is Meet's captions.
- A huddle has no sound, no words and no copy in Drive. It goes on taking the 700 MB an hour that it is recorded in.
- A huddle has no pictures, and those do not come later.

## Sending to Discord or Slack

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="pictures/meetings-dark.png">
  <img src="pictures/meetings.png" alt="The meetings that repeat, each with the channel that its recordings go to">
</picture>

**By itself.** A meeting that was recorded on two days shows up in Meetings, under "Meetings that repeat". Pick a
channel there. From then on the video of each recording of it is posted once it is made, after the call, with the
transcript if you turn it on. A call shorter than a minute, or that nobody else joined, is not posted automatically.

**By hand.** Any recording can be sent from its own page.

Everybody in the channel can watch it. With the video go the meeting's name, when it was and who spoke, and never its
Meet link.

You add channels in Settings.

### A Discord channel

1. In the channel's settings, open Integrations, then Webhooks, and make one.
2. Paste its address in the app.

A file there has up to 20 MB, so a long call goes in several. For one thread, or a post of a forum, end the address with
`?thread_id=` and the thread's id.

### A Slack channel

1. A button opens Slack's page for making a bot, with everything filled in.
2. Install the bot in your workspace. Some workspaces need an administrator to approve it.
3. Paste the token that starts with `xoxb-` in the app.

In a private channel, write `/invite @Kikimimi` first.

## Slack huddles

You start and answer huddles in Slack, as before. Kikimimi records them from the outside, by itself:

- What Slack plays is the others.
- Your microphone is you.
- Slack's window says who is there and who speaks.
- A film of that window has every camera and every shared screen, also one that is turned on in the middle.

No other sound of the Mac is recorded, and nothing else of the screen. When the huddle is inside Slack's large window,
only that part of it is filmed.

### What it needs

- macOS 14.2 or newer.
- Slack's own app. A huddle in a browser is not recorded.
- Three permissions more than a call: to hear what Slack plays, to read its window, for the names, and to film it, for
  [the pictures](#the-pictures). Settings has a button for each, and says what is missing without it.
- [ffmpeg](#without-ffmpeg).

### The pictures

Without the permission to film, a huddle has its sound and its words. To allow it:

1. In Settings, under "Slack huddles", press "Allow" at the last step.
2. macOS opens its list, "Screen & System Audio Recording". Before macOS 15 it is called "Screen Recording". Switch
   Kikimimi on in it. If there are two lists, it is the upper one. Kikimimi is in the lower one for the sound.
3. macOS says that Kikimimi has to be quit first. Choose "Quit & Reopen". If you choose "Later", quit it with ⌘Q and
   open it again yourself. There are no pictures before that.

What macOS shows and asks then:

- **While Kikimimi films there is a purple sign in the menu bar.** The huddle's window has a purple button too, in the
  place of its three buttons.
- **About once a month macOS asks whether Kikimimi may go on.** It says that the app "is requesting to bypass the system
  private window picker and directly access your screen and audio". That is this same permission. macOS 14 does not ask.

The huddle's window may lie under other windows. While it is minimized, hidden or on another desktop, there are no
pictures of it, and nothing says who speaks. The recording shows everybody's face for as long.

### During a huddle

- **Use headphones**, or your microphone hears the others too.
- **Leave the huddle's window open.** The names and the pictures are in it. Without it the recording goes on, and
  whoever speaks is "Others".
- Kikimimi has to be open, but its window does not. Closing the window ends a Meet call, and the app goes on listening
  for huddles. A click on it in the Dock brings the window back, and ⌘Q quits.
- When recording huddles is off, or Slack's app is not on the Mac, closing the window quits the app.
- The recording ends by itself about five seconds after you leave the huddle. It can take longer when the huddle's
  window was closed.

### The words

The words come after the huddle. What you chose for [the transcripts](#the-transcript) writes them down, on your Mac, or
Kikimimi's own where that one cannot. The app fetches its own only when it is needed: once, about 670 MB.

### What has your voice

Your microphone is recorded while you are muted too. The recording has all of it, and so has its copy in Drive.

What you send, download or copy has your voice and your words only where Slack showed you speaking.

### Sending and size

No huddle goes to a channel by itself: open it and press "Send".

An hour takes about 700 MB while it goes on, and about 70 MB after, with its video. The pictures take up to 1.1 GB more,
and a video that has them up to 560 MB.

## A copy in Google Drive

In Settings you can choose a folder that Google Drive keeps in step. The app makes a folder there called
`Meeting Recorder`, with the sound, the cameras, the film of a huddle and the transcript of each recording, and without
the video.

## The calendar

The day's meetings come from Meet's own first page, with each account that is connected. There is nothing to set up.
That page gives titles and times, and no guests.

You can connect Google Calendar if you want the guests too, or a list that does not depend on how Meet's page looks. It
is of one Google account: the meetings of the others go on coming from Meet's page. You make a client for it yourself:

1. In the [Google Cloud console](https://console.cloud.google.com), create a project and turn on the Google Calendar
   API.
2. In the consent screen, add your own account as a test user. While that screen says "Testing", Google ends the
   permission after seven days, and the app asks you to connect again.
3. Create an OAuth client of the type **Desktop app** and download its JSON.
4. Save it as `google-client.json` in [the app's folder](#where-things-are), and press Connect in Settings.

The button is only there once the file is.

## Updates

Kikimimi looks for a newer version when it opens and every six hours, and updates itself. It closes and opens again:

- soon after you open it, unless you click "Not now"
- or when nobody has used the Mac for two minutes

It never does that during a call or a huddle, nor while a video is being made or something is on its way to a channel.
By itself it also waits while a meeting is about to begin, and for what you typed and did not save yet.

It comes back as it was: the same place on the screen, the same tab, the same recording. If you were working in another
app, it stays behind that one. If its window was closed, it stays closed.

Settings, under "Updates", says which version you have and has "Check for updates". With "Update by itself" turned off,
the app asks each time it opens.

- **A new version that does not start does not stay.** After a minute the one before it is back, and the app does not
  try that version again by itself. If you restart the Mac in that minute and Kikimimi does not open any more, install
  it as [the first time](../README.md#install). Your recordings stay.
- **When macOS does not let it change what is in Applications**, allow Kikimimi in System Settings, Privacy & Security,
  App Management. Then click "Update".
- **When Kikimimi says that it cannot change what is in Applications**, your user of the Mac may not do that. Ask
  whoever installed it to update it.
- **When it could not be signed**, install the new version as [the first time](../README.md#install).

The app asks GitHub for the newest version, and sends nothing about you or your recordings.

## Where things are

In `~/Library/Application Support/dev.imgabriel.meeting-recorder/`:

| | |
|---|---|
| `recordings/<when>-<code>/` | one folder a call, with the files below |
| `catalog.db` | the index of the list and the search. Deleting it is safe: it is made again from the folders |
| `settings.json` | what is chosen in Settings: the name, who writes the transcripts, the languages, light or dark, the backup folder, whether the app updates by itself |
| `accounts.json` | the number, the name and the address of each account |
| `sending.json` | the channels, which meeting goes to which, and how each sending went. **It has the keys of the channels**, and only you can read it |
| `speech/` | the speech model of Kikimimi's own [transcription](#the-transcript). It stays when you change to Apple's. When it is deleted, it is fetched again only if it is needed |
| `sending/` | the videos that are being made or are on their way to a channel. None stays there |
| `updates/` | a newer version on its way, and the one before it until the new one has opened. Leave it alone while the app is closing or opening |
| `google-client.json` | put there by hand, for [the calendar](#the-calendar) |
| `google-token.json` | the calendar's permission, read only |
| `signing/` | the certificate that the app is signed with, its key and its password (below) |
| `slack-windows.txt` | how Slack's windows are built (below). Deleting it is safe |

The folder of a recording has:

| | |
|---|---|
| `video.mp4` | the one video of everybody |
| `sound.mp4` | the sound |
| `camera-NN.mp4` | each camera |
| `face-NN.jpg` | the picture in Meet of who had no camera on |
| `window.mp4`, `window.2.mp4` | the film of a huddle's window, which can have several parts |
| `transcript.md`, `transcript.json` | the transcript |
| `events.jsonl` | the log that the transcript is made from |
| `pieces.jsonl` | when each piece arrived |
| `recording.json` | what the recording is |
| `others.pcm`, `own.pcm` | the two sides of a huddle, apart, while it goes on |

**Google's sessions.** WebKit keeps the session of each account, in your Library. **It opens the whole account**, to any
program that runs as the same user. "Remove", in Settings, ends it.

**`signing/`.** The certificate is made once, on your Mac, when the app is installed. Each new version is signed with
it, so that macOS keeps your answers. **With these files a program can pass for this one before macOS**, and only you can
read them. When the folder is deleted, macOS asks for everything again after the next version.

**`slack-windows.txt`.** The app writes it when Slack makes a sound and nobody is found in its windows. It says which
parts the windows have, with no text and no name. It is for teaching the app what it does not know yet.
