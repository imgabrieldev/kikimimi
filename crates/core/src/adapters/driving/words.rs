//! The desk's writing room: what was said in each huddle, written down after it, one at a time. What is needed for that is
//! fetched first, once, on a thread of its own.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::application::write_down::{order, write_down, WritePorts};
use crate::domain::language::Language;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{RecordingId, RecordingState};
use crate::domain::EpochMs;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::transcriber::{Transcriber, TranscriberError};
use crate::ports::driven::StorageError;

/// How often it is looked at whether the call that the work waits for has ended.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// How long after it went wrong the fetching is tried again by itself.
const FETCH_AGAIN_AFTER_MS: i64 = 10 * 60 * 1000;
const MEGABYTE: u64 = 1_000_000;

pub struct WordsPorts {
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub clock: Arc<dyn Clock>,
    pub transcriber: Arc<dyn Transcriber>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

#[derive(Default)]
struct Work {
    /// The last one here is the next: whoever has just left a huddle does not wait for older ones.
    wanted: Vec<RecordingId>,
    /// What is being written down at this moment, and how much of it is done, in hundredths.
    now: Option<(RecordingId, u32)>,
    /// Until the user asks again, or the app is opened again.
    failed: BTreeMap<RecordingId, Trouble>,
    /// How much of what is needed is here, while it is being fetched.
    fetched: Option<u32>,
    not_fetched: Option<(Trouble, EpochMs)>,
}

impl Work {
    fn is_writing(&self, id: &RecordingId) -> bool {
        self.now.as_ref().is_some_and(|(now, _)| now == id)
    }
}

pub struct Words {
    ports: WordsPorts,
    work: Mutex<Work>,
    in_a_call: AtomicBool,
}

impl Words {
    pub fn new(ports: WordsPorts) -> Self {
        Self { ports, work: Mutex::default(), in_a_call: AtomicBool::new(false) }
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().expect("the writing room's lock")
    }

    fn is_in_a_call(&self) -> bool {
        self.in_a_call.load(Ordering::Relaxed)
    }

    /// Whether there is a call now, which has the computer and the network to itself.
    pub fn call_is_on(&self, on: bool) {
        if self.in_a_call.swap(on, Ordering::Relaxed) == on {
            return;
        }
        let waiting: Vec<_> = {
            let work = self.work();
            work.wanted.iter().chain(work.now.iter().map(|(id, _)| id)).cloned().collect()
        };
        waiting.iter().for_each(|id| self.told(id));
    }

    /// Whether a recording waits for its words.
    pub fn are_awaited(&self) -> bool {
        !self.work().wanted.is_empty()
    }

    /// Whether it is done soon without anybody asking, so that who needs it can wait for it.
    pub fn is_coming(&self, id: &RecordingId) -> bool {
        let work = self.work();
        (work.wanted.contains(id) || work.is_writing(id)) && self.ports.transcriber.missing() == 0
    }

    /// Wants the words of a recording that ended, when they are still to be written down. Every recording comes by here
    /// again each time the app opens.
    pub fn enlist(&self, id: &RecordingId) {
        let mut work = self.work();
        if work.wanted.contains(id) || work.is_writing(id) || work.failed.contains_key(id) {
            return;
        }
        let recording = self.ports.store.load(id);
        if !recording.is_ok_and(|recording| recording.state == RecordingState::Finished && recording.words_due) {
            return;
        }
        work.wanted.push(id.clone());
        drop(work);
        self.told(id);
    }

    /// For a recording that was deleted. What is being written down of it stops.
    pub fn forget(&self, id: &RecordingId) {
        let mut work = self.work();
        work.wanted.retain(|wanted| wanted != id);
        work.now.take_if(|(now, _)| now == id);
    }

    /// Writes down the next one, and `after` hears which it was when there is nothing more to wait for. `false` when there
    /// was none that could be written down.
    pub fn turn(&self, own_name: &str, language: Language, after: &dyn Fn(&RecordingId)) -> bool {
        let Some(id) = self.next() else { return false };
        let WordsPorts { store, catalog, clock, transcriber, .. } = &self.ports;
        let ports = WritePorts {
            store: store.as_ref(),
            catalog: catalog.as_ref(),
            clock: clock.as_ref(),
            transcriber: transcriber.as_ref(),
        };
        let done = write_down(&ports, &id, own_name, language, &|share| self.hear(&id, share));
        if done == Err(TranscriberError::Stopped) {
            return true;
        }
        let mut work = self.work();
        work.now = None;
        if let Err(TranscriberError::Failed(why)) = done {
            work.failed.insert(id.clone(), why);
        }
        drop(work);
        self.told(&id);
        after(&id);
        true
    }

