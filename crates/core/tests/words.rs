//! What was said in a huddle, written down after it, over the in-memory adapters.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::adapters::driving::words::{Words, WordsPorts};
use recorder_core::application::library;
use recorder_core::application::write_down::{order, write_down, Wishes, WritePorts};
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::huddle::{Sighting, Tile, Window};
use recorder_core::domain::language::Language::{self, English, Portuguese};
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::settings::Settings;
use recorder_core::domain::speech::{Engine, Speech, Word};
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};
use recorder_core::ports::driven::StorageError;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;

/// Words of 300 ms, one right after the other.
fn said(from: i64, text: &str) -> Vec<Word> {
    let word = |(i, text): (usize, &str)| {
        let start = from + i as i64 * 300;
        Word { start, end: start + 300, text: text.into() }
    };
    text.split(' ').enumerate().map(word).collect()
}

fn speech() -> Speech {
    Speech { others: said(10_000, "Bom dia, Davi."), user: said(12_000, "Bom dia, Ana.") }
}

fn broken() -> Trouble {
    Trouble::Other { said: "it is no sound".into() }
}

type Hook = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

struct Bench<T: Transcriber = MemoryTranscriber> {
    store: Arc<MemoryRecordingStore>,
    catalog: Arc<MemoryCatalog>,
    clock: Arc<ManualClock>,
    transcriber: Arc<T>,
    told: Arc<Mutex<Vec<Value>>>,
    /// Done once, when half of the next work is there.
    meanwhile: Hook,
}

fn bench() -> Bench {
    bench_with(MemoryTranscriber::hearing(speech()))
}

fn bench_with<T: Transcriber>(transcriber: T) -> Bench<T> {
    Bench {
        store: Arc::default(),
        catalog: Arc::default(),
        clock: Arc::new(ManualClock::at(T0)),
        transcriber: Arc::new(transcriber),
        told: Arc::default(),
        meanwhile: Hook::default(),
    }
}

impl<T: Transcriber + 'static> Bench<T> {
    /// A huddle with Ana that is over and has its sound, so many minutes after the first. Slack shows Ana as speaking from
    /// 10,500 to 12,400, and the user when it is told so.
    fn huddle(&self, minutes: i64, user_shown: bool) -> Recording {
        let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), T0 + minutes * MINUTE);
        (recording.state, recording.duration, recording.seekable) = (RecordingState::Finished, 5 * MINUTE, true);
        self.store.create(&recording).unwrap();
        let tile = |name: &str, is_user, speaks| Tile { name: name.into(), is_user, speaks };
        for (at, davi, ana) in
            [(0, false, false), (10_500, false, true), (12_400, user_shown, false), (14_500, false, false)]
        {
            let tiles = vec![tile("Davi", true, davi), tile("Ana", false, ana), tile("Bia", false, false)];
            let window = Some(Window { title: String::new(), tiles });
            let seen = Sighting { microphone: true, playing: true, window };
            let event = FeedEvent::Huddle { t: recording.started_at + at, seen };
            self.store.append_event(&recording.id, &event).unwrap();
        }
        recording
    }

    fn write(&self, id: &RecordingId, language: Language) -> Result<(), TranscriberError> {
        self.write_while(id, language, &|_| true)
    }

    fn write_while(
        &self,
        id: &RecordingId,
        language: Language,
        go_on: &dyn Fn(u32) -> bool,
    ) -> Result<(), TranscriberError> {
        let ports = WritePorts {
            store: self.store.as_ref(),
            catalog: self.catalog.as_ref(),
            clock: self.clock.as_ref(),
            transcribers: &[(Engine::Parakeet, self.transcriber.as_ref())],
        };
        let wishes = Wishes { spoken: "pt-BR", own_name: "Davi Melo", language };
        write_down(&ports, id, &wishes, go_on)
    }

    fn lines(&self, id: &RecordingId) -> Vec<String> {
        let transcript = self.store.transcript(id).unwrap_or_default();
        transcript.lines.into_iter().map(|line| format!("{}: {}", line.speaker, line.text)).collect()
    }

    /// The part of the desk.
    fn words(&self) -> Arc<Words> {
        let (told, meanwhile) = (self.told.clone(), self.meanwhile.clone());
        let ports = WordsPorts {
            store: self.store.clone(),
            catalog: self.catalog.clone(),
            clock: self.clock.clone(),
            apple: Arc::new(MemoryTranscriber::that_cannot(Obstacle::System)),
            parakeet: self.transcriber.clone(),
            tell: Arc::new(move |what: Value| {
                let act = if what["words"]["share"] == 50 { meanwhile.lock().unwrap().take() } else { None };
                told.lock().unwrap().push(what);
                if let Some(act) = act {
                    act();
                }
            }),
        };
        Arc::new(Words::new(ports, &Settings::default(), "pt-BR"))
    }

    fn told(&self) -> Vec<Value> {
        std::mem::take(&mut self.told.lock().unwrap())
    }
}

