//! The desk's film room: the video of each recording, made after the call, one at a time on a thread of its own.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::application::film::{film, order, FilmPorts};
use crate::application::library;
use crate::domain::language::Language;
use crate::domain::meeting::MeetingCode;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{RecordingId, RecordingState};
use crate::ports::driven::clock::Clock;
use crate::ports::driven::downloads::Downloads;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::video_maker::{VideoError, VideoMaker};

/// How often it is looked at whether the call that a video waits for has ended.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

pub struct VideosPorts {
    pub store: Arc<dyn RecordingStore>,
    pub clock: Arc<dyn Clock>,
    pub maker: Arc<dyn VideoMaker>,
    pub downloads: Arc<dyn Downloads>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

#[derive(Default)]
struct Work {
    /// The last one here is the next: whoever has just left a call, or has just asked, does not wait for older ones. A
    /// huddle that comes in is the first here: none goes to a channel by itself, so nobody waits for it before asking.
    wanted: Vec<RecordingId>,
    /// What is being made at this moment, and how much of it is there, in hundredths.
    now: Option<(RecordingId, u32)>,
    /// Until the user asks again, or the app is opened again.
    failed: BTreeMap<RecordingId, Trouble>,
}

impl Work {
    fn is_making(&self, id: &RecordingId) -> bool {
        self.now.as_ref().is_some_and(|(now, _)| now == id)
    }
}

pub struct Videos {
    ports: VideosPorts,
    work: Mutex<Work>,
    in_a_call: AtomicBool,
}

impl Videos {
    pub fn new(ports: VideosPorts) -> Self {
        Self { ports, work: Mutex::default(), in_a_call: AtomicBool::new(false) }
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().expect("the film room's lock")
    }

    /// Whether there is a call now, which comes first: its recording has the disk and the computer to itself. `true` when
    /// that is news.
    pub fn call_is_on(&self, on: bool) -> bool {
        if self.in_a_call.swap(on, Ordering::Relaxed) == on {
            return false;
        }
        let waiting: Vec<_> = {
            let work = self.work();
            work.wanted.iter().chain(work.now.iter().map(|(id, _)| id)).cloned().collect()
        };
        waiting.iter().for_each(|id| self.told(id));
        true
    }

    /// Whether it is made soon without anybody asking, so that who needs it can wait for it.
    pub fn is_coming(&self, id: &RecordingId) -> bool {
        let work = self.work();
        (work.wanted.contains(id) || work.is_making(id)) && self.ports.maker.can_make()
    }

    /// Wants the video of a recording that ended, when it is still to be made. Every recording comes by here again each
    /// time the app opens.
    pub fn enlist(&self, id: &RecordingId) {
        let mut work = self.work();
        if work.wanted.contains(id) || work.is_making(id) || work.failed.contains_key(id) {
            return;
        }
        // Read only now: that a video is there is noted before it stops being the one that is made.
        let recording = self.ports.store.load(id);
        if !recording.is_ok_and(|r| r.state == RecordingState::Finished && r.video_due) {
            return;
        }
        let place = if id.is_of(&MeetingCode::huddle()) { 0 } else { work.wanted.len() };
        work.wanted.insert(place, id.clone());
        drop(work);
        self.told(id);
    }

    /// Somebody waits for it now. One that is not in line has its video, or none is made.
    pub fn hurry(&self, id: &RecordingId) {
        let mut work = self.work();
        if let Some(place) = work.wanted.iter().position(|wanted| wanted == id) {
            let next = work.wanted.remove(place);
            work.wanted.push(next);
        }
    }

    /// For a recording that was deleted. What is being made of it stops.
    pub fn forget(&self, id: &RecordingId) {
        let mut work = self.work();
        work.wanted.retain(|wanted| wanted != id);
        work.failed.remove(id);
        work.now.take_if(|(now, _)| now == id);
    }

    /// Makes the next video. `false` when there was none to make. What somebody says at the end of their turn is in the
    /// video of a huddle to its last word when that is written down, so it waits for words that are coming.
    pub fn turn(&self, own_name: &str, language: Language, has_words_coming: &dyn Fn(&RecordingId) -> bool) -> bool {
        let Some(id) = self.next(has_words_coming) else { return false };
        let VideosPorts { store, clock, maker, .. } = &self.ports;
        let ports = FilmPorts { store: store.as_ref(), clock: clock.as_ref(), maker: maker.as_ref() };
        let done = film(&ports, &id, own_name, language, &|share| self.hear(&id, share));
        if done == Err(VideoError::Stopped) {
            return true;
        }
        let mut work = self.work();
        work.now = None;
        if let Err(VideoError::Failed(why)) = done {
            work.failed.insert(id.clone(), why);
        }
        drop(work);
        self.told(&id);
        true
    }

