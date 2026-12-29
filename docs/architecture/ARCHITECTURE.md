# Architecture: Kikimimi

How the app is built today, why it is so, where it leaves the [house style](https://imgabriel.dev/architecture/), and
what is still wrong.

## The shape

```
page/src/        in Meet's page: reads the toolbar and the captions, records each camera and the sound
   | feed_event, feed_piece, feed_portrait (Tauri commands, Meet's pages only)
crates/app/      the window, the menu, the queue between the page and the core. Composition root
   |
crates/core/
  domain/        the call's rules, the transcript, the recording, the calendar's match. Pure
  ports/driven/  what the core asks of the world
  application/   recording a call and a huddle, recovery, finishing, library, completing (one sound, rewrite and
                 backup), the words of a recording, the one video, sending to a channel
  adapters/driven/    one directory per port, the in-memory one beside the real one
  adapters/driving/   desk (what any window asks), accounts, videos, sending, huddles, words and updates (its parts about
                      each), feed (the desk over stdin and stdout), cli (replay)
```

The desk is the one entrance for a window. The app, the simulated call and the tests of the screens go through it.

The app is one program, and starts another for a single task: `ffmpeg` for what is made of a recording (D11), itself
once more for Parakeet (D21), and for Apple's recogniser a small one in Swift that lies beside it (D27).

## Ports

| port | conversation | adapters |
|---|---|---|
| `MeetingFeed` | start, stop, and check one recorder | the page (`crates/app/src/pages.rs`), printed lines, memory |
| `AccountPages` | opens, shows and closes an account's page, its sign-in, and ends its session | web views (`crates/app/src/pages.rs`), memory |
| `AccountStore` | who the accounts are | file, memory |
| `RecordingStore` | a recording's files, piece by piece | folder, memory |
| `Catalog` | the list and the search | SQLite, memory |
| `MediaFinisher` | rewrites a recorded file so that it opens at once, and makes one sound of a huddle's two sides | `avconvert` on macOS and `ffmpeg` elsewhere, and `ffmpeg` for the sound; memory |
| `Backup` | the copy outside the computer | folder, memory |
| `Schedule` | the day's meetings | Google Calendar, memory |
| `SettingsStore` | the user's choices | file, memory |
| `VideoMaker` | one video out of a recording's files, for a size | `ffmpeg`, memory |
| `Downloads` | the folder where people look for what they took out of a program | folder, memory |
| `Messenger` | opens channels with a key, and posts to one | Discord, Slack, memory |
| `OutboxStore` | the channels, which meeting goes to which, how each sending went | file, memory |
| `HuddleFeed` | Slack's app from the outside: what it does, who is in its window, both sides of the sound, and a film of the window | macOS, memory |
| `Transcriber` | says whether it can begin, fetches what it lacks, and writes down every word of a sound | Apple's, Parakeet, memory |
| `Updates` | which version is out, brings it here, puts it in place, and says what came of the last one | GitHub's releases, memory |
| `IdleTime` | for how long nobody touched the computer | macOS, memory |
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

What is heard in the sound after the call goes there too. Then the words are from the sound, and the captions say whose
they are (D27).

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

The captions are on in every call, whatever writes it down in the end, because they say who speaks (D27). Apple's
recogniser is told the same language, and the guess where somebody leaves Meet's choice alone.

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

The keys are in `sending.json`, which only the user reads, and not in the Keychain. That goes by who signed the app, and
after an install that could not be signed to stay (D23) macOS would ask for the password.

### D11: the video is made by the user's own `ffmpeg`

macOS has nothing ready that puts several cameras in one picture. Doing it with AVFoundation means a second program in
Swift, which cannot be tried without a Mac. `ffmpeg` is the same on macOS and on Linux, where the tests run, and
Homebrew has it. The app says when it is missing, and does everything else without it.

Each stretch with the same tiles in sight is drawn by a process of its own, and the app itself puts the faces and the
names on every picture and counts them. The count is what keeps the picture in step with the sound when cameras come
and go. A face is drawn once for its stretch, and only the border of whoever speaks is drawn on every picture, on a copy
of it. So who speaks starts no process and costs no more than the copy.

Each process takes a moment to start, and in a call of many somebody always comes or goes. So a face that comes or goes
less than five seconds after another change waits for those five seconds. A camera never waits.

**Rules out** a video without `ffmpeg`. A Mac without it records, plays and copies a call as before, with Meet's
captions for a transcript. A huddle's two sides are made one sound by it too, and wait until it is there: until then the
huddle has no sound to play, no words and no copy.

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

A transcript out of the sound (D27) can have what the user said while they were muted. So a line of theirs is in what is
sent or copied as text only where the button or a caption says that the others heard it, by the same measure as in a
huddle (D20). That there are words in the sound says nothing of that. What Meet wrote down they all heard, so a
transcript of captions goes as it is.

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
call that ended last goes first. A huddle's comes after those of the calls, since nothing sends it by itself. A video
waits for the words of its recording when they are on their way: they say who speaks when, and in a huddle where the
user's voice may be in it (D20). A recording without one gets it when somebody asks for it.

No video is made during a call, not even one for a channel: on a disk that is nearly full it would take the room that
the recording needs. One that a call finds half made stays where it is, and goes on after the call.

It leaves the computer as it is, so it has the user's microphone only while the others could hear it (D13). A channel
gets that same file when it takes one that large, so what is sent waits for it, and for the words. Others are made only
when the channel takes less.

The tracks are the truth (D6): the player plays them, and a video that was thrown away is made again. That is why
the copy in Drive does not have it.

In a video everybody who is there has a tile, their camera or their face, sixteen at the most and six beside a shared
screen. A tile keeps its place when its camera goes on or off, and the last one says how many more people there are. It
shows somebody speaking only where the others heard them: what the user said while they were muted can be in the
transcript (D20, D27), and marks nobody in the video. The day stands in the picture only while nobody at all is known to
be there.

Whoever makes the video reads when each picture of each camera is. So that is when it is noted in the recording when a
camera was off, for the player to have a face there too.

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

### D20: a Slack huddle is recorded from the outside

A huddle is taken in Slack's own app, where this one hears nothing, and Slack keeps no recording of it. Its huddles run
in that app, in Chrome and in Firefox, and the engine here is Safari's. So the app listens to Slack's from the outside
and asks nothing of it. What Slack plays is the others: Core Audio gives the sound of its processes alone. The
microphone that Slack uses is the user. The huddle's window, which the app reads as a screen reader does, says who is
there and who speaks. Each of the three needs the user's leave, and without it that part is missing, which the recording
says.

The port is `HuddleFeed`, and it only says what it sees. When a huddle has begun, whether it is one and when it is over
are rules of the core (`domain/huddle_watch.rs`), told without a Mac (D5). No single sign is enough: Slack keeps the
microphone long after some huddles, plays music to who waits alone, and plays a video that somebody sent. Somebody else
in the window is a huddle at once. Where the windows cannot be read, 20 seconds of listening and playing are one. Where
they can and have none, that takes five minutes, which is longer than a video that somebody sent.

When the user leaves, Slack lets go of the microphone and of everybody in its window at once, and goes on playing
nothing for some ten seconds. So the two together are the end, once they have lasted five seconds. The window alone says
nothing: whoever closes it stays in the huddle, and the system lists only the windows of the desktop in sight. Where it
went without the microphone, one that is sure goes on for as long as Slack plays, and it has 15 seconds to come back
after that. Whoever is muted may have no microphone open. A huddle is recorded from the first sign on, so that its
beginning is there, and what was none after all is thrown away.

[hex](https://github.com/anomalyco/hex) is a free program that does this. What is known here of macOS's sound and of
Slack's window was learned from its code, and it is not used itself. It would be a second program to install, to set up
and to keep open, it hears all that the Mac plays unless it is told otherwise, it probably leaves out the first 20
seconds, and what it writes is no promise to other programs.

The microphone is recorded also while Slack has it muted. The recording has all of it, and so has its copy in Drive, as
with a call. What is downloaded, copied as text or sent has the user, their voice and their words alike, only where
Slack was seen to show them speaking with somebody else there, for the reason of D13. That sign is not exact, so it is
held against each sentence of theirs, and against each part of one in which they stopped to think
(`domain/voice.rs`). What it covers but for a second is in there to its end, and the words of what went on after they
muted themselves are not in there at all.

Slack rings when somebody calls, and how its card for that is built is written nowhere. So when Slack makes a sound and
nobody is found in its windows, the app notes how they are built: the kinds of the parts, and what the page calls them,
with no text and nobody's name or id (`slack-windows.txt`). It tells as well what changed on the day Slack changes its
page.

A tap can stop hearing without saying so, and from then on it gives zeros. On macOS 26 that happens when the sound
system stumbles, and nothing that a tap can be made of keeps it from that. It has to be opened again, and what counts is to notice it soon. Silence is
zeros too, so zeros alone are only doubted after 15 seconds. It is half a second when a sound broke off instead of
fading, one when Slack's window shows somebody speaking and nothing was heard of them, and four when they were heard
before, because the window goes on showing them for a while. A recording in which others were shown speaking and no word
of theirs was heard says so.

A huddle goes to a channel by hand alone. Nothing in Slack's window tells the team's huddle from a private talk.

**Rules out** a huddle in a browser, one on a macOS older than 14.2, and answering one here.

### D21: what was said in a huddle is written down on this computer

**Superseded in part by D27:** Apple's recogniser comes before the model that is described here, and both write calls
down too. When they work, which pieces they get, and who said a word in a huddle is the same for both.

Slack's window has no text of what is said, as Meet's page does. So a speech model listens to the recording after the
huddle: NVIDIA's Parakeet v3, which knows Portuguese, English and 23 more languages, run by Microsoft's ONNX Runtime.
Both are free, and come over the network once, about 670 MB, as soon as they are needed: for calls when the user chose
Parakeet, and for huddles when those are wanted, Slack's app is on the computer, and Apple's does not write them down.
Each file is held against its checksum. The sound itself goes nowhere.

It never works during a call or a huddle, which would share the processor and the network with it. It is a process of
its own, the same program with another task, so that the memory it takes is free again afterwards and a fault in it ends
nothing else. It gets one side at a time, in pieces with speech in them that begin and end where nobody speaks. Whoever
goes on for more than 25 seconds without a pause is cut where they are quietest (`domain/speech.rs`).

All the others share one side. With a single other person every word there is theirs. Of several, each word goes to
whoever Slack showed speaking at that moment, and a change of speaker is likelier in a pause and after the end of a
sentence than in the middle of one (`domain/turns.rs`). Who has no name in the window is "Others".

Slack's sign for that comes on a moment after somebody begins, and stays on for a while after they stopped. How long
both take is measured in each huddle, by the signs that stand apart from all others and the words that were said there
(`domain/sign.rs`). In made-up talks of three people who take turns in whole sentences, that keeps the wrong names under
2 in 100 words at every delay that was tried. With one delay for all of them it was up to 12. Where they speak at once,
or answer in a word or two, it is 3 to 14.

Without headphones the microphone hears the others too, and the user would say again what they said. That is taken out
where the others said the same at that moment and Slack does not show the user speaking (`domain/echo.rs`). The words go
into the recording's log, and the transcript is made from it, as with a call (D3, D6).

In 386 recordings of Portuguese sentences that are read aloud (the set `dev` of Google's FLEURS), 4.8 in 100 of the
8,444 words came out wrong. A number that is only written another way counts as wrong there. On the processor of a
laptop it took about a fifth of the time that they last. The model takes the language from the sound, and nobody can
tell it which one it is: Portuguese with an accent can come out as English.

**Rules out** the words while the huddle goes on.

### D22: closing the window ends the call, and not always the app

A huddle comes whenever it comes, and the app has to be there. So where huddles are wanted and Slack's app is on the
computer, closing the window hides it. A click on the app in the Dock brings it back, and Cmd-Q quits. Everywhere else
closing the window quits.

A Meet call ends with the window in both cases: nobody is left in one that they do not see. Its page goes once it has
given its last pieces.

### D23: the app is signed with a certificate that its own Mac made

macOS keeps what the user allowed an app under who signed it. Without a developer's certificate an app is signed for one
build alone, and each install would ask for the camera, the microphone and the rest again. So `scripts/sign-mac.sh`
makes a certificate the first time, in a keychain of its own, and signs every build with it.

The keychain's password lies beside it, where only the user can read it. Another program that runs as them could sign
itself with it, and would have what they allowed this one: the camera, the microphone, the sound of Slack, and
Accessibility, which reads the windows of every app and can press what is in them. Whoever copies the app's folder
copies that too.

### D24: the app updates itself, from one address, and never in the middle of something

A version is a release on GitHub: an archive of the app, not signed, and `latest.json` with its version, its size and
its checksum. The address is fixed when the app is built (`KIKIMIMI_RELEASES`). Whoever could change it later could put
any program in the app's place.

- **When.** The app looks when it opens and every six hours, and again after five minutes when that failed, then less
  and less often. It fetches a newer one when it may update by itself, or when the user asked for it. A call has the
  network to itself: no download goes on during one.
- **Nothing is cut.** A call, one that is about to be joined, a huddle, a recording that is being completed, a video,
  words, something on its way to a channel: the update waits for each. The desk counts what is between a call and the
  work that comes of it, so that there is no moment in which a recording is in neither.
- **By itself** it is put in place after the window at the opening was seen for ten seconds, or when nobody touched the
  Mac for two minutes. "Not now" leaves only the second. Somebody who plays a recording is there, whatever they touch.
  To bring back a window that was closed is to open the app, and it is asked again.
- **Some things only the user may cut:** a text that is typed and not saved, and the five minutes before and after the
  beginning of a meeting of the day. By itself the app waits for them, and until the day was read once. "Update" does
  not.
- **It is signed here (D23),** by the `sign-mac.sh` of the app that runs, before it takes its place. That one signs the
  app and nothing in it, which macOS refuses while a program in it has no signature. So what lies beside the app's own
  program comes signed, in nobody's name (D27). When the signature would not be the same to macOS, the app stays as it
  is: the user would have to allow everything again. An app that is signed for one build alone asks after each update as
  it is, and takes one that is signed the same way.
- **The two apps change places in one step** (`renamex_np` with `RENAME_SWAP`). When macOS refuses that, nothing was
  moved, and the app goes on.
- **Somebody outside of both sees to it that one of them opens.** The app writes a small script and starts it before
  anything is moved. It waits for the app to end and opens the new one, which has a minute to say that its screens asked
  their first question. If it does not, the script ends it, puts the old one back, opens that, and notes which version
  it was. The app does not take that one by itself again.
- **It opens as it was:** the window's place and size, the tab, and the recording whose page was open. Only an app that
  had the keyboard comes to the front. With `--behind` its window is there and the keyboard stays where it is, and with
  `--out-of-sight` it has no window until somebody clicks on it in the Dock. A full screen comes back only in front.
  Where a player stood and how far a list was scrolled are not kept.

**Rules out** an update of an app that its user may not change. It looks for a newer version all the same, and says that
somebody else has to put it in place. A program that runs from anywhere but an app's bundle shows which version it is,
and nothing else.

The checksum guards against a download that broke. **Whoever can publish a release can put a program on the computer of
everybody who has the app**, with all that they allowed it.

### D25: everybody who was there is in the picture, and whoever speaks is marked

One place says who was in a call, from when to when, and when each of them spoke: `domain/faces.rs`. It works that out
from the log each time, so a recording of last week has faces too, and nothing about them is kept that could be wrong
later. The player draws what it says: a camera, or else a face at the same place.

- **Who is there** is who has a tile on Meet's page, or who stood in Slack's window. The page says when a tile went,
  once it was away for five seconds. When all of them are away at once nobody left: the page shows something else. Meet
  also takes off its page who is still there, in a large call or beside a shared screen, so whoever has a tile again or
  speaks later was there meanwhile, and only who never comes back is gone. In a log from before that event, everybody
  stays to the end. Whoever only spoke is there from their first line to their last. The user is there the whole time,
  also while Meet hides them from themselves.
- **Slack's window can be closed while the huddle goes on**, and macOS does not list it from another desktop. Whoever
  was in it last is there until it is back and says who is.
- **By name they are one**, with a phone and a computer too, as in the transcript. The user goes by the name in the
  settings, by that of the account the call was taken with, and by Meet's own word for them on their own tile.
- **Who speaks** is who the transcript says. When that is out of the sound (D21, D27) the times are those of the words,
  and in a huddle Slack's own sign says it for a side that has none. A caption shows up to two seconds after its first
  word, and mostly about one, so where a call has only captions a border begins one second before them. In D13 the same
  delay counts whole: there a word that is missed is lost, and here a border that is early is only wrong. A short
  caption comes whole, and has no length of its own: the border stays for as long as its words take, and at least half a
  second into the line, where a click on it leads. A silence of less than a second does not end it.
- **Whoever has no name**, in a huddle or in a call whose words are out of its sound (D27), has a face only while nobody
  else with a name is there. Beside one it would be one person more than there were.
- **A shared screen is nobody**, and is told from a camera by its size, by the same rule as in the video.

The picture of who has no camera is Google's, and its server lets Meet's page read it. The page looks for a square
picture in the middle of a tile without a camera, draws it at 256 pixels once for each name, and hands it over with a
command of its own, `feed_portrait`. It is no event, because an event is a line of the log. The core takes a hundred of
them, of 200 KB each, and only what begins as a JPEG or a PNG does. They lie beside the cameras as `face-00.jpg`, are
copied and deleted with them, and are in no list. When one cannot be had there are initials, and nothing is said.

**Rules out** faces for whoever Meet has no tile for and who never speaks, as in a call too large for one page.

### D26: the pictures of a huddle are a film of its window

Slack gives nobody the cameras or the shared screen of a huddle. What it draws in the huddle's window is all there is,
so the app films that window for as long as the huddle goes on. A camera or a screen that comes on in the middle is in
it from its first picture. The film has Slack's own arrangement, with whoever Slack puts in front, and no file for
each camera as a call in Meet has.

macOS gives the pictures of a window in two ways. A window that is filmed by itself gives nothing on macOS 26 while
others cover it, and on macOS 15 Slack stops drawing in it. Filmed through the screen that it stands on, with everything
else left out, it is drawn whole, and Slack goes on drawing in it. That was measured on three Macs, and it is what the app does. A window that is hidden or on another
desktop is on no screen. It is filmed by itself for as long as that gives anything.

**A window that is minimized keeps its camera**, and what comes from it is thrown away. When the film ends while the
window lies in the Dock, macOS 26 takes the window for one that nobody sees, also when it is back on the screen, and
Slack's page stands still from then on. That would be in the film, and also what the user has before them.

A huddle can also be a part of Slack's large window. Then only that part is filmed, and nothing of the messages beside
it. Slack says where the part is a moment after it has drawn it there. So each picture waits until somebody has looked
again and found the huddle still in its place, and one from in between is thrown away.

The film does not end when the window is out of sight, or whoever goes from one window to another all day would have a
hundred files. It goes on with its last picture, and the recording says from when to when there was nothing to see
(`window_gone`). After a minute of that the file ends, and another one begins when the window is back. While the window
is in sight its film is all that the player and the one video show, since everybody is in it. For as long as it was
out of sight they show the faces (D25).

Slack draws nothing in a window that nobody can see, and macOS goes on saying what was drawn last: whoever spoke at that
moment would speak for good. So nobody is taken to speak there until something in it changes. The words of that time
stand under "Others", or under the name of the only other person there.

`ffmpeg` encodes it as it comes: 1920 by 1080 however large the window is, and fifteen pictures a second. Each picture
stands for the same part of a second, so the film cannot go apart from the sound. On a busy Mac `ffmpeg` takes seconds
to begin, so its pictures wait for it, and the camera waits for nobody. Each piece holds by itself, so a crash costs
two seconds at most. On a Mac it is the computer's own encoder that does it, which leaves the processor alone.

macOS wants a leave of its own for this, shows a sign while the app films, asks again about once a month, and gives the
leave to an app only when that is opened again. Without it a huddle is recorded as before, with its sound and its words.
The app never asks for it by itself: during a huddle macOS's answer would be to close the app.

**Rules out** a file for each camera, a film of the whole screen, moving the user's windows, and starting Slack in a way
that keeps it drawing.

### D27: the user chooses who writes a recording down, and Apple's recogniser comes first

Meet writes its captions while people speak, and they are often wrong. So a call is written down from its sound once it
is over, as a huddle is, and on this computer alone. Settings have one choice for all recordings:

- **Apple's**, the `SpeechTranscriber` of macOS 26. It is the default, also where a settings file says nothing of it,
  because it comes with the Mac and needs no model of the app's. macOS fetches its language once and keeps it for every
  app. When it has thrown it away, it is fetched again before anything is listened to.
- **Parakeet** (D21), for Macs without Apple's and for whoever likes it better.
- **Meet's captions**, as the call left them. A huddle has none, and is written down by Parakeet.

**Apple's needs macOS 26 and, by all that is known, an Apple chip.** That is not enough to go by: two Macs with macOS
26.7.3 that GitHub lends say that it is not available, and one of them has an Apple chip. Both are virtual, and others
use it on real ones. So the app asks the system itself. macOS's recogniser for dictation, `DictationTranscriber`, does
not take its place. The one with an Intel chip could not fetch Portuguese for it. On the one with an Apple chip it has
9.9 in 100 words wrong in the recordings where Parakeet has 4.8, and it leaves words out after a pause.

**Where Apple's cannot listen, it is as if the captions had been chosen:** nobody gets Parakeet's 670 MB for their calls
without asking for them. The same holds while macOS does not get the language. Only a missing network and a full disk
are waited for. When Apple's goes wrong with a single recording, Parakeet writes that one down, if its model is on the
computer already.

**It can only be used from Swift.** So it is a small program beside the app (`adapters/driven/transcriber/apple/`),
which is given the sound of a piece and answers with its words, by the same protocol as the engine for Parakeet. It also
says whether this computer can, and has macOS fetch the language. A fault in it ends nothing else, and the app still
opens on macOS 14. It cannot be tried without a Mac (D11), so it does only what the core cannot. It is compiled with the
SDK of macOS 26, and for Apple chips alone. Where it does not start, or is missing because the app was built without
that SDK, the app says that this computer cannot.

**The port says how a transcriber stands** (`readiness`): it is ready, it lacks something that comes over the network
once, or it cannot, because of the system, the computer or the language. The screens say which, and what writes in its
place.

**In a call the words are from the sound, and the names from the captions.** The sound has the user on one side and
everybody else on the other. A caption has a name, comes up to two seconds late, and often has another word. So the two
are held against each other word by word and by time (`domain/call.rs`). With a single other person every word on that
side is theirs. Of several, each word goes to whoever has a like one in their captions at about that moment, and else to
whoever spoke then. The rest is as in a huddle (D21): a change of speaker is likelier in a pause and after the end of a
sentence, whoever cannot be told is "Others", and what the user's microphone heard of the others is taken out. What Meet
wrote down where nothing was heard stays as Meet wrote it. In a huddle the names are from Slack's window, whoever writes
it down.

**The captions stand until the words are there,** and stay when nobody can write them down. Captions and words are both
in the log (D3), and of several listenings the last one counts. Nothing is written down again by itself, neither what an
older version of the app recorded nor what was written down before the user chose otherwise. The user asks for it, one
recording at a time.

What the user said while they were muted can be in the transcript, as it can be in the sound, and the copy in Drive has
both. It is in nothing that is sent, downloaded or copied as text (D13).

**Rules out** a server that listens, words out of the sound while the call goes on, and a choice for each recording.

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
- [ ] Meet's captions and Apple's recogniser listen for one language, the one in Settings. A call in two has a
      transcript that is right in one of them. Only Parakeet goes by what it hears.
- [ ] **The app was not seen at work with Apple's recogniser.** The Macs that it was tried on are borrowed and virtual,
      and none of them has it, not even the one with an Apple chip. There the one for dictation stood in for it, and the
      app wrote a call and two huddles down with that, from the fetching of the language to the names. More than half of
      the words are missing in them, because that one leaves words out after a pause. Whether the real one does so too,
      how well it writes a real call in Portuguese, and whether macOS asks the user something before it listens, is not
      known. Parakeet was measured on sentences that are read aloud (D21), and Meet's captions not at all.
- [ ] Where neither Meet's button nor its captions were read in a call, nobody knows what the others heard of the user.
      What is sent then has nothing of theirs, neither the voice nor the words.
- [ ] Whoever had Parakeet and changes to Apple's keeps its 670 MB on the disk. The app does not take them away.
- [ ] A shared screen is recorded like one more camera, and was not tried. In a video that is sent it gets most of the
      picture, and is told from a camera by its size alone.
- [ ] Where a camera gave no pictures for ten seconds, its person has a face in its place, or no tile where nobody knows
      whose camera it is. For less than that it shows its last picture, standing still. The player knows it from whoever
      made the video, so it shows that last picture until then, and in a recording whose video was made before the app
      noted it.
- [ ] Whether a real call has the pictures of who has no camera where the page looks for them, nobody has tried. Without
      them there are initials. Google has a letter of its own for who never chose a picture, and that is kept as one.
- [ ] Meet takes people off its page in a large call. Whoever comes back or speaks later was there all the time between,
      also when they had really left. Whoever does neither is gone from when they were last on it.
- [ ] In a call that has only its captions the border begins one second before the caption, whatever the delay of that
      caption was. In a line with a long pause in it, it stays on through the pause.
- [ ] While Slack's window is closed or on another desktop, nobody knows who comes to a huddle or leaves it, nor which
      of several people speaks. Those who were in it stay in the picture until the window is back.
- [ ] A name in a script that the video's typeface does not have, Japanese for one, is not in the video: that tile has a
      head and shoulders in the person's colour, or their picture, and no name.
- [ ] A face that comes or goes can be up to five seconds late in the video.
- [ ] What Meet writes on the tile of a shared screen was not seen. One that is no larger than a camera, and has a name
      of its own there, is a person in the picture.
- [ ] A camera's recorder that dies is replaced after about 14 s, and those seconds of that camera are lost.
- [ ] The sound and the user's camera go on for the 20 s it takes to be sure the user left. The player stops where
      the call ended, and the files hold the rest.
- [ ] A guest without a camera who typed "You" as their name is taken for the user. What they say stands under the
      user's name, and in a transcript out of the sound a second time, under another's name or nobody's. While Meet's
      buttons are out of sight it lets the user's microphone into the video that is sent. Two tiles with that name do
      not tell: nobody has seen yet what Meet writes on the user's own shared screen.
- [ ] The adapters for Discord and Slack are tested against servers that answer as their documentation says, and not
      against the services themselves.
- [ ] **The cameras and the shared screens of a huddle are one film of its window**, and none of them has a file of its
      own. While that window is minimized, hidden or on another desktop, macOS gives no pictures of it, and nothing says
      who speaks.
- [ ] A huddle that ends while Slack's window lies in the Dock ends its film there. On the borrowed Macs with macOS 26
      that can leave the window standing still when it is back. Whether another desktop does the same is not known, nor
      whether any of it happens on a Mac that is not virtual.
- [ ] Real huddles were recorded with one other person, and not yet with more. At every push the app records one of
      three on a Mac that GitHub lends, in a stand-in for Slack where a computer's voice reads what each one says
      (`scripts/mac-huddle.sh`).
- [ ] **On macOS 26 a second or two of the others can be missing**, each time that the sound system stumbles and the tap
      falls silent. Without headphones the microphone hears those words, and then they stand under the user's name. On
      borrowed Macs, which are virtual, it happens about once a minute, and the microphone's side stumbles too: there a
      sentence can have the wrong name. How often it does on a real one is not known.
- [ ] Who is in a huddle is read by the names that Slack's own programmers gave the parts of its window. When they
      change, a huddle has its sound and its words, and nobody has a name. One in Slack's main window is then recorded
      only when it lasts five minutes, or when the user asks for it with "Record".
- [ ] How long Slack's sign takes to come and to go is a guess, half a second and a second and a half, until a huddle
      has shown five signs that agree and stand two seconds apart from all others, with nobody else heard right before
      and after them. The video keeps the guess when it was made before the words were written down, as that of a first
      huddle is while the model is still on its way. A very short answer gets a wrong name more often than the rest: in
      made-up talks of three people about one in four.
- [ ] Without headphones the others are in the user's side of the sound too. Their words are taken out by a rule that
      was tried on six sentences, which a program mixed into the microphone as loud as they were, at a third and at a
      tenth of that. A real room was not tried. Where the others say no more than a word now and then while the user
      speaks, a third of those words stands as the user's.
- [ ] **No update was seen on a Mac that somebody uses.** On two that GitHub lends, with macOS 15 and 26, the new app
      took the place of the old one, the old one came back when the new one did not start, and an app that was in front
      kept the keyboard (`scripts/mac-update.sh`). Those Macs are virtual, and macOS's protection of its own system is
      switched off there.
- [ ] macOS may not let the app change what is in Applications ("App Management"). The app then says so and has a button
      for the right place in System Settings. What macOS itself shows at that moment was not seen.
- [ ] The way back depends on the script. When it is ended in the minute that it waits, as by a restart of the Mac, a
      new version that does not start stays. It also moves the two apps in two steps: when it is ended between them,
      there is no app in Applications, and the old one is in `updates/before`. `scripts/get-mac.sh` repairs both.
- [ ] An app that says it has opened and breaks after that is not taken back.
- [ ] A window of a sign-in that was forgotten open keeps an update waiting.
- [ ] What the user plays in Slack during a huddle, a voice message or a clip, is on the others' side of the sound. Its
      words stand as said by them, and leave with what is sent.
- [ ] Two huddles with less than five seconds between them are one recording, and with less than 15 where nobody was
      in sight before. So are two with less than a minute, when Slack keeps the microphone meanwhile and its window
      cannot be read or has the user alone in it. One whose window was closed for some time before the user left it goes
      on until Slack plays nothing any more, and a video that Slack plays right after it is part of it.
- [ ] The two looks and the two languages are tested in Chromium. On a Mac, where the window has to pass the choice on
      to its pages, both looks were seen, and only in English.
- [ ] Whether macOS asks before the app writes in Downloads was not seen. The app has the words for the question, and
      for a no.
- [ ] A meeting whose link changes every day is not seen as one that repeats.
- [ ] A video is only made and sent while the app is open. One that was cut goes on when it opens again.