#[test]
fn it_is_written_down_by_name_and_can_be_found() {
    let b = bench();
    let id = b.huddle(0, true).id;
    b.write(&id, Portuguese).unwrap();
    assert_eq!(b.lines(&id), ["Ana: Bom dia, Davi.", "Davi Melo: Bom dia, Ana."]);
    let recording = b.store.load(&id).unwrap();
    assert_eq!((recording.words_due, recording.problems.len()), (false, 0));
    let found = &b.catalog.search("bom dia").unwrap()[0];
    assert_eq!(found.id, id);
    assert_eq!(b.catalog.list().unwrap()[0].people, ["Ana", "Davi Melo"]);
}

#[test]
fn it_is_done_once_until_the_user_wants_it_again() {
    let b = bench();
    let id = b.huddle(0, true).id;
    b.write(&id, Portuguese).unwrap();
    let another = MemoryTranscriber::hearing(Speech { others: said(10_000, "Bom dia, gente."), user: vec![] });
    let b = Bench { transcriber: Arc::new(another), ..b };
    b.write(&id, Portuguese).unwrap();
    assert_eq!(b.lines(&id).len(), 2, "nothing is due");
    order(b.store.as_ref(), &id).unwrap();
    b.write(&id, Portuguese).unwrap();
    assert_eq!(b.lines(&id), ["Ana: Bom dia, gente."], "in place of what there was");
}

#[test]
fn what_would_go_wrong_again_is_noted_and_the_rest_waits() {
    let b = bench();
    let id = b.huddle(0, true).id;
    let after = |why: Trouble| {
        b.transcriber.fail_next(why.clone());
        assert_eq!(b.write(&id, Portuguese), Err(TranscriberError::Failed(why)));
        let recording = b.store.load(&id).unwrap();
        (recording.words_due, recording.problems)
    };
    assert_eq!(after(Trouble::DiskFull), (true, vec![]), "somebody makes room, and it is tried again");
    assert_eq!(after(broken()), (false, vec!["What was said could not be written down.".into()]));
    order(b.store.as_ref(), &id).unwrap();
    assert_eq!(b.store.load(&id).unwrap().problems, [] as [&str; 0]);
    b.write(&id, Portuguese).unwrap();
    assert_eq!(b.lines(&id).len(), 2);
}

#[test]
fn words_that_find_no_room_are_still_to_be_written_down() {
    let b = bench();
    let id = b.huddle(0, true).id;
    b.catalog.set_full(true);
    assert_eq!(b.write(&id, Portuguese), Err(TranscriberError::Failed(Trouble::DiskFull)));
    assert!(b.store.load(&id).unwrap().words_due);
    b.catalog.set_full(false);
    b.write(&id, Portuguese).unwrap();
    assert_eq!((b.catalog.search("bom dia").unwrap().len(), b.store.load(&id).unwrap().words_due), (2, false));
}

#[test]
fn a_work_that_is_stopped_leaves_everything_to_be_done() {
    let b = bench();
    let before = b.huddle(0, true);
    assert_eq!(b.write_while(&before.id, Portuguese, &|share| share < 50), Err(TranscriberError::Stopped));
    assert_eq!(b.store.load(&before.id).unwrap(), before);
}