    fn next(&self) -> Option<RecordingId> {
        if self.is_in_a_call() {
            return None;
        }
        let mut work = self.work();
        let next = self.ready(&work)?;
        let id = work.wanted.remove(next);
        work.now = Some((id.clone(), 0));
        Some(id)
    }

    fn ready(&self, work: &Work) -> Option<usize> {
        if self.ports.transcriber.missing() > 0 {
            return None;
        }
        // Its two sides become one sound when it ends, and it waits for that.
        work.wanted.iter().rposition(|id| self.ports.store.load(id).is_ok_and(|recording| recording.seekable))
    }

    /// Whether one is being written down, or could be at once.
    pub fn is_at_work(&self) -> bool {
        let work = self.work();
        work.now.is_some() || self.ready(&work).is_some()
    }

    /// Notes how far it is. `false` when nobody wants it any more. The work goes on when this is answered, and that is
    /// after the call when there is one.
    fn hear(&self, id: &RecordingId, share: u32) -> bool {
        let before = match &mut self.work().now {
            Some((now, before)) if now == id => std::mem::replace(before, share),
            _ => return false,
        };
        if before != share {
            self.told(id);
        }
        while self.is_in_a_call() && self.work().is_writing(id) {
            thread::sleep(LOOK_AGAIN);
        }
        self.work().is_writing(id)
    }

    /// Fetches what is needed, when it is not here yet. A call stops it, and it goes on after that. It is some hundred
    /// megabytes, and also stops when it is not wanted any more.
    pub fn fetch(&self, is_wanted: &dyn Fn() -> bool) {
        let now = self.ports.clock.now();
        let is_too_soon = |(_, at): &(Trouble, EpochMs)| now - at < FETCH_AGAIN_AFTER_MS;
        if self.is_in_a_call()
            || self.ports.transcriber.missing() == 0
            || self.work().not_fetched.as_ref().is_some_and(is_too_soon)
        {
            return;
        }
        let done = self.ports.transcriber.fetch(&|share| {
            let before = self.work().fetched.replace(share);
            if before != Some(share) {
                self.told_of_the_fetching();
            }
            !self.is_in_a_call() && is_wanted()
        });
        let mut work = self.work();
        work.fetched = None;
        work.not_fetched = match done {
            Err(TranscriberError::Failed(why)) => Some((why, self.ports.clock.now())),
            Ok(()) | Err(TranscriberError::Stopped) => None,
        };
        let waiting = work.wanted.clone();
        drop(work);
        self.told_of_the_fetching();
        waiting.iter().for_each(|id| self.told(id));
    }

    /// The user does not want to wait for the next try.
    pub fn try_again(&self) {
        self.work().not_fetched = None;
        self.told_of_the_fetching();
    }

    fn told(&self, id: &RecordingId) {
        (self.ports.tell)(json!({ "kind": "words", "id": id, "words": self.of(id) }));
    }

    fn told_of_the_fetching(&self) {
        (self.ports.tell)(json!({ "kind": "huddles" }));
    }

    /// How it is with what is needed: here, on its way, or not.
    pub fn state(&self) -> Value {
        let missing = self.ports.transcriber.missing();
        let work = self.work();
        let mut state = match (&work.fetched, &work.not_fetched) {
            _ if missing == 0 => json!({ "is": "ready" }),
            (Some(share), _) => json!({ "is": "coming", "share": share }),
            (None, Some((why, _))) => json!({ "is": "failed", "why": why }),
            (None, None) => json!({ "is": "missing" }),
        };
        state["megabytes"] = json!(missing.div_ceil(MEGABYTE));
        state
    }

    /// How it is with the words of a recording: on their way, or not. `none` for one that has all it will have.
    pub fn of(&self, id: &RecordingId) -> Value {
        let after_the_call = self.is_in_a_call();
        let work = self.work();
        match &work.now {
            Some((now, share)) if now == id && after_the_call => json!({ "is": "after_the_call", "share": share }),
            Some((now, share)) if now == id => json!({ "is": "writing", "share": share }),
            _ if work.wanted.contains(id) && self.ports.transcriber.missing() > 0 => json!({ "is": "fetching" }),
            _ if work.wanted.contains(id) && after_the_call => json!({ "is": "after_the_call", "share": 0 }),
            _ if work.wanted.contains(id) => json!({ "is": "waiting" }),
            _ => {
                work.failed.get(id).map_or_else(|| json!({ "is": "none" }), |why| json!({ "is": "failed", "why": why }))
            }
        }
    }

    /// The user wants it once more.
    pub fn again(&self, id: &RecordingId) -> Result<(), StorageError> {
        order(self.ports.store.as_ref(), id)?;
        self.work().failed.remove(id);
        self.enlist(id);
        Ok(())
    }
}
