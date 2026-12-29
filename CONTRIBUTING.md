# Contributing

[How it is built](docs/architecture/ARCHITECTURE.md) says how the parts go together, what was decided and why, and what
is still wrong. To build and install the app, see [Install](README.md#install).

## Tests and tools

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

What `turns.tsv` has is at the top of [`scripts/huddle.sh`](scripts/huddle.sh).

## What they need

- All but `npm test` and the two for Linux need `ffmpeg`.
- The calls and the screens need Chromium too. Where that has another name, say which:
  `CHROMIUM="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"`.
- The two for Linux need the libraries that Tauri builds on there (WebKitGTK), Xvfb, xdotool and ImageMagick.
- The one with accounts also needs openssl, and a system where a user may make namespaces.

## On GitHub

Both run at every push to `main`:

- [`tests.yml`](.github/workflows/tests.yml) runs the tests, the calls and the screens on Linux. It runs for every pull
  request too.
- [`mac.yml`](.github/workflows/mac.yml) runs the tests of the core and `scripts/mac-huddle.sh`. The
  Mac that nobody uses is one that GitHub lends.

## The pictures

The people in the pictures of the README and the guide are drawn. This takes them again:

```bash
cargo build -p recorder-core
(cd page && npm run pictures -- ../docs/pictures)
```