#[test]
fn what_slack_did_not_show_the_user_saying_is_told_and_stays_here() {
    let b = bench();
    let (shown, unseen) = (b.huddle(0, true).id, b.huddle(60, false).id);
    for id in [&shown, &unseen] {
        b.write(id, Portuguese).unwrap();
        assert_eq!(b.lines(id).len(), 2, "here is all of it");
    }
    let problems = |id| b.store.load(id).unwrap().problems;
    assert_eq!(problems(&shown), [] as [&str; 0]);
    assert_eq!(problems(&unseen), ["Slack did not show the user as speaking in all they said."]);
    let copied = |id| library::copied(b.store.as_ref(), b.clock.as_ref(), id, "Davi", Portuguese).unwrap();
    assert_eq!([&shown, &unseen].map(|id| copied(id).contains("Bom dia, Ana.")), [true, false]);
}

#[test]
fn it_is_told_when_no_word_was_heard_of_others_who_were_shown_speaking() {
    let of_the_user = MemoryTranscriber::hearing(Speech { others: vec![], user: said(12_000, "Bom dia, Ana.") });
    let b = bench_with(of_the_user);
    let speaks_until = |b: &Bench, id: &RecordingId, from: i64, to: i64| {
        for (at, speaks) in [(from, true), (to, false)] {
            let tiles = vec![Tile { name: "Ana".into(), is_user: false, speaks }];
            let window = Some(Window { title: String::new(), tiles });
            let seen = Sighting { microphone: true, playing: true, window };
            let t = b.store.load(id).unwrap().started_at + at;
            b.store.append_event(id, &FeedEvent::Huddle { t, seen }).unwrap();
        }
    };
    let (short, long) = (b.huddle(0, true).id, b.huddle(60, true).id);
    speaks_until(&b, &short, 20_000, 25_000);
    speaks_until(&b, &long, 20_000, 26_000);
    let problems = |id: &RecordingId| {
        order(b.store.as_ref(), id).unwrap();
        b.write(id, Portuguese).unwrap();
        b.store.load(id).unwrap().problems
    };
    assert_eq!(problems(&short), [] as [&str; 0], "it can have been a cough");
    assert_eq!(problems(&long), ["Nothing was heard of the others."]);
    b.store.change(&long, &|recording| recording.note_problem("Nothing was heard of the microphone.")).unwrap();
    assert_eq!(problems(&long).len(), 2, "and it is told once");
    let heard = bench();
    let id = heard.huddle(0, true).id;
    speaks_until(&heard, &id, 20_000, 26_000);
    heard.write(&id, Portuguese).unwrap();
    assert_eq!(heard.store.load(&id).unwrap().problems, [] as [&str; 0]);
}

#[test]
fn who_nobody_can_tell_has_a_name_in_the_users_language() {
    let b = bench();
    for (minutes, language, others) in [(0, Portuguese, "Outros"), (60, English, "Others")] {
        let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), T0 + minutes * MINUTE);
        (recording.state, recording.duration) = (RecordingState::Finished, MINUTE);
        b.store.create(&recording).unwrap();
        b.write(&recording.id, language).unwrap();
        assert_eq!(b.lines(&recording.id)[0], format!("{others}: Bom dia, Davi."));
    }
}

#[test]
fn only_a_huddle_that_is_over_is_written_down() {
    let b = bench();
    let mut huddle = b.huddle(0, true);
    huddle.state = RecordingState::Open;
    b.store.save(&huddle).unwrap();
    let words = b.words();
    words.enlist(&huddle.id);
    assert_eq!(words.of(&huddle.id), json!({ "is": "none" }), "not by itself");
    assert!(words.again(&huddle.id).is_err(), "nor when the user asks");
}

/// Somebody renames the recording while it is listened to.
struct Meanwhile(Arc<MemoryRecordingStore>);

impl Transcriber for Meanwhile {
    fn readiness(&self, _: &str) -> Readiness {
        Readiness::Ready
    }

    fn fetch(&self, _: &str, _: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        Ok(())
    }

    fn words(&self, recording: &Recording, _: &str, _: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        library::rename(self.0.as_ref(), &MemoryCatalog::default(), &recording.id, "Deploy").unwrap();
        Ok(speech())
    }
}

