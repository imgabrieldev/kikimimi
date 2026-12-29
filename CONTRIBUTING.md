# Contributing

[How it is built](docs/architecture/ARCHITECTURE.md) says how the parts go together, what was decided and why, and what
is still wrong.

## Build it yourself

You need macOS 14 or newer, [Rust](https://rustup.rs), Node 24 or newer and Xcode's command line tools:

```bash
git clone https://github.com/imgabrieldev/kikimimi
cd kikimimi
scripts/install-mac.sh
```

This takes some minutes and puts `Kikimimi.app` in `/Applications`. For another build, quit the app with ⌘Q and run the
script again. An app you built updates itself like any other, once a release has a higher version than it.

Apple's transcription is only in it when your tools know macOS 26, as those of Xcode 26 do. Without them the app is
built all the same, and does without it.

## Tests and tools

```bash
cargo test                                       # the core
(cd page && npm ci && npm test)                  # the script that reads Meet's page, and the screens
scripts/simulate.sh --hl=pt --keep=/tmp/calls    # a call of three people in Chromium, recorded and measured
scripts/simulate.sh --dead --keep=/tmp/calls     # another, in which a camera stops
(cd page && npm run screens -- /tmp/calls)       # the app's screens over those two recordings
scripts/video.sh /tmp/calls                      # one video of each, sent to a stand-in and measured
scripts/huddle.sh turns.tsv /tmp/speech          # a huddle that is played to the core, written down and measured
scripts/speech-mac.sh --test                     # the program that asks Apple's recogniser, as far as it needs none
scripts/mac-huddle.sh /tmp/huddles               # the app beside a stand-in for Slack, on a Mac that nobody uses
scripts/mac-update.sh /tmp/updates               # the app updates itself from a stand-in for GitHub, on such a Mac too
scripts/linux-app.sh /tmp/calls /tmp/pictures    # the app itself on Linux over those recordings, a picture of each tab
scripts/linux-accounts.sh /tmp/pictures          # the same with two accounts, where Google is a stand-in
scripts/mutants.py                               # breaks the rules one by one and says which tests notice
```

What `turns.tsv` has is at the top of [`scripts/huddle.sh`](scripts/huddle.sh).

## What they need

- All but `npm test`, `scripts/speech-mac.sh`, `scripts/mac-update.sh` and the two for Linux need `ffmpeg`.
- The calls and the screens need Chromium too. Where that has another name, say which:
  `CHROMIUM="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"`.
- The two for Linux need the libraries that Tauri builds on there (WebKitGTK), Xvfb, xdotool and ImageMagick.
- The one with accounts also needs openssl, and a system where a user may make namespaces.

## On GitHub

The first two run at every push to `main`:

- [`tests.yml`](.github/workflows/tests.yml) runs the tests, the calls and the screens on Linux. It runs for every pull
  request too.
- [`mac.yml`](.github/workflows/mac.yml) runs the tests of the core, `scripts/speech-mac.sh --test`,
  `scripts/mac-huddle.sh` and `scripts/mac-update.sh`. The Mac that nobody uses is one that GitHub lends.
- [`release.yml`](.github/workflows/release.yml) makes a release of a tag.

## A release

Every app that is installed updates itself to the newest release, so try what is in it first.

1. Raise `version` in `Cargo.toml` and run `cargo test`, which writes it into `Cargo.lock` too. Commit both, push them
   to `main`, and wait until the tests and `mac.yml` are done.
2. Tag that commit with the same version, and say in the message what is new. It becomes the text of the release:

   ```bash
   git tag -a v0.2.0
   git push origin v0.2.0
   ```

3. `release.yml` builds the app for both kinds of Mac and publishes it with `latest.json`, the file that the app and
   `scripts/get-mac.sh` read. Until both are there, nobody sees anything of it.

## The pictures

The people in the pictures of the README and the guide are drawn. This takes them again:

```bash
cargo build -p recorder-core
(cd page && npm run pictures -- ../docs/pictures)
```
