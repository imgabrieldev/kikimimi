use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
use recorder_core::domain::huddle::{Heard, Side, Sighting};
use recorder_core::ports::driven::huddle_feed::HuddleFeed;

use super::START;

/// Without Slack on the computer, which is all that can be said of every one of them.
fn contract(feed: &dyn HuddleFeed) {
    assert_eq!(feed.look(), Sighting::default());
    assert_eq!(feed.heard(), [], "nobody listens yet");
    feed.listen();
    feed.heard();
    feed.stop();
    assert_eq!(feed.heard(), [], "nor any more");
    assert_eq!(feed.stop(), [], "it was ended already");
}

#[test]
fn memory() {
    let slack = MemoryHuddles::default();
    contract(&slack);
    let said = Heard { side: Side::Others, at: START, rate: 48_000, samples: vec![1, 2] };
    slack.say(said.clone());
    slack.listen();
    assert_eq!(slack.heard(), [], "what was said before that is gone");
    slack.say(said.clone());
    assert_eq!(slack.heard(), std::slice::from_ref(&said));
    assert_eq!(slack.heard(), []);
    slack.say(said.clone());
    assert_eq!(slack.stop(), [said], "with what is left");
}

#[cfg(target_os = "macos")]
#[test]
fn mac() {
    let dir = tempfile::tempdir().unwrap();
    contract(&recorder_core::adapters::driven::huddle_feed::mac::MacHuddles::new(dir.path().join("windows.txt")));
}
