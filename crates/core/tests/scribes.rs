//! Who writes down what was said: what the user chose for that, what the computer can, and what becomes of a recording when
//! it goes wrong. Over the in-memory adapters.

use std::slice;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::adapters::driving::words::{Words, WordsPorts};
use recorder_core::application::said;
use recorder_core::domain::caption::{CaptionChange, CaptionRow};
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::language::Language::Portuguese;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::settings::{Scribe, Settings};
use recorder_core::domain::speech::{Engine, Speech, Word};
use recorder_core::ports::driven::clock::Clock;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::transcriber::{Obstacle, Readiness, Transcriber};
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;

/// What each of the two hears in every recording, a second after it began.
const BY_APPLE: &str = "Bom dia, pessoal.";
const BY_PARAKEET: &str = "Bom dia, pessoas.";
/// What Meet writes in every call.
const BY_MEET: &str = "Bom dia peçoal";

struct Bench {
    store: Arc<MemoryRecordingStore>,
    clock: Arc<ManualClock>,
    apple: Arc<MemoryTranscriber>,
    parakeet: Arc<MemoryTranscriber>,
    words: Arc<Words>,
    told: Arc<Mutex<Vec<Value>>>,
    /// What the screens would see each time that they are told of the fetching.
    seen: Arc<Mutex<Vec<Value>>>,
}

fn hearing(text: &str) -> Arc<MemoryTranscriber> {
    let word = |(i, text): (usize, &str)| {
        let start = 1_000 + i as i64 * 300;
        Word { start, end: start + 300, text: text.into() }
    };
    let others = text.split(' ').enumerate().map(word).collect();
    Arc::new(MemoryTranscriber::hearing(Speech { others, user: vec![] }))
}

fn choice(transcription: Scribe) -> Settings {
    Settings { transcription, ..Settings::default() }
}

fn bench(chosen: Scribe) -> Bench {
    let (apple, parakeet) = (hearing(BY_APPLE), hearing(BY_PARAKEET));
    let (store, clock) = (Arc::new(MemoryRecordingStore::default()), Arc::new(ManualClock::at(T0 + 60 * MINUTE)));
    let (told, seen) = (Arc::<Mutex<Vec<Value>>>::default(), Arc::<Mutex<Vec<Value>>>::default());
    let itself: Arc<OnceLock<Weak<Words>>> = Arc::default();
    let (telling, seeing, asking) = (told.clone(), seen.clone(), itself.clone());
    let ports = WordsPorts {
        store: store.clone(),
        catalog: Arc::new(MemoryCatalog::default()),
        clock: clock.clone(),
        apple: apple.clone(),
        parakeet: parakeet.clone(),
        tell: Arc::new(move |what: Value| {
            if what["kind"] == "transcription" {
                let words = asking.get().and_then(Weak::upgrade).expect("it is there by then");
                seeing.lock().unwrap().push(words.state());
            }
            telling.lock().unwrap().push(what);
        }),
    };
    let words = Arc::new(Words::new(ports, &choice(chosen), "pt-BR"));
    itself.set(Arc::downgrade(&words)).unwrap();
    Bench { store, clock, apple, parakeet, words, told, seen }
}

impl Bench {
    /// One that is over, so many minutes after the first, with what Meet wrote in it when it is a call.
    fn over(&self, code: MeetingCode, minutes: i64) -> RecordingId {
        let mut recording = Recording::begin(code, String::new(), T0 + minutes * MINUTE);
        (recording.state, recording.duration, recording.seekable) = (RecordingState::Finished, MINUTE, true);
        recording.words_due = true;
        self.store.create(&recording).unwrap();
        if !recording.code.is_huddle() {
            let rows = vec![CaptionRow { row: 1, speaker: "Ana".into(), text: BY_MEET.into() }];
            let caption = CaptionChange { t: recording.started_at + 2_000, rows, gone: vec![] };
            self.store.append_event(&recording.id, &FeedEvent::Captions(caption)).unwrap();
        }
        let events = self.store.events(&recording.id).unwrap();
        self.store.save_transcript(&recording.id, &said(&recording, &events, "Davi", Portuguese)).unwrap();
        self.words.enlist(&recording.id);
        recording.id
    }

