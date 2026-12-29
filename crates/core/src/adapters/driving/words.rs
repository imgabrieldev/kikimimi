//! The desk's writing room: what was said in each recording, written down after it, one at a time, by whatever the user
//! chose for that. What it needs is fetched first, once, on a thread of its own.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::application::write_down::{leave, order, write_down, Wishes, WritePorts};
use crate::domain::language::Language;
use crate::domain::meeting::MeetingCode;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{RecordingId, RecordingState};
use crate::domain::settings::{Scribe, Settings};
use crate::domain::speech::Engine;
use crate::domain::EpochMs;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};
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
    pub apple: Arc<dyn Transcriber>,
    pub parakeet: Arc<dyn Transcriber>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

/// What the user chose.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    scribe: Scribe,
    /// What is spoken in the calls, as Meet writes it.
    spoken: String,
}

#[derive(Default)]
struct Work {
    /// The last one here is the next: whoever has just left a huddle does not wait for older ones.
    wanted: Vec<RecordingId>,
    /// What is being written down at this moment, and how much of it is done, in hundredths.
    now: Option<(RecordingId, u32)>,
    /// Until the user asks again, or the app is opened again.
    failed: BTreeMap<RecordingId, Trouble>,
    /// What gets what it needs at this moment, and how much of that is here.
    fetched: Option<(Engine, u32)>,
    not_fetched: BTreeMap<Engine, (Trouble, EpochMs)>,
}

impl Work {
    fn is_writing(&self, id: &RecordingId) -> bool {
        self.now.as_ref().is_some_and(|(now, _)| now == id)
    }
}

pub struct Words {
    ports: WordsPorts,
    /// What is spoken where the computer is, until the user says it.
    guess: &'static str,
    choice: Mutex<Choice>,
    work: Mutex<Work>,
    in_a_call: AtomicBool,
}

impl Words {
    pub fn new(ports: WordsPorts, settings: &Settings, guess: &'static str) -> Self {
        let choice = Mutex::new(chosen(settings, guess));
        Self { ports, guess, choice, work: Mutex::default(), in_a_call: AtomicBool::new(false) }
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().expect("the writing room's lock")
    }

    fn choice(&self) -> Choice {
        self.choice.lock().expect("the choice's lock").clone()
    }

    /// `true` when the user chose otherwise than before.
    pub fn set_settings(&self, settings: &Settings) -> bool {
        let new = chosen(settings, self.guess);
        let mut choice = self.choice.lock().expect("the choice's lock");
        let is_another = *choice != new;
        *choice = new;
        is_another
    }

    fn transcriber(&self, engine: Engine) -> &dyn Transcriber {
        match engine {
            Engine::Apple => self.ports.apple.as_ref(),
            Engine::Parakeet => self.ports.parakeet.as_ref(),
        }
    }

    fn readiness(&self, engine: Engine) -> Readiness {
        self.transcriber(engine).readiness(&self.choice().spoken)
    }

    /// What writes down a call, or a huddle. `None` for a call that is left with what Meet wrote.
    fn engine(&self, is_huddle: bool) -> Option<Engine> {
        let has_apple = || !matches!(self.readiness(Engine::Apple), Readiness::Cannot(_));
        self.choice().scribe.engine(is_huddle, has_apple)
    }

    fn engine_of(&self, id: &RecordingId) -> Option<Engine> {
        self.engine(is_huddle(id))
    }

