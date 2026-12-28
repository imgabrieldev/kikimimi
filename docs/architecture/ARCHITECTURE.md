# Architecture: Kikimimi

How the app is built today, why it is so, where it leaves the [house style](https://imgabriel.dev/architecture/), and
what is still wrong.

## The shape

```
page/src/        in Meet's page: reads the toolbar and the captions, records each camera and the sound
   | feed_event, feed_piece (Tauri commands, Meet's pages only)
crates/app/      the window, the menu, the queue between the page and the core. Composition root
   |
crates/core/
  domain/        the call's rules, the transcript, the recording, the calendar's match. Pure
  ports/driven/  what the core asks of the world
  application/   live recording, recovery, finishing, library, completing (rewrite and backup), the one video,
                 sending to a channel
  adapters/driven/    one directory per port, the in-memory one beside the real one
  adapters/driving/   desk (what any window asks), accounts, videos, sending and huddles (its parts about each), feed
                      (the desk over stdin and stdout), cli (replay)
```

The desk is the one entrance for a window. The app, the simulated call and the tests of the screens go through it.

## Ports

| port | conversation | adapters |
|---|---|---|
| `MeetingFeed` | start, stop, and check one recorder | the page (`crates/app/src/pages.rs`), printed lines, memory |
| `AccountPages` | opens, shows and closes an account's page, its sign-in, and ends its session | web views (`crates/app/src/pages.rs`), memory |
| `AccountStore` | who the accounts are | file, memory |
| `RecordingStore` | a recording's files, piece by piece | folder, memory |
| `Catalog` | the list and the search | SQLite, memory |
| `MediaFinisher` | rewrites a recorded file so that it opens at once | `avconvert` on macOS and `ffmpeg` elsewhere, leave as recorded |
| `Backup` | the copy outside the computer | folder, memory |
| `Schedule` | the day's meetings | Google Calendar, memory |
| `SettingsStore` | the user's choices | file, memory |
| `VideoMaker` | one video out of a recording's files, for a size | `ffmpeg`, memory |
| `Downloads` | the folder where people look for what they took out of a program | folder, memory |
| `Messenger` | opens channels with a key, and posts to one | Discord, Slack, memory |
| `OutboxStore` | the channels, which meeting goes to which, how each sending went | file, memory |
| `HuddleRecorder` | which Slack huddles are over, what was said in one, and its sound | hex's folder, memory |
| `HuddleLog` | which huddles were brought in | file, memory |
| `Clock` | now, and how far the user's own time is from UTC | system, by hand |

## Decisions

Each says what holds now. The code's history has how it came to be.

### D1: one recorder for each camera, and one for the sound

A mosaic drawn while recording loses the pictures it did not choose and costs a second encoding. So each camera is
a file, and the mosaic is drawn when it is watched. The sound is one file: the others on the left, the user's
microphone on the right. The one video that can be downloaded or sent is made of these files after the call (D16).

### D2: the sound is the clock

The player never changes a camera's speed to catch up: that makes it worse. A camera more than 60 ms off is placed again
and then left alone for 800 ms.

### D3: the transcript is a fold of every change of every caption row

Meet rewrites a row while a person speaks, and two rows grow at once when two people speak. Following only the
newest row loses words. Every change goes to `events.jsonl`, and the transcript is made from it, the same each time.

### D4: a call is told by what the toolbar has, not by its words or class names

Meet's toolbar is in the user's language, and has the captions on a button of its own or in a dialog. The page reads
both, by the shape of the controls and the icons' names. A departure counts only after 20 s, since the toolbar also
hides.

### D5: the app decides, the page reports

The page says what it sees and records when told. When to begin, when a call has ended and which recorder has died
are rules of the core, where they are tested without a browser.

### D6: the folder is the truth

The catalog can be deleted and is made again. The transcript is made from the log of the call, and `recorder replay`
prints what was said from there once more. A recording that a crash cut is closed at the next launch from what is on the
disk.

A recording is kept until the user deletes it. The app never does that by itself, however old it is and however full
the disk.

### D7: the backup is a folder

The folder that Google Drive for desktop keeps in step. It needs no permission from Google, and only finished
recordings go there. The app suggests that folder and never picks it by itself.

### D8: the captions listen for the language in the settings, chosen again in every call

Meet does not hear which language is spoken: captions in the wrong one are nonsense. The app chooses the one in its
settings once the captions are on. It goes through Meet's own settings, whose options carry the language's code, so the
interface can be in any language. When it cannot, it says so and goes on recording.

Until somebody chooses, it is what is spoken where the computer is: `pt-BR` for a computer in English in Brazil. When
the captions have no language of that place, it is the one the computer is in, and else Meet's own choice is left alone.
That is a guess, and Settings show it.

### D9: the day's meetings come from Meet's own first page

A client for Google Calendar is a lot to set up, and whoever uses the app is signed in to Meet inside it. So the page's
script reads the day's meetings there, out of sight and once for each account (D19). A meeting without a code is joined
by pressing its card. The app never says a day is free on the page's word: it says it found no meetings there.

Google Calendar is an option, for the guests and for a list that does not depend on how the page looks. It is of one
account, and nobody here knows which. With a single account it stands alone. With several, what only the pages showed is
beside it.

### D10: a recording leaves the computer only to a place the user chose

The recordings of a meeting that repeats go to a channel of Discord or Slack by themselves, once the user picked one for
that meeting. What ended before the choice stays, and so does every other recording until somebody sends it by hand. The
transcript is a choice of its own, off at first. The only other way out is the copy in Drive (D7).

What is in the channel is noted after each file, so a sending that stopped goes on where it was. A service that took a
file and whose answer was lost gets it twice: neither has a way to ask.

The keys are in `sending.json`, which only the user reads, and not in the Keychain: each build has another signature,
and macOS would ask for the password at every one of them.

### D11: the video is made by the user's own `ffmpeg`

macOS has nothing ready that puts several cameras in one picture. Doing it with AVFoundation means a second program in
Swift, which cannot be tried without a Mac. `ffmpeg` is the same on macOS and on Linux, where the tests run, and
Homebrew has it. The app says when it is missing, and does everything else without it.

Each stretch with the same people in sight is drawn by a process of its own, and the app itself puts the names on every
picture and counts them. The count is what keeps the picture in step with the sound when cameras come and go.

**Rules out** a video without `ffmpeg`. A Mac without it records, plays and copies as before.

### D12: a series is a Meet code recorded on two days

Meet gives every occurrence of a series the same code, so no calendar is needed to know that a meeting repeats. The
rhythm, daily or on which weekdays, is worked out from the days, and is only shown: the channel goes by the code.

### D13: what is sent has the user's microphone only while the others could hear it

The recording keeps the microphone on a side of its own the whole time, and nobody confirmed that Meet's track is
silent while the button says muted. On the user's computer that is harmless, and in a channel it is not. The video has
it only where Meet's button said it was on, cut a second and a half early, since the page tells late.

Meet hides its toolbar when nobody moves the pointer, and the page then says that it does not know. While it does not,
only what Meet wrote down as said by the user is left in, from two seconds before the caption to just after it, because
Meet writes nothing of somebody who is muted. A word that got no caption is lost from the video, and not from the
recording. When the toolbar left with the button on muted, a caption of the first two seconds after the user muted is of
what they said before, and opens nothing.

A guest can type any name, and "You" is what Meet calls the user. When that name stood under the camera of somebody
else, what is captioned under it is nobody's: it keeps the name Meet wrote, and opens nothing.

What is posted has the meeting's name and never its code, which is the address of the next call too. In the picture
there is the day in place of the name, because the user can give the meeting another when the video is there already.

### D14: the app is called Kikimimi, and its identifier is not

ききみみ is an ear pricked up to listen, and so the icon is a fox with one ear up. "Meet" is Google's, and stays out of
the name.

The bundle's identifier is `dev.imgabriel.meeting-recorder`. macOS keeps the recordings, the settings and the Google
sessions by it: with a new one the app would start from nothing. The folder of the copies in Drive has that name too,
`Meeting Recorder`, since every recording would be copied again into another one.

**Rules out** changing either without moving what is kept there.

### D15: lavender, light or dark as the computer is

The colours are those of the icon, in two sets of the same tones, all of them variables at the top of `ui/style.css`.
Settings can hold the app to one of them. `page/test/colours.test.mjs` measures that what is written can be read in
both.

The choice is applied to the window, and its pages hear it from the engine like any page does, Meet's too. The strip
under the title bar is the window's own ground, so `shell.rs` has the sidebar's colour a second time, and the same test
holds the two together.

### D16: every recording gets its one video by itself, after the call

Whoever downloads a recording should not have to wait for it. So one video of everybody is made after every call, by the
user's own `ffmpeg` (D11), and lies beside the tracks as `video.mp4`. One is made at a time, at a low priority, and the
call that ended last goes first. A recording without one gets it when somebody asks for it.

No video is made during a call, not even one for a channel: on a disk that is nearly full it would take the room that
the recording needs. One that a call finds half made stays where it is, and goes on after the call.

It leaves the computer as it is, so it has the user's microphone only while the others could hear it (D13). A channel
gets that same file when it takes one that large, so what is sent waits for it. Others are made only when the channel
takes less.

The tracks are the truth (D6): the player plays them, and a video that was thrown away is made again. That is why
the copy in Drive does not have it.

**Costs** up to 9.4 MB on the disk for each minute of a call.

### D17: in English and in Brazilian Portuguese

The app opens in the first language of the computer's own list that it is written in, and in English when there is none.
Settings can hold it to one. What a user reads is in that language everywhere: the screens, the menu, the message in a
channel. macOS's questions, for the camera, the microphone and Downloads, are in the computer's own language whatever
Settings say. What the program writes for itself is in English, and the screens say in their own words what a user can
meet of it.

A text is written in English where it is used, and that is its key in `ui/pt-BR.js`. There is no library, since the
screens have no build step. `page/test/language.test.mjs` finds a text without Portuguese, one that nothing uses, and
Portuguese written anywhere else. The core has few texts, and each has its two languages side by side.

What the captions listen for is another choice (D8): that is what people speak, and not what the user reads.

### D18: the screens are drawn again in place, and a double click is one click

The app tells its screens many times a minute how something goes. A button that is made anew between the press and the
release gets no click, and in WebKit neither does one whose text was. A menu that is made anew closes, and the keyboard
is nowhere. So what has a button, a menu or a field in it is made once and shown again, with the few functions of
`ui/parts.js`, and a text that changes is written into the one that is there.

What a click changes comes under the pointer: "Send" is where "Do not send" was, and "Delete for good?" where "Delete"
was. So the second click of a quick double click counts for nothing on any button but the player's, and a key that is
held is pressed once.

### D19: each account has a session of its own, and is read where nobody sees it

People have an account at work and another at home, and want to see the day of both. So each account has a profile of
the engine for itself, whose number is the account's, and a page of Meet in it that comes and goes. It is opened beside
the window, past its edge, and closed once it said its meetings: when the app opens, every ten minutes, one account at a
time, and never during a call. One that gave no answer is asked again after a minute, then after two, four and eight. A
sign-in is a window of its own, which closes when the page says whose session it is. The call's tab is a screen of the
app, except while a call, or the service's own page that somebody asked for, is in it.

An account is known by its address: who signs in a second time takes the place of the older session, unless a call is
open on that one.

What each page is for, second by second, is `domain/pages.rs`. It is told what the pages do and says what to do with
them, without a clock or a window, and so it is tested without either. The app only does it. Nothing on the main thread
waits for the desk: what a page tells goes to a queue (`crates/app/src/inbox.rs`), which a thread of its own reads.

Three things there are easy to get wrong. A page is believed once it has come: until then the one before it still
speaks, of another place, and when none comes, for want of a network, that one is believed again. The page of a call is
closed only when its user has been out of the call for five minutes and looks at another tab, since Meet says that
nobody is in a call also while it looks for a connection that broke. And whoever opens the meeting they are in is only
shown its page: to load it again is to hang up.

A meeting that two accounts have is there once, with both ways in. It opens with the account that has it, or with the
one the user chose, and a pasted link with the one that the menu beside it says. A meeting without a code opens by its
card, which only the page of its own account has.

**Rules out** reading during a call, answering an invitation, and a call that opens by itself without anybody asking.

### D20: Slack's huddles are heard by hex, and kept here

A huddle is taken in Slack's own app, where this one hears nothing, and Slack keeps no recording of it. Its huddles run
in that app, in Chrome and in Firefox, and the engine here is Safari's. So they are recorded from the outside, by
[hex](https://github.com/anomalyco/hex), a free program for the Mac under the MIT licence. It begins when Slack has held
the microphone for 20 seconds, and writes both sides of the sound and the text, with the names it reads in the huddle's
window.

While this app is open it brings in what hex has finished: the sound with the others on the left and the user on the
right, the transcript, and who spoke. From there on a huddle is a recording like any other, without pictures. hex's
folder is only read. Each huddle comes in once, so one that was deleted here does not come back. None comes in during a
call, and the call that ended last has its video and its message first (D16). A huddle that the user sends goes before
the videos of calls.

hex records the microphone also while Slack has it muted. The recording has all of it, and so has its copy in Drive, as
with a call. What is downloaded, copied as text or sent has the user, their voice and their words alike, only where
Slack was seen to show them speaking, for the reason of D13.

A huddle goes to a channel by hand alone. Nothing that hex writes tells the team's huddle from a private talk.

What hex writes is not a promise to other programs. A huddle that is written in another way is counted and told, and
stops nothing else. hex takes up what it left in the middle when it is opened again. What it leaves alone for a day, and
then for half an hour in which it is open and records nothing, comes in as it is, if it has any sound. What listens is
behind the port `HuddleRecorder`, where another program, or a recorder of this app's own, can take its place.

**Rules out** the pictures of a huddle, its first 20 seconds, any huddle while hex is closed, and answering one here.

## Divergences from the house style

| what | house style says | here | why |
|---|---|---|---|
| `page/` | four layers | flat | It is one half of the `MeetingFeed` adapter, and runs in another program. Its rules live in the core (D5) |
| `crates/app/src/pages.rs` | driven adapters in the core's `adapters/` | in the app | It needs Tauri, and the core does not know Tauri |

## Known gaps

The app is in daily use, on real calls. What was measured was measured in the simulated call.

- [ ] How far the cameras are from the sound in a real call, and whether every word and name is right there, nobody has
      measured.
- [ ] To choose the captions' language the page opens Meet's own settings, which are seen for a second or two when a
      call begins.
- [ ] The day's meetings depend on how Meet's first page looks, which Google changed twice in 2026. The page gives no
      guests.
- [ ] **Several accounts at once were tried only on Linux**, on a virtual screen, against a stand-in for Google with two
      of them. Whether the engine of the Mac erases a removed account's session at once was read in the sources of
      Tauri and wry.
- [ ] One browser session at Google can hold several people. The app takes each session for one, the first it saw there.
- [ ] One language for each call. A call in two languages has a transcript that is right in one of them.
- [ ] A shared screen is recorded like one more camera, and was not tried. In a video that is sent it gets most of the
      picture, and is told from a camera by its size alone.
- [ ] Where a camera gave no pictures for some seconds, the video that is sent leaves that person out. The app's own
      player still shows their last picture, standing still.
- [ ] A camera's recorder that dies is replaced after about 14 s, and those seconds of that camera are lost.
- [ ] The sound and the user's camera go on for the 20 s it takes to be sure the user left. The player stops where
      the call ended, and the files hold the rest.
- [ ] A guest without a camera who typed "You" as their name is taken for the user. What they say stands under the
      user's name, and while Meet's buttons are out of sight it lets the user's microphone into the video that is sent.
      Two tiles with that name do not tell: nobody has seen yet what Meet writes on the user's own shared screen.
- [ ] The adapters for Discord and Slack are tested against servers that answer as their documentation says, and not
      against the services themselves.
- [ ] Discord's documentation asks a program to name itself `DiscordBot (<address>, <version>)`. This one says
      `Kikimimi/<version>`, which Discord answers too.
- [ ] **No real huddle was brought in yet.** What hex writes was read in its source, and the tests have folders made up
      after it. Whether it reads the names while Slack is in Portuguese is not known.
- [ ] Without headphones hex hears the others twice, and some of their words can stand as the user's.
- [ ] Two huddles right after each other can come in as one, and one that lost the microphone for half a minute as two.
- [ ] A huddle whose sound hex has thrown away already does not come in, and nothing says so.
- [ ] The two looks and the two languages are tested in Chromium. On a Mac, where the window has to pass the choice on
      to its pages, only the dark one in English was seen.
- [ ] Whether macOS asks before the app writes in Downloads was not seen. The app has the words for the question, and
      for a no.
- [ ] A meeting whose link changes every day is not seen as one that repeats.
- [ ] A video is only made and sent while the app is open. One that was cut goes on when it opens again.
- [ ] macOS asks again for the camera and the microphone after each install, since the signature is not a stable one.