    fn call(&self) -> RecordingId {
        self.over(MeetingCode::parse("abc-defg-hij").unwrap(), 0)
    }

    fn huddle(&self) -> RecordingId {
        self.over(MeetingCode::huddle(), 30)
    }

    /// Does all that can be done now, and says for which recordings there is nothing more to wait for.
    fn work(&self) -> Vec<RecordingId> {
        let done = Mutex::new(Vec::new());
        for _ in 0..10 {
            if !self.words.turn("Davi", Portuguese, &|id| done.lock().unwrap().push(id.clone())) {
                return done.into_inner().unwrap();
            }
        }
        panic!("there is always more to do")
    }

    fn text(&self, id: &RecordingId) -> String {
        let lines = self.store.transcript(id).unwrap().lines;
        lines.into_iter().map(|line| line.text).collect::<Vec<_>>().join(" / ")
    }

    /// Who wrote down what is in the log, one after the other.
    fn by(&self, id: &RecordingId) -> Vec<Engine> {
        let by = |event| if let FeedEvent::Speech { by, .. } = event { Some(by) } else { None };
        self.store.events(id).unwrap().into_iter().filter_map(by).collect()
    }

    fn problems(&self, id: &RecordingId) -> Vec<String> {
        self.store.load(id).unwrap().problems
    }

    fn is_due(&self, id: &RecordingId) -> bool {
        self.store.load(id).unwrap().words_due
    }

    /// Fetches what is needed on a computer that records calls and huddles, a good while after the last time.
    fn fetch(&self) {
        self.clock.set(self.clock.now() + 10 * MINUTE);
        self.words.fetch(&|_| true);
    }

    fn told(&self) -> Vec<Value> {
        std::mem::take(&mut self.told.lock().unwrap())
    }

    fn is_missing(&self) -> [bool; 2] {
        [&self.apple, &self.parakeet].map(|engine| engine.readiness("pt-BR") != Readiness::Ready)
    }
}

fn broken() -> Trouble {
    Trouble::Other { said: "speech: it ended".into() }
}

#[test]
fn whoever_the_user_chose_writes_down_the_calls_and_the_huddles() {
    for (chosen, by, text) in
        [(Scribe::Apple, Engine::Apple, BY_APPLE), (Scribe::Parakeet, Engine::Parakeet, BY_PARAKEET)]
    {
        let b = bench(chosen);
        let (call, huddle) = (b.call(), b.huddle());
        assert_eq!(b.words.of(&call), json!({ "is": "waiting" }));
        assert_eq!(b.work(), [huddle.clone(), call.clone()]);
        for id in [&call, &huddle] {
            assert_eq!((b.by(id), b.text(id), b.is_due(id)), (vec![by], text.into(), false), "{chosen:?}");
            assert_eq!(b.problems(id), [""; 0]);
        }
    }
}

#[test]
fn it_listens_for_the_language_of_the_calls() {
    let b = bench(Scribe::Apple);
    b.call();
    b.work();
    assert_eq!(b.apple.spoken(), "pt-BR");
    let japanese = Settings { caption_language: "ja-JP".into(), ..Settings::default() };
    assert!(b.words.set_settings(&japanese) && !b.words.set_settings(&japanese), "it says whether that is new");
    let asked = b.huddle();
    b.work();
    assert_eq!((b.apple.spoken().as_str(), b.is_due(&asked)), ("ja-JP", false));
    // Whoever never said it speaks what the computer does.
    b.words.set_settings(&Settings { caption_language: String::new(), ..Settings::default() });
    b.words.again(&asked).unwrap();
    b.work();
    assert_eq!(b.apple.spoken(), "pt-BR");
}

