//! The desk's part for Slack's huddles: Slack is looked at for as long as the app is open, and the settings say what is
//! missing for that.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::application::huddles::{look, HuddlePorts, HuddleRecorder};
use crate::application::live::Notice;
use crate::domain::settings::Settings;
use crate::ports::driven::huddle_feed::{HuddleFeed, Need};

pub struct Huddles {
    feed: Arc<dyn HuddleFeed>,
    recorder: Mutex<HuddleRecorder>,
}

impl Huddles {
    pub fn new(ports: HuddlePorts, settings: Settings) -> Self {
        Self { feed: ports.feed.clone(), recorder: Mutex::new(HuddleRecorder::new(ports, settings)) }
    }

    fn recorder(&self) -> MutexGuard<'_, HuddleRecorder> {
        self.recorder.lock().expect("the huddle recorder's lock")
    }

    /// Whether this computer can hear one at all.
    pub fn can_hear(&self) -> bool {
        self.feed.access().is_some()
    }

    /// Whether Slack's own app is on this computer.
    pub fn has_slack(&self) -> bool {
        self.feed.access().is_some_and(|access| access.slack)
    }

    /// Looks once. It is told what became of the recording.
    pub fn look(&self) -> Vec<Notice> {
        look(&self.recorder)
    }

    /// How long until the next look.
    pub fn rest(&self) -> Duration {
        self.recorder().rest()
    }

    /// Whether the user is in one now, recorded or not. Whatever can wait does so until it is over.
    pub fn is_on(&self) -> bool {
        self.recorder().is_on()
    }

    /// The same for who cannot wait. `None` while the recorder is at work: it takes its time to close the devices.
    pub fn is_on_at_once(&self) -> Option<bool> {
        self.recorder.try_lock().ok().map(|recorder| recorder.is_on())
    }

    pub fn current(&self) -> Option<Notice> {
        self.recorder().current()
    }

    pub fn start(&self) {
        self.recorder().start();
    }

    pub fn stop(&self) -> Vec<Notice> {
        self.recorder().stop()
    }

    pub fn set_settings(&self, settings: Settings) -> Vec<Notice> {
        self.recorder().set_settings(settings)
    }

    /// What the user allows, and whether huddles can be heard here at all.
    pub fn state(&self) -> Value {
        let access = self.feed.access();
        let mut state = json!(access.unwrap_or_default());
        state["can"] = json!(access.is_some());
        state
    }

    /// Asks the user for one of the things that are missing.
    pub fn ask_for(&self, data: &Value) -> Result<Value, String> {
        let need = Need::deserialize(&data["need"]).map_err(|error| error.to_string())?;
        self.feed.ask_for(need);
        Ok(Value::Null)
    }
}