    fn can_begin(&self, id: &RecordingId) -> bool {
        self.engine_of(id).is_some_and(|engine| self.readiness(engine) == Readiness::Ready)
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

    /// Whether it is done soon without anybody asking, so that who needs it can wait for it.
    pub fn is_coming(&self, id: &RecordingId) -> bool {
        let is_wanted = {
            let work = self.work();
            work.wanted.contains(id) || work.is_writing(id)
        };
        is_wanted && self.can_begin(id)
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
        if self.engine_of(id).is_none() {
            // When this cannot be noted it is asked again the next time.
            let _ = leave(self.ports.store.as_ref(), id);
            return;
        }
        work.wanted.push(id.clone());
        drop(work);
        self.told(id);
    }

    /// The user chose something else, and some of those that wait have nobody for them any more.
    fn let_go(&self) {
        let left: Vec<_> = {
            let mut work = self.work();
            let (wanted, left) = work.wanted.drain(..).partition(|id| self.engine_of(id).is_some());
            work.wanted = wanted;
            left
        };
        for id in left {
            let _ = leave(self.ports.store.as_ref(), &id);
            self.told(&id);
        }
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
        self.let_go();
        let Some((id, by)) = self.next() else { return false };
        let WordsPorts { store, catalog, clock, .. } = &self.ports;
        let ports = WritePorts {
            store: store.as_ref(),
            catalog: catalog.as_ref(),
            clock: clock.as_ref(),
            transcriber: self.transcriber(by),
        };
        let wishes = Wishes { by, spoken: &self.choice().spoken, own_name, language };
        let done = write_down(&ports, &id, &wishes, &|share| self.hear(&id, share));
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

    fn next(&self) -> Option<(RecordingId, Engine)> {
        if self.is_in_a_call() {
            return None;
        }
        let mut work = self.work();
        let next = self.ready(&work)?;
        let id = work.wanted.remove(next);
        let by = self.engine_of(&id)?;
        work.now = Some((id.clone(), 0));
        Some((id, by))
    }

    fn ready(&self, work: &Work) -> Option<usize> {
        // Its files are made ready to be played when it ends, and it waits for that.
        let is_whole = |id: &RecordingId| self.ports.store.load(id).is_ok_and(|recording| recording.seekable);
        work.wanted.iter().rposition(|id| self.can_begin(id) && is_whole(id))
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
    /// megabytes, and also stops when it is not wanted any more: `are_recorded` says whether calls are, and huddles.
    pub fn fetch(&self, are_recorded: &dyn Fn(bool) -> bool) {
        for engine in [Engine::Apple, Engine::Parakeet] {
            self.fetch_for(engine, &|| self.is_needed(engine, are_recorded));
        }
    }

    fn is_needed(&self, engine: Engine, are_recorded: &dyn Fn(bool) -> bool) -> bool {
        // One that was recorded waits for its words also when no more of them are wanted.
        let are_awaited = |huddles| self.work().wanted.iter().any(|id| is_huddle(id) == huddles);
        let is_its = |huddles| self.engine(huddles) == Some(engine);
        [false, true].into_iter().any(|huddles| (are_recorded(huddles) || are_awaited(huddles)) && is_its(huddles))
    }

    fn fetch_for(&self, engine: Engine, is_wanted: &dyn Fn() -> bool) {
        let now = self.ports.clock.now();
        let is_too_soon = |(_, at): &(Trouble, EpochMs)| now - at < FETCH_AGAIN_AFTER_MS;
        let has_just_failed = self.work().not_fetched.get(&engine).is_some_and(is_too_soon);
        let lacks_something = || matches!(self.readiness(engine), Readiness::Lacks(_));
        if self.is_in_a_call() || has_just_failed || !is_wanted() || !lacks_something() {
            return;
        }
        let done = self.transcriber(engine).fetch(&self.choice().spoken, &|share| {
            let before = self.work().fetched.replace((engine, share));
            if before != Some((engine, share)) {
                self.told_of_the_fetching();
            }
            !self.is_in_a_call() && is_wanted()
        });
        let mut work = self.work();
        work.fetched = None;
        match done {
            Err(TranscriberError::Failed(why)) => work.not_fetched.insert(engine, (why, self.ports.clock.now())),
            Ok(()) | Err(TranscriberError::Stopped) => work.not_fetched.remove(&engine),
        };
        let waiting = work.wanted.clone();
        drop(work);
        self.told_of_the_fetching();
        waiting.iter().for_each(|id| self.told(id));
    }

    /// The user does not want to wait for the next try.
    pub fn try_again(&self) {
        self.work().not_fetched.clear();
        self.told_of_the_fetching();
    }

    fn told(&self, id: &RecordingId) {
        (self.ports.tell)(json!({ "kind": "words", "id": id, "words": self.of(id) }));
    }

    fn told_of_the_fetching(&self) {
        (self.ports.tell)(json!({ "kind": "transcription" }));
    }

    /// Who writes down the calls and who the huddles, and how each of the two is that can.
    pub fn state(&self) -> Value {
        json!({
            "calls": self.engine(false),
            "huddles": self.engine(true),
            "apple": self.state_of(Engine::Apple),
            "parakeet": self.state_of(Engine::Parakeet),
        })
    }

    /// The same of the one that huddles have.
    pub fn state_for_huddles(&self) -> Value {
        self.engine(true).map_or(Value::Null, |engine| self.state_of(engine))
    }

    /// How it is with what one of them needs: here, on its way, or not.
    fn state_of(&self, engine: Engine) -> Value {
        let bytes = match self.readiness(engine) {
            Readiness::Ready => return json!({ "is": "ready" }),
            Readiness::Cannot(why) => return json!({ "is": "cannot", "why": obstacle(why) }),
            Readiness::Lacks(bytes) => bytes,
        };
        let work = self.work();
        let mut state = match (&work.fetched, work.not_fetched.get(&engine)) {
            (Some((now, share)), _) if *now == engine => json!({ "is": "coming", "share": share }),
            (_, Some((why, _))) => json!({ "is": "failed", "why": why }),
            _ => json!({ "is": "missing" }),
        };
        // Not everybody says how much it is.
        state["megabytes"] = json!(bytes.map(|bytes| bytes.div_ceil(MEGABYTE)));
        state
    }

    /// How it is with the words of a recording: on their way, or not. `none` for one that has all it will have.
    pub fn of(&self, id: &RecordingId) -> Value {
        let (after_the_call, can_begin) = (self.is_in_a_call(), self.can_begin(id));
        let work = self.work();
        match &work.now {
            Some((now, share)) if now == id && after_the_call => json!({ "is": "after_the_call", "share": share }),
            Some((now, share)) if now == id => json!({ "is": "writing", "share": share }),
            _ if work.wanted.contains(id) && !can_begin => json!({ "is": "fetching" }),
            _ if work.wanted.contains(id) && after_the_call => json!({ "is": "after_the_call", "share": 0 }),
            _ if work.wanted.contains(id) => json!({ "is": "waiting" }),
            _ => {
                work.failed.get(id).map_or_else(|| json!({ "is": "none" }), |why| json!({ "is": "failed", "why": why }))
            }
        }
    }

    /// The user wants it once more.
    pub fn again(&self, id: &RecordingId) -> Result<(), StorageError> {
        if self.engine_of(id).is_none() {
            return Err(StorageError::Broken("Meet has written it down already".into()));
        }
        order(self.ports.store.as_ref(), id)?;
        self.work().failed.remove(id);
        self.enlist(id);
        Ok(())
    }
}

fn chosen(settings: &Settings, guess: &str) -> Choice {
    let spoken = if settings.caption_language.is_empty() { guess } else { &settings.caption_language };
    Choice { scribe: settings.transcription, spoken: spoken.into() }
}

fn is_huddle(id: &RecordingId) -> bool {
    id.is_of(&MeetingCode::huddle())
}

fn obstacle(why: Obstacle) -> &'static str {
    match why {
        Obstacle::System => "system",
        Obstacle::Computer => "computer",
        Obstacle::Language => "language",
    }
}