#[test]
fn a_call_is_left_with_its_captions_where_nobody_is_to_listen() {
    let without_apple = bench(Scribe::Apple);
    without_apple.apple.meet(Some(Obstacle::Computer));
    for b in [bench(Scribe::Captions), without_apple] {
        let (call, huddle) = (b.call(), b.huddle());
        assert_eq!(b.words.of(&call), json!({ "is": "none" }), "nobody waits for more");
        assert!(!b.words.is_coming(&call) && b.words.is_coming(&huddle));
        assert_eq!(b.work(), [call.clone(), huddle.clone()], "and its copy can be made");
        assert_eq!((b.text(&call), b.by(&call), b.is_due(&call)), (BY_MEET.into(), vec![], false));
        assert_eq!((b.text(&huddle), b.by(&huddle)), (BY_PARAKEET.into(), vec![Engine::Parakeet]));
        let state = b.words.state();
        assert_eq!([&state["calls"], &state["huddles"]], [&Value::Null, &json!("parakeet")]);
    }
}

#[test]
fn a_call_goes_back_to_its_captions_when_the_user_wants_it_again_without_anybody_listening() {
    let b = bench(Scribe::Parakeet);
    let call = b.call();
    b.work();
    assert_eq!(b.text(&call), BY_PARAKEET);
    b.words.set_settings(&choice(Scribe::Captions));
    b.told();
    for time in ["once", "and once more"] {
        b.words.again(&call).unwrap();
        assert_eq!(b.work(), slice::from_ref(&call));
        assert_eq!((b.text(&call), b.is_due(&call)), (BY_MEET.into(), false), "{time}");
    }
    assert_eq!(b.by(&call).len(), 2, "what was heard, and that it does not count any more");
    let told = json!({ "kind": "words", "id": call, "words": { "is": "none" } });
    assert_eq!(b.told(), vec![told; 4], "when it is asked for, and when it is there");
    b.words.set_settings(&choice(Scribe::Apple));
    b.words.again(&call).unwrap();
    b.work();
    assert_eq!(b.text(&call), BY_APPLE);
}

#[test]
fn what_macos_cannot_listen_to_the_model_does_and_why_is_noted() {
    let b = bench(Scribe::Apple);
    let huddle = b.huddle();
    b.apple.fail_next(broken());
    assert_eq!(b.work(), slice::from_ref(&huddle));
    assert_eq!((b.by(&huddle), b.text(&huddle)), (vec![Engine::Parakeet], BY_PARAKEET.into()));
    assert_eq!(b.problems(&huddle), ["Another engine had to write it down: speech: it ended"]);
    assert_eq!(b.words.of(&huddle), json!({ "is": "none" }));
    b.words.again(&huddle).unwrap();
    assert_eq!(b.problems(&huddle), [""; 0]);
    b.work();
    assert_eq!((b.text(&huddle), b.problems(&huddle).len()), (BY_APPLE.into(), 0));

    // Both of them, and the first one's reason is the one that counts.
    b.words.again(&huddle).unwrap();
    b.apple.fail_next(broken());
    b.parakeet.fail_next(Trouble::Other { said: "it is no sound".into() });
    b.work();
    assert_eq!(b.words.of(&huddle), json!({ "is": "failed", "why": { "kind": "other", "said": "speech: it ended" } }));
    assert_eq!(b.problems(&huddle), ["What was said could not be written down."]);
}

#[test]
fn without_the_model_nobody_takes_over_and_a_call_still_has_its_captions() {
    let b = bench(Scribe::Apple);
    b.parakeet.lack(1);
    let call = b.call();
    b.apple.fail_next(broken());
    assert_eq!(b.work(), slice::from_ref(&call));
    assert_eq!(b.words.of(&call)["is"], "failed");
    assert_eq!((b.text(&call), b.is_due(&call), b.problems(&call)), (BY_MEET.into(), false, vec![]));
    // The model is not fetched for that.
    b.fetch();
    assert_eq!(b.is_missing(), [false, true]);
}

#[test]
fn what_goes_away_by_itself_is_waited_for_and_nobody_takes_over() {
    for why in [Trouble::DiskFull, Trouble::Offline] {
        let b = bench(Scribe::Apple);
        let huddle = b.huddle();
        b.apple.fail_next(why);
        b.work();
        assert_eq!((b.words.of(&huddle)["is"].as_str(), b.is_due(&huddle)), (Some("failed"), true));
        assert_eq!(b.by(&huddle), []);
    }
}

