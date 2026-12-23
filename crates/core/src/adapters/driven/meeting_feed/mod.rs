//! The web view that shows Meet is in the app's crate, because it is Tauri's. This one only remembers.

use std::sync::Mutex;

use crate::ports::driven::meeting_feed::MeetingFeed;

#[derive(Default)]
pub struct MemoryFeed(Mutex<Vec<String>>);

impl MemoryFeed {
    /// What was asked since the last time, in order.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().expect("the feed's lock"))
    }

    fn note(&self, what: String) {
        self.0.lock().expect("the feed's lock").push(what);
    }
}

impl MeetingFeed for MemoryFeed {
    fn begin(&self) {
        self.note("begin".into());
    }

    fn end(&self) {
        self.note("end".into());
    }

    fn restart(&self, track: &str) {
        self.note(format!("restart {track}"));
    }
}