#[test]
fn a_name_the_user_gives_it_meanwhile_stays() {
    let store = Arc::new(MemoryRecordingStore::default());
    let b = Bench { store: store.clone(), ..bench_with(Meanwhile(store)) };
    let id = b.huddle(0, true).id;
    b.write(&id, Portuguese).unwrap();
    assert_eq!(
        (b.store.load(&id).unwrap().title, b.catalog.list().unwrap()[0].title.clone()),
        ("Deploy".into(), "Deploy".into())
    );
}

#[test]
fn the_latest_is_written_down_first_and_one_after_the_other() {
    let b = bench();
    let [first, second] = [0, 60].map(|minutes| b.huddle(minutes, true).id);
    let words = b.words();
    let written = Mutex::new(Vec::new());
    let turn = || words.turn("Davi", Portuguese, &|id| written.lock().unwrap().push(id.clone()));
    assert!(!turn(), "nobody asked for one");
    for id in [&first, &second, &second] {
        words.enlist(id);
    }
    let waiting = json!({ "is": "waiting" });
    assert_eq!([words.of(&first), words.of(&second)], [waiting.clone(), waiting]);
    assert!(words.is_coming(&first));
    assert!(turn() && turn() && !turn());
    assert_eq!(*written.lock().unwrap(), [second.clone(), first.clone()]);
    assert_eq!((words.of(&second), words.is_coming(&second)), (json!({ "is": "none" }), false));
    words.enlist(&second);
    assert!(!turn(), "it has them");
    let shares: Vec<_> =
        b.told().iter().filter(|told| told["id"] == json!(second)).map(|t| t["words"].clone()).collect();
    let expected = [
        json!({ "is": "waiting" }),
        json!({ "is": "writing", "share": 50 }),
        json!({ "is": "writing", "share": 99 }),
        json!({ "is": "none" }),
    ];
    assert_eq!(shares, expected);
}

#[test]
fn one_whose_sides_are_still_two_files_waits() {
    let b = bench();
    let mut recording = b.huddle(0, true);
    recording.seekable = false;
    b.store.save(&recording).unwrap();
    let words = b.words();
    words.enlist(&recording.id);
    assert!(!words.turn("Davi", Portuguese, &|_| {}));
    recording.seekable = true;
    b.store.save(&recording).unwrap();
    assert!(words.turn("Davi", Portuguese, &|_| {}));
}

#[test]
fn one_that_failed_waits_for_the_user_and_its_copy_does_not() {
    let b = bench();
    let id = b.huddle(0, true).id;
    let words = b.words();
    words.enlist(&id);
    b.transcriber.fail_next(broken());
    let given_up = AtomicU32::new(0);
    let turn = || {
        words.turn("Davi", Portuguese, &|_| {
            given_up.fetch_add(1, Ordering::Relaxed);
        })
    };
    assert!(turn());
    assert_eq!(given_up.load(Ordering::Relaxed), 1);
    let why = json!({ "kind": "other", "said": "it is no sound" });
    assert_eq!(words.of(&id), json!({ "is": "failed", "why": why }));
    assert_eq!(b.told().last().unwrap()["words"]["is"], "failed");
    words.enlist(&id);
    assert!(!turn(), "not by itself");
    words.again(&id).unwrap();
    assert_eq!(b.told().last().unwrap()["words"], json!({ "is": "waiting" }));
    assert!(turn());
    assert_eq!(b.lines(&id).len(), 2);
    assert!(words.again(&RecordingId::parse("20261223T143000Z-aaa-aaaa-aaa").unwrap()).is_err());

    // One that found the disk full is for the next time the app opens.
    let next = b.huddle(60, true).id;
    words.enlist(&next);
    b.transcriber.fail_next(Trouble::DiskFull);
    assert!(turn());
    words.enlist(&next);
    assert!(!turn(), "it does not go on trying until then");
    assert_eq!((words.of(&next)["is"].as_str(), b.store.load(&next).unwrap().words_due), (Some("failed"), true));
}

/// Does everything in 99 steps, and counts them.
#[derive(Default)]
struct Slow {
    done: AtomicU32,
    missing: AtomicU64,
}