#[test]
fn only_what_is_needed_is_fetched() {
    let fetched = |chosen: Scribe, are_recorded: fn(bool) -> bool| {
        let b = bench(chosen);
        b.apple.lack(1);
        b.parakeet.lack(1);
        b.words.fetch(&are_recorded);
        b.is_missing().map(|is| !is)
    };
    assert_eq!(fetched(Scribe::Apple, |_| true), [true, false]);
    assert_eq!(fetched(Scribe::Apple, |huddles| !huddles), [true, false], "for calls alone too");
    assert_eq!(fetched(Scribe::Apple, |_| false), [false, false]);
    assert_eq!(fetched(Scribe::Parakeet, |huddles| !huddles), [false, true]);
    assert_eq!(fetched(Scribe::Captions, |_| true), [false, true]);
    assert_eq!(fetched(Scribe::Captions, |huddles| !huddles), [false, false], "Meet writes them");
}

#[test]
fn a_call_that_waits_for_what_is_fetched_has_its_captions_meanwhile() {
    let b = bench(Scribe::Apple);
    b.apple.lack(1);
    let call = b.call();
    assert_eq!(b.words.of(&call), json!({ "is": "fetching" }));
    assert_eq!((b.work(), b.text(&call)), (vec![], BY_MEET.into()));
    b.fetch();
    assert_eq!((b.work(), b.text(&call)), (vec![call.clone()], BY_APPLE.into()));
}

#[test]
fn how_far_each_of_the_two_is_is_told_apart() {
    let b = bench(Scribe::Apple);
    b.apple.lack(1);
    b.parakeet.lack(3_000_000);
    b.fetch();
    let of_the_model = json!({ "is": "missing", "megabytes": 3 });
    let at = |share: u32| {
        let of_apples = json!({ "is": "coming", "share": share, "megabytes": 1 });
        json!({ "calls": "apple", "huddles": "apple", "apple": of_apples, "parakeet": of_the_model })
    };
    assert_eq!(b.seen.lock().unwrap()[..3], [at(0), at(50), at(99)]);
    let state = json!({ "calls": "apple", "huddles": "apple", "apple": { "is": "ready" }, "parakeet": of_the_model });
    assert_eq!(b.words.state(), state);
    assert_eq!(b.words.state_for_huddles(), json!({ "is": "ready" }));
    b.apple.meet(Some(Obstacle::Language));
    assert_eq!(b.words.state()["apple"], json!({ "is": "cannot", "why": "language" }));
    assert_eq!(b.words.state_for_huddles(), of_the_model);
}

#[test]
fn while_macos_does_not_get_what_it_needs_everything_is_as_without_it() {
    let b = bench(Scribe::Apple);
    b.apple.lack(1);
    b.parakeet.lack(1);
    b.apple.fail_next(broken());
    let (call, huddle) = (b.call(), b.huddle());
    b.fetch();
    assert_eq!(b.is_missing(), [true, false], "the huddle's words do not wait for it");
    let state = b.words.state();
    assert_eq!([&state["calls"], &state["huddles"]], [&Value::Null, &json!("parakeet")]);
    assert_eq!(state["apple"]["is"], "failed");
    b.work();
    assert_eq!([b.text(&call), b.text(&huddle)], [BY_MEET, BY_PARAKEET]);
    // It is tried again all the same.
    b.fetch();
    assert_eq!((b.is_missing(), b.words.state()["calls"].clone()), ([false, false], json!("apple")));
}

#[test]
fn without_a_network_macos_is_waited_for() {
    let b = bench(Scribe::Apple);
    b.apple.lack(1);
    b.parakeet.lack(1);
    b.apple.fail_next(Trouble::Offline);
    let call = b.call();
    b.fetch();
    assert_eq!((b.is_missing(), b.words.state()["calls"].clone()), ([true, true], json!("apple")));
    assert_eq!((b.work(), b.words.of(&call)), (vec![], json!({ "is": "fetching" })));
    b.words.try_again();
    b.words.fetch(&|_| true);
    assert_eq!(b.work(), [call]);
}
