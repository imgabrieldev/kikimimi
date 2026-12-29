use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
use recorder_core::domain::huddle::{Caught, Heard, Shown, Side, Sighting};
use recorder_core::domain::video::Size;
use recorder_core::ports::driven::huddle_feed::HuddleFeed;

use super::START;

/// Without Slack on the computer, which is all that can be said of every one of them.
fn contract(feed: &dyn HuddleFeed) {
    assert_eq!(feed.look(), Sighting::default());
    assert_eq!(feed.caught(), Caught::default(), "nobody listens yet");
    feed.listen();
    feed.caught();
    feed.stop();
    assert_eq!(feed.caught(), Caught::default(), "nor any more");
    assert_eq!(feed.stop(), Caught::default(), "it was ended already");
}

#[test]
fn memory() {
    let slack = MemoryHuddles::default();
    contract(&slack);
    let said = Heard { side: Side::Others, at: START, rate: 48_000, samples: vec![1, 2] };
    let size = Size { width: 1920, height: 1080 };
    let shown = Shown { film: 0, from: START, to: START + 1000, size, bytes: vec![1, 2, 3] };
    let goes_on = || {
        slack.say(said.clone());
        slack.film(shown.clone());
        slack.see_window(START, false);
    };
    goes_on();
    slack.listen();
    assert_eq!(slack.caught(), Caught::default(), "what there was before that is gone");
    goes_on();
    let caught = Caught { heard: vec![said.clone()], shown: vec![shown.clone()], sights: vec![(START, false)] };
    assert_eq!(slack.caught(), caught);
    assert_eq!(slack.caught(), Caught::default());
    goes_on();
    assert_eq!(slack.stop(), caught, "with what is left");
}

#[cfg(target_os = "macos")]
#[test]
fn mac() {
    let dir = tempfile::tempdir().unwrap();
    contract(&recorder_core::adapters::driven::huddle_feed::mac::MacHuddles::new(dir.path().join("windows.txt")));
}