impl Slow {
    fn work(&self, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        for share in 1..=99 {
            if !go_on(share) {
                return Err(TranscriberError::Stopped);
            }
            self.done.fetch_add(1, Ordering::Relaxed);
            sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    fn done(&self) -> u32 {
        self.done.load(Ordering::Relaxed)
    }
}

impl Transcriber for Slow {
    fn readiness(&self, _: &str) -> Readiness {
        match self.missing.load(Ordering::Relaxed) {
            0 => Readiness::Ready,
            bytes => Readiness::Lacks(Some(bytes)),
        }
    }

    fn fetch(&self, _: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        self.work(go_on)?;
        self.missing.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn words(&self, _: &Recording, _: &str, go_on: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        self.work(go_on)?;
        Ok(speech())
    }
}

fn until(what: &str, is: impl Fn() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < Duration::from_secs(5), "not within five seconds: {what}");
        sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_call_has_the_computer_to_itself_and_the_work_goes_on_after_it() {
    let b = bench_with(Slow::default());
    let id = b.huddle(0, true).id;
    let words = b.words();
    words.enlist(&id);
    b.told();
    // It is said again every second.
    words.call_is_on(true);
    words.call_is_on(true);
    let waits = json!({ "is": "after_the_call", "share": 0 });
    assert_eq!(words.of(&id), waits);
    assert_eq!(b.told(), [json!({ "kind": "words", "id": id, "words": waits })], "the screens hear it once");
    assert!(!words.turn("Davi", Portuguese, &|_| {}), "nothing begins during a call");
    words.call_is_on(false);
    let working = words.clone();
    let turn = spawn(move || working.turn("Davi", Portuguese, &|_| {}));
    let done = || b.transcriber.done();
    until("it began", || done() > 3);
    words.call_is_on(true);
    until("it stands still", || {
        let before = done();
        sleep(Duration::from_millis(20));
        before == done()
    });
    let at = done();
    assert!(at < 99);
    assert_eq!(words.of(&id)["is"], "after_the_call");
    assert!(words.is_coming(&id), "whoever needs them waits too");
    words.call_is_on(false);
    assert!(turn.join().unwrap());
    assert_eq!((done(), b.lines(&id).len()), (99, 2), "from where it was");
}

#[test]
fn one_that_is_deleted_before_its_turn_is_waited_for_no_more() {
    let b = bench();
    let [kept, deleted] = [0, 60].map(|minutes| b.huddle(minutes, true).id);
    let words = b.words();
    for id in [&kept, &deleted] {
        words.enlist(id);
    }
    words.forget(&deleted);
    assert_eq!([&kept, &deleted].map(|id| words.of(id)), [json!({ "is": "waiting" }), json!({ "is": "none" })]);
    words.forget(&kept);
    assert_eq!(words.of(&kept), json!({ "is": "none" }));
}

#[test]
fn one_that_is_deleted_while_it_is_written_down_leaves_nothing() {
    let b = bench_with(Slow::default());
    let id = b.huddle(0, true).id;
    let words = b.words();
    words.enlist(&id);
    let working = words.clone();
    let after = Arc::new(AtomicU32::new(0));
    let counting = after.clone();
    let turn = spawn(move || {
        working.turn("Davi", Portuguese, &|_| {
            counting.fetch_add(1, Ordering::Relaxed);
        })
    });
    until("it began", || b.transcriber.done() > 3);
    library::delete(b.store.as_ref(), b.catalog.as_ref(), &id).unwrap();
    words.forget(&id);
    assert!(turn.join().unwrap());
    assert!(b.transcriber.done() < 99);
    assert_eq!((after.load(Ordering::Relaxed), words.of(&id)), (0, json!({ "is": "none" })));
    assert_eq!(b.store.load(&id), Err(StorageError::Missing));
}

#[test]
fn one_that_is_deleted_while_it_waits_for_a_call_is_given_up_at_once() {
    let b = bench();
    let id = b.huddle(0, true).id;
    let words = b.words();
    words.enlist(&id);
    let calling = words.clone();
    *b.meanwhile.lock().unwrap() = Some(Box::new(move || calling.call_is_on(true)));
    let working = words.clone();
    let turn = spawn(move || working.turn("Davi", Portuguese, &|_| {}));
    let waits = json!({ "is": "after_the_call", "share": 50 });
    until("it waits", || words.of(&id) == waits);
    words.forget(&id);
    until("it is given up, and not when the call ends", || turn.is_finished());
}

#[test]
fn what_it_needs_is_fetched_once_and_a_huddle_waits_for_that() {
    let b = bench();
    b.transcriber.lack(671_500_000);
    let id = b.huddle(0, true).id;
    let words = b.words();
    words.enlist(&id);
    assert_eq!(words.state_for_huddles(), json!({ "is": "missing", "megabytes": 672 }));
    assert_eq!((words.of(&id), words.is_coming(&id)), (json!({ "is": "fetching" }), false));
    assert!(!words.turn("Davi", Portuguese, &|_| {}));
    b.told();
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles(), json!({ "is": "ready" }));
    let told = b.told();
    let kinds: Vec<_> = told.iter().map(|told| told["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["transcription", "transcription", "transcription", "transcription", "words"]);
    assert_eq!(told[4]["words"], json!({ "is": "waiting" }));
    words.fetch(&|_| true);
    assert_eq!(b.told(), [] as [Value; 0], "it is here");
    assert!(words.turn("Davi", Portuguese, &|_| {}));
}

#[test]
fn a_fetching_that_failed_is_tried_again_after_a_while_or_when_the_user_says() {
    let b = bench();
    b.transcriber.lack(1);
    let words = b.words();
    let fail = || {
        b.transcriber.fail_next(Trouble::Offline);
        words.fetch(&|_| true);
    };
    fail();
    let failed = json!({ "is": "failed", "why": { "kind": "offline" }, "megabytes": 1 });
    assert_eq!(words.state_for_huddles(), failed);
    b.clock.set(T0 + 10 * MINUTE - 1);
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles(), failed, "too soon");
    b.clock.set(T0 + 10 * MINUTE);
    fail();
    b.told();
    words.try_again();
    assert_eq!(b.told(), [json!({ "kind": "transcription" })]);
    assert_eq!(words.state_for_huddles()["is"], "missing");
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles()["is"], "ready");
}

/// What it says while it fetches, and what comes of it, each time.
struct Fetches(Mutex<Vec<(Vec<u32>, TranscriberError)>>);

impl Transcriber for Fetches {
    fn readiness(&self, _: &str) -> Readiness {
        Readiness::Lacks(Some(1))
    }

    fn fetch(&self, _: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        let (shares, end) = self.0.lock().unwrap().remove(0);
        assert!(shares.into_iter().all(go_on));
        Err(end)
    }

    fn words(&self, _: &Recording, _: &str, _: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        unreachable!("it never has what it needs")
    }
}

#[test]
fn how_far_the_fetching_is_is_told_when_it_gets_further_and_a_failure_is_over_with_the_next_try() {
    let failed = TranscriberError::Failed(Trouble::Offline);
    let b = bench_with(Fetches(Mutex::new(vec![(vec![5, 5, 6], failed), (vec![], TranscriberError::Stopped)])));
    let words = b.words();
    words.fetch(&|_| true);
    assert_eq!((b.told().len(), words.state_for_huddles()["is"].as_str()), (3, Some("failed")));
    b.clock.set(T0 + 10 * MINUTE);
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles()["is"], "missing", "a call stopped it, and nothing went wrong");
}

#[test]
fn a_call_has_the_network_to_itself() {
    let b = bench();
    b.transcriber.lack(1);
    let words = b.words();
    words.call_is_on(true);
    words.fetch(&|_| true);
    assert_eq!((words.state_for_huddles()["is"].as_str(), b.told()), (Some("missing"), vec![]), "it is not even tried");
    words.call_is_on(false);
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles()["is"], "ready");
}

#[test]
fn a_call_that_begins_stops_the_fetching() {
    let b = bench_with(Slow { missing: AtomicU64::new(1), ..Slow::default() });
    let words = b.words();
    let working = words.clone();
    let fetching = spawn(move || working.fetch(&|_| true));
    until("it began", || b.transcriber.done() > 3);
    words.call_is_on(true);
    fetching.join().unwrap();
    assert!(b.transcriber.done() < 99);
    assert_eq!(words.state_for_huddles()["is"], "missing", "and nothing went wrong");
    words.call_is_on(false);
    words.fetch(&|_| true);
    assert_eq!(words.state_for_huddles()["is"], "ready", "without waiting any longer");
}
