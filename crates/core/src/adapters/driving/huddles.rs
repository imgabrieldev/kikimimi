//! The desk's part for Slack's huddles, which another program records: it brings in each one that is over.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};

use crate::application::huddles::{bring_in, waiting, HuddlePorts};
use crate::domain::huddle::HuddleKey;
use crate::domain::language::Language;
use crate::domain::outbox::Trouble;
use crate::domain::recording::RecordingId;
use crate::domain::EpochMs;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::huddle_log::HuddleLog;
use crate::ports::driven::huddle_recorder::{HuddleRecorder, SoundError};
use crate::ports::driven::recording_store::RecordingStore;

const AGAIN_AFTER_MS: i64 = 60 * 60 * 1000;

pub struct HuddlesPorts {
    pub recorder: Arc<dyn HuddleRecorder>,
    pub log: Arc<dyn HuddleLog>,
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub clock: Arc<dyn Clock>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

struct Failure {
    why: Trouble,
    at: EpochMs,
}

impl Failure {
    /// Whether it is worth another try by itself. Somebody makes room, or installs `ffmpeg`, without a word to the app.
    fn may_be_over(&self, now: EpochMs) -> bool {
        matches!(self.why, Trouble::DiskFull | Trouble::NoTool) && now - self.at >= AGAIN_AFTER_MS
    }
}

pub struct Huddles {
    ports: HuddlesPorts,
    /// What did not come in. It costs minutes to find out again, so mostly it waits until the user asks or opens the
    /// app again.
    failed: Mutex<BTreeMap<HuddleKey, Failure>>,
    /// What the screens were told last.
    told: Mutex<Value>,
    in_a_call: AtomicBool,
}

impl Huddles {
    pub fn new(ports: HuddlesPorts) -> Self {
        Self { ports, failed: Mutex::default(), told: Mutex::default(), in_a_call: AtomicBool::new(false) }
    }

    fn failed(&self) -> MutexGuard<'_, BTreeMap<HuddleKey, Failure>> {
        self.failed.lock().expect("the lock of what did not come in")
    }

    /// Whether there is a call now. Its recording has the disk and the computer to itself.
    pub fn call_is_on(&self, on: bool) {
        self.in_a_call.store(on, Ordering::Relaxed);
    }

    /// Brings in the next huddle that is over. `None` when there is none, or a call is on.
    pub fn turn(&self, own_name: &str, language: Language) -> Option<RecordingId> {
        let go_on = || !self.in_a_call.load(Ordering::Relaxed);
        let HuddlesPorts { recorder, log, store, catalog, clock, .. } = &self.ports;
        let ports = HuddlePorts {
            recorder: recorder.as_ref(),
            log: log.as_ref(),
            store: store.as_ref(),
            catalog: catalog.as_ref(),
        };
        let mut brought = None;
        let waiting = waiting(&ports);
        if let Ok(waiting) = &waiting {
            self.forget_what_is_gone(waiting);
        }
        // What cannot be listed now, as while hex moves its folder, is there at the next look.
        for key in waiting.unwrap_or_default() {
            if !go_on() || self.failed().get(&key).is_some_and(|failure| !failure.may_be_over(clock.now())) {
                continue;
            }
            match bring_in(&ports, &key, own_name, language, &go_on) {
                Ok(id) => {
                    self.failed().remove(&key);
                    brought = Some(id);
                    break;
                }
                Err(SoundError::Failed(why)) => {
                    self.failed().insert(key, Failure { why, at: clock.now() });
                }
                Err(SoundError::Stopped) => break,
            }
        }
        self.tell_news();
        brought
    }

    /// One that its recorder threw away has nothing left to bring in. One that it left in the middle does not wait
    /// while it is at work, and is still there.
    fn forget_what_is_gone(&self, waiting: &[HuddleKey]) {
        if self.failed().is_empty() {
            return;
        }
        let left = self.ports.recorder.readiness().left;
        self.failed().retain(|key, _| waiting.contains(key) || left.contains(key));
    }

    /// Lets the screens know when something changed that they show.
    fn tell_news(&self) {
        let state = self.state();
        let before = std::mem::replace(&mut *self.told.lock().expect("the lock of what was told"), state.clone());
        if before != state {
            (self.ports.tell)(json!({ "kind": "huddles" }));
        }
    }

    /// Whether every huddle is recorded, and what the user can do about it when not.
    pub fn state(&self) -> Value {
        let readiness = self.ports.recorder.readiness();
        let failed = self.failed();
        let mut state = json!(readiness);
        if let Ok(brought) = self.ports.log.load() {
            let is_out = |key: &&HuddleKey| !brought.contains(key) && !failed.contains_key(key);
            state["stuck"] = json!(readiness.stuck + readiness.left.iter().filter(is_out).count());
        }
        state["failed"] = json!(failed.len());
        state["why"] = json!(failed.values().last().map(|failure| &failure.why));
        state
    }

    /// Tries again what did not come in. When it fails in the same way, that is news to whoever asked.
    pub fn try_again(&self) {
        self.failed().clear();
        *self.told.lock().expect("the lock of what was told") = Value::Null;
    }
}