    fn next(&self, has_words_coming: &dyn Fn(&RecordingId) -> bool) -> Option<RecordingId> {
        if self.in_a_call.load(Ordering::Relaxed) {
            return None;
        }
        let mut work = self.work();
        let next = self.ready(&work, has_words_coming)?;
        let id = work.wanted.remove(next);
        work.now = Some((id.clone(), 0));
        Some(id)
    }

    fn ready(&self, work: &Work, has_words_coming: &dyn Fn(&RecordingId) -> bool) -> Option<usize> {
        // Its files are rewritten when the call ends, and it waits for that.
        let is_whole = |id: &RecordingId| self.ports.store.load(id).is_ok_and(|recording| recording.seekable);
        let ready = |id: &RecordingId| is_whole(id) && !has_words_coming(id);
        work.wanted.iter().rposition(ready).filter(|_| self.ports.maker.can_make())
    }

    /// Whether one is being made, or could be at once.
    pub fn is_at_work(&self) -> bool {
        let work = self.work();
        work.now.is_some() || self.ready(&work, &|_| false).is_some()
    }

    /// Notes how far it is. `false` when nobody wants it any more. Whoever makes the video goes on when this is answered,
    /// and that is after the call when there is one.
    fn hear(&self, id: &RecordingId, share: u32) -> bool {
        let before = match &mut self.work().now {
            Some((now, before)) if now == id => std::mem::replace(before, share),
            _ => return false,
        };
        if before != share {
            self.told(id);
        }
        while self.in_a_call.load(Ordering::Relaxed) && self.work().is_making(id) {
            thread::sleep(LOOK_AGAIN);
        }
        self.work().is_making(id)
    }

    fn told(&self, id: &RecordingId) {
        (self.ports.tell)(json!({ "kind": "video", "id": id, "video": self.of(id) }));
    }

    /// How the video of a recording is: there, on its way, or not.
    pub fn of(&self, id: &RecordingId) -> Value {
        let work = self.work();
        let failed = |why: &Trouble| json!({ "is": "failed", "why": why });
        let after_the_call = self.in_a_call.load(Ordering::Relaxed);
        match &work.now {
            Some((now, share)) if now == id && after_the_call => json!({ "is": "after_the_call", "share": share }),
            Some((now, share)) if now == id => json!({ "is": "making", "share": share }),
            _ if self.ports.store.video(id).is_ok() => json!({ "is": "ready" }),
            // It is made as soon as there is one.
            _ if work.wanted.contains(id) && !self.ports.maker.can_make() => failed(&Trouble::NoTool),
            _ if work.wanted.contains(id) && after_the_call => json!({ "is": "after_the_call", "share": 0 }),
            _ if work.wanted.contains(id) => json!({ "is": "waiting" }),
            _ => work.failed.get(id).map_or_else(|| json!({ "is": "none" }), failed),
        }
    }

    /// Answers a screen. `None` for a question that is not of this place.
    pub fn ask(&self, what: &str, data: &Value) -> Option<Result<Value, String>> {
        let id = || data["id"].as_str().and_then(RecordingId::parse).ok_or_else(|| "that is not a recording".into());
        match what {
            "make-video" => Some(id().and_then(|id| self.make(&id))),
            "download" => Some(id().and_then(|id| self.download(&id))),
            _ => None,
        }
    }

    /// The user wants it, and now.
    fn make(&self, id: &RecordingId) -> Result<Value, String> {
        if self.ports.store.video(id).is_err() {
            order(self.ports.store.as_ref(), id).map_err(|error| error.to_string())?;
            let mut work = self.work();
            work.failed.remove(id);
            if !work.is_making(id) {
                work.wanted.retain(|wanted| wanted != id);
                work.wanted.push(id.clone());
            }
            drop(work);
            self.told(id);
        }
        Ok(self.of(id))
    }

    fn download(&self, id: &RecordingId) -> Result<Value, String> {
        let VideosPorts { store, clock, downloads, .. } = &self.ports;
        let place = library::download(store.as_ref(), downloads.as_ref(), clock.as_ref(), id);
        place.map(|path| json!({ "path": path })).map_err(|error| error.to_string())
    }
}
