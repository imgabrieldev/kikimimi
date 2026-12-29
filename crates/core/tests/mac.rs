//! By hand, on a Mac where an app stands in for Slack. It has Slack's bundle id, plays a tone of 440 Hz, listens to the
//! microphone, and shows a page with the ids and the classes of a huddle, in which Mira is the user and Teodor speaks
//! all the time. Whatever runs this, a terminal for one, has to be allowed to hear other apps and the microphone, and
//! to read windows.
//!
//!     cargo test -p recorder-core --test mac -- --ignored --test-threads=1 --skip silent
//!
//! And then, with that app still open but neither playing nor listening:
//!
//!     cargo test -p recorder-core --test mac -- --ignored silent
#![cfg(target_os = "macos")]

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use recorder_core::adapters::driven::huddle_feed::mac::MacHuddles;
use recorder_core::domain::huddle::{Caught, Heard, Side, Sighting, Tile, Window};
use recorder_core::ports::driven::huddle_feed::HuddleFeed;

const TONE_HZ: f64 = 440.0;

fn slack() -> MacHuddles {
    MacHuddles::new(std::env::temp_dir().join("slack-windows.txt"))
}

fn rest(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn epoch_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

/// Listens for so many seconds and takes the sound away every second, as the app does.
fn listen(slack: &MacHuddles, seconds: usize) -> Vec<Heard> {
    slack.listen();
    let mut heard = Vec::new();
    for _ in 0..seconds {
        rest(1000);
        heard.extend(slack.caught().heard);
    }
    heard.extend(slack.stop().heard);
    heard
}

fn length_ms(heard: &Heard) -> i64 {
    heard.samples.len() as i64 * 1000 / i64::from(heard.rate)
}

/// How much of a tenth of a second in the middle of a sound is the tone, from nothing to one. One that is 10 Hz higher
/// or lower is nothing.
fn tone(heard: &Heard) -> f64 {
    let step = std::f64::consts::TAU * TONE_HZ / f64::from(heard.rate);
    let count = heard.samples.len().min(heard.rate as usize / 10);
    let [mut across, mut along, mut all] = [0.0; 3];
    for (at, sample) in heard.samples.iter().skip((heard.samples.len() - count) / 2).take(count).enumerate() {
        let (sample, angle) = (f64::from(*sample), step * at as f64);
        across += sample * angle.cos();
        along += sample * angle.sin();
        all += sample * sample;
    }
    2.0 * (across * across + along * along) / (all * count as f64)
}

#[test]
#[ignore = "needs a Mac where an app stands in for Slack"]
fn it_is_seen_that_slack_listens_and_plays() {
    let slack = slack();
    assert!(slack.access().expect("this macOS has no taps").slack);
    let seen = slack.look();
    assert!(seen.microphone && seen.playing, "{seen:?}");
}

#[test]
#[ignore = "needs a Mac where an app stands in for Slack"]
fn a_huddles_window_shows_who_is_there_and_who_speaks() {
    let slack = slack();
    let began = Instant::now();
    let is_there = |window: &Window| !window.tiles.is_empty();
    let window = loop {
        let seen = slack.look();
        if let Some(window) = seen.window.clone().filter(is_there) {
            break window;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "{seen:?}");
        rest(250);
    };
    let tile = |name: &str, is_user, speaks| Tile { name: name.into(), is_user, speaks };
    assert_eq!(window.tiles, [tile("Mira", true, false), tile("Teodor", false, true)]);
    for _ in 0..40 {
        rest(250);
        assert_eq!(slack.look().window.as_ref(), Some(&window), "and nothing of it flickers");
    }
}

#[test]
#[ignore = "needs a Mac where an app stands in for Slack"]
fn a_tone_is_heard_of_the_others_as_high_as_it_is_played_and_when_it_is() {
    let from = epoch_ms();
    let heard = listen(&slack(), 6);
    let to = epoch_ms();
    // At a wrong rate it falls into short pieces, so only what holds together counts.
    let others = heard.iter().filter(|heard| heard.side == Side::Others && length_ms(heard) >= 500);
    let all: i64 = others.clone().map(length_ms).sum();
    assert!(all > 4000, "{all} ms of six seconds");
    for heard in others {
        assert!(tone(heard) > 0.9, "{} at {} Hz", tone(heard), heard.rate);
    }
    for heard in &heard {
        let (early, late) = (from - heard.at, heard.at + length_ms(heard) - to);
        assert!(early < 500 && late < 100, "{:?}: {early} ms too early, {late} ms too late", heard.side);
    }
}

#[test]
#[ignore = "needs a Mac where an app stands in for Slack"]
fn the_microphone_is_heard_too() {
    let heard = listen(&slack(), 4);
    let user = heard.iter().filter(|heard| heard.side == Side::User);
    assert!(user.flat_map(|heard| &heard.samples).any(|sample| *sample != 0), "it was silent all the time");
}

#[test]
#[ignore = "needs a Mac where an app stands in for Slack"]
fn stopping_comes_back_soon_and_leaves_room_for_another_time() {
    let slack = slack();
    for time in 0..5 {
        slack.listen();
        rest(time * 700);
        let began = Instant::now();
        slack.stop();
        assert!(began.elapsed() < Duration::from_millis(1900), "{:?} in time {time}", began.elapsed());
        assert_eq!(slack.caught(), Caught::default());
    }
    assert!(listen(&slack, 3).iter().any(|heard| heard.side == Side::Others));
}

#[test]
#[ignore = "needs a Mac where the app that stands in for Slack neither plays nor listens"]
fn to_listen_to_a_silent_slack_does_not_look_like_a_huddle() {
    let slack = slack();
    assert_eq!(slack.look(), Sighting::default(), "it still plays or listens");
    slack.listen();
    rest(3000);
    let seen = slack.look();
    slack.stop();
    assert_eq!(seen, Sighting::default());
}
