use std::sync::{Mutex, MutexGuard};

use crate::domain::huddle::{Caught, Heard, Shown, Sighting};
use crate::domain::EpochMs;
use crate::ports::driven::huddle_feed::{Access, HuddleFeed, Need};

/// Slack as somebody says it is. Until they say something there is none, as on a computer that cannot hear its huddles.
#[derive(Default)]
pub struct MemoryHuddles(Mutex<Slack>);

#[derive(Default)]
struct Slack {
    access: Option<Access>,
    asked_for: Vec<Need>,
    now: Sighting,
    listens: bool,
    caught: Caught,
}

impl MemoryHuddles {
    fn slack(&self) -> MutexGuard<'_, Slack> {
        self.0.lock().expect("Slack's lock")
    }

    pub fn allow(&self, access: Access) {
        self.slack().access = Some(access);
    }

    pub fn show(&self, now: Sighting) {
        self.slack().now = now;
    }

    /// Something is said. When nobody listens it is gone.
    pub fn say(&self, heard: Heard) {
        let mut slack = self.slack();
        if slack.listens {
            slack.caught.heard.push(heard);
        }
    }

    /// Something is seen in the huddle's window. When nobody films it, it is gone too.
    pub fn film(&self, shown: Shown) {
        let mut slack = self.slack();
        if slack.listens {
            slack.caught.shown.push(shown);
        }
    }

    /// The window goes out of sight, or comes back.
    pub fn see_window(&self, at: EpochMs, is_there: bool) {
        let mut slack = self.slack();
        if slack.listens {
            slack.caught.sights.push((at, is_there));
        }
    }

    pub fn is_listened_to(&self) -> bool {
        self.slack().listens
    }

    pub fn asked_for(&self) -> Vec<Need> {
        self.slack().asked_for.clone()
    }
}

impl HuddleFeed for MemoryHuddles {
    fn access(&self) -> Option<Access> {
        self.slack().access
    }

    fn ask_for(&self, need: Need) {
        self.slack().asked_for.push(need);
    }

    fn look(&self) -> Sighting {
        self.slack().now.clone()
    }

    fn listen(&self) {
        self.slack().listens = true;
    }

    fn caught(&self) -> Caught {
        std::mem::take(&mut self.slack().caught)
    }

    fn stop(&self) -> Caught {
        self.slack().listens = false;
        self.caught()
    }
}
