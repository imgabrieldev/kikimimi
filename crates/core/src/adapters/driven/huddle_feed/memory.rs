use std::sync::{Mutex, MutexGuard};

use crate::domain::huddle::{Heard, Sighting};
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
    heard: Vec<Heard>,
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
            slack.heard.push(heard);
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

    fn heard(&self) -> Vec<Heard> {
        std::mem::take(&mut self.slack().heard)
    }

    fn stop(&self) -> Vec<Heard> {
        self.slack().listens = false;
        self.heard()
    }
}
