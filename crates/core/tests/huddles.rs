//! A huddle that another program recorded, on its way to being a recording here, over the in-memory adapters.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::huddle_log::MemoryHuddleLog;
use recorder_core::adapters::driven::huddle_recorder::memory::MemoryHuddles;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driving::huddles::{Huddles, HuddlesPorts};
use recorder_core::application::huddles::{bring_in, waiting, HuddlePorts};
use recorder_core::application::library;
use recorder_core::domain::huddle::{Huddle, HuddleKey, Said, Voice};
use recorder_core::domain::language::Language::{English, Portuguese};
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::transcript::Transcript;
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::huddle_log::HuddleLog;
use recorder_core::ports::driven::huddle_recorder::{HuddleRecorder, Readiness, SoundError};
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::StorageError;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;

fn huddle(started_at: i64) -> Huddle {
    let ana = Said { start: 500, end: 2000, by: Voice::Other(Some("Ana".into())), text: "Bom dia.".into() };
    Huddle { started_at, length: 10 * MINUTE, said: vec![ana], ..Huddle::default() }
}

#[derive(Default)]
struct Bench {
    recorder: Arc<MemoryHuddles>,
    log: Arc<MemoryHuddleLog>,
    store: Arc<MemoryRecordingStore>,
    catalog: Arc<MemoryCatalog>,
    clock: Arc<ManualClock>,
    told: Arc<Mutex<Vec<Value>>>,
}

impl Bench {
    fn ports(&self) -> HuddlePorts<'_> {
        HuddlePorts {
            recorder: self.recorder.as_ref(),
            log: self.log.as_ref(),
            store: self.store.as_ref(),
            catalog: self.catalog.as_ref(),
        }
    }

    fn bring(&self, key: &str) -> Result<RecordingId, SoundError> {
        bring_in(&self.ports(), &HuddleKey(key.into()), "Davi", Portuguese, &|| true)
    }

    fn waiting(&self) -> Vec<String> {
        waiting(&self.ports()).unwrap().into_iter().map(|key| key.0).collect()
    }

    /// The part of the desk, which hears them from this recorder.
    fn huddles(&self, recorder: Arc<dyn HuddleRecorder>) -> Huddles {
        let told = self.told.clone();
        Huddles::new(HuddlesPorts {
            recorder,
            log: self.log.clone(),
            store: self.store.clone(),
            catalog: self.catalog.clone(),
            clock: self.clock.clone(),
            tell: Arc::new(move |what| told.lock().unwrap().push(what)),
        })
    }
}

#[test]
fn it_is_a_recording_like_any_other() {
    let b = Bench::default();
    b.recorder.finish("1", huddle(T0));
    let id = b.bring("1").unwrap();
    let recording = b.store.load(&id).unwrap();
    assert_eq!((recording.state, recording.seekable, recording.video_due), (RecordingState::Finished, true, true));
    assert_eq!((recording.tracks[0].name.as_str(), recording.tracks[0].end), ("sound", 10 * MINUTE));
    assert_eq!(b.store.media(&id, "sound.mp4"), b"the sound of 1");
    assert_eq!(recording.tracks[0].bytes, 14);
    let listed = &b.catalog.list().unwrap()[0];
    assert_eq!((&listed.id, listed.people.as_slice()), (&id, &["Ana".to_string()][..]));
    assert_eq!(b.catalog.search("bom dia").unwrap()[0].id, id);
    let text = library::export_text(b.store.as_ref(), &id).unwrap();
    assert!(text.starts_with("# Slack huddle\n") && text.contains("Ana") && text.contains("Bom dia."), "{text}");
}

#[test]
fn what_is_copied_has_only_what_the_others_heard() {
    let b = Bench::default();
    let own = |start: i64, text: &str| Said { start, end: start + 2000, by: Voice::User, text: text.into() };
    let mut muted_once = huddle(T0);
    muted_once.said.extend([own(10_000, "Subi ontem."), own(60_000, "Que sono.")]);
    muted_once.user_shown = vec![10_500, 11_000, 11_500, 12_000];
    b.recorder.finish("1", muted_once);
    let id = b.bring("1").unwrap();
    let copied = library::export_text(b.store.as_ref(), &id).unwrap();
    assert!(copied.contains("Subi ontem.") && !copied.contains("Que sono."), "{copied}");
    assert_eq!(library::open(b.store.as_ref(), &id).unwrap().transcript.lines.len(), 3, "the recording has it all");
}

#[test]
fn a_huddle_without_a_word_does_not_speak_of_captions() {
    let b = Bench::default();
    let own = Said { start: 0, end: 2000, by: Voice::User, text: "Que sono.".into() };
    for (key, started_at, said) in [("1", T0, vec![]), ("2", T0 + 60 * MINUTE, vec![own])] {
        b.recorder.finish(key, Huddle { said, ..huddle(started_at) });
        let copied = library::export_text(b.store.as_ref(), &b.bring(key).unwrap()).unwrap();
        assert!(copied.ends_with("\n\nNothing that was said in this huddle is written down here.\n"), "{copied}");
    }
}

#[test]
fn its_sound_is_kept_whole_when_it_goes_on_after_the_huddle() {
    let b = Bench::default();
    b.recorder.finish("1", Huddle { seen_until: Some(10 * MINUTE - 35_000), ..huddle(T0) });
    let recording = b.store.load(&b.bring("1").unwrap()).unwrap();
    assert_eq!((recording.duration, recording.tracks[0].end), (10 * MINUTE - 34_000, 10 * MINUTE));
}

#[test]
fn each_comes_in_once_the_oldest_first() {
    let b = Bench::default();
    b.recorder.finish("2", huddle(T0 + 60 * MINUTE));
    b.recorder.finish("1", huddle(T0));
    assert_eq!(b.waiting(), ["1", "2"]);
    let id = b.bring("1").unwrap();
    assert_eq!(b.waiting(), ["2"]);
    library::delete(b.store.as_ref(), b.catalog.as_ref(), &id).unwrap();
    assert_eq!(b.waiting(), ["2"], "one that the user deleted does not come back");
}

#[test]
fn one_that_is_here_and_was_not_noted_is_not_made_again() {
    let b = Bench::default();
    b.recorder.finish("1", huddle(T0));
    let id = b.bring("1").unwrap();
    library::rename(b.store.as_ref(), b.catalog.as_ref(), &id, "Deploy").unwrap();
    b.log.save(&Default::default()).unwrap();
    b.recorder.fail_next(Trouble::NoTool);
    assert_eq!(b.bring("1"), Ok(id.clone()), "its sound is not asked for");
    assert_eq!((b.store.load(&id).unwrap().title.as_str(), b.waiting().len()), ("Deploy", 0));
}

#[test]
fn one_that_fails_leaves_nothing_and_can_come_later() {
    let b = Bench::default();
    b.recorder.finish("1", huddle(T0));
    b.recorder.fail_next(Trouble::NoTool);
    assert_eq!(b.bring("1"), Err(SoundError::Failed(Trouble::NoTool)));
    assert_eq!((b.store.ids().unwrap(), b.waiting()), (vec![], vec!["1".to_string()]));

    let full = Bench { store: Arc::new(MemoryRecordingStore::with_room_for(5)), ..Bench::default() };
    full.recorder.finish("1", huddle(T0));
    assert!(matches!(full.bring("1"), Err(SoundError::Failed(_))));
    assert_eq!(full.store.ids().unwrap(), [], "nothing half made");
    assert_eq!((full.catalog.list().unwrap(), full.waiting().len()), (vec![], 1));
    b.bring("1").unwrap();
}

#[test]
fn a_call_that_was_recorded_meanwhile_is_told() {
    let told = |code: MeetingCode, from: i64, minutes: i64| {
        let b = Bench::default();
        let mut other = Recording::begin(code, String::new(), T0 + from * MINUTE);
        other.duration = minutes * MINUTE;
        b.catalog.index(&other, &Transcript::default()).unwrap();
        b.recorder.finish("1", huddle(T0));
        b.store.load(&b.bring("1").unwrap()).unwrap().problems.join(" ")
    };
    let meet = || MeetingCode::parse("aaa-aaaa-aaa").unwrap();
    for (from, minutes) in [(-5, 6), (3, 2), (9, 30), (-5, 60)] {
        let said = "Another call was recorded at the same time, and can be in this sound.";
        assert_eq!(told(meet(), from, minutes), said, "{from} {minutes}");
    }
    assert_eq!([told(meet(), -5, 5), told(meet(), 10, 5)], ["", ""], "one after the other");
    assert_eq!(told(MeetingCode::huddle(), 1, 5), "", "two huddles have the same ears");
}

/// Works at a sound until it is stopped, the first time.
struct Slow {
    huddles: Arc<MemoryHuddles>,
    began: AtomicBool,
}

impl HuddleRecorder for Slow {
    fn readiness(&self) -> Readiness {
        self.huddles.readiness()
    }

    fn finished(&self) -> Result<Vec<HuddleKey>, StorageError> {
        self.huddles.finished()
    }

    fn read(&self, key: &HuddleKey) -> Result<Huddle, StorageError> {
        self.huddles.read(key)
    }

    fn sound(&self, key: &HuddleKey, go_on: &dyn Fn() -> bool) -> Result<Vec<u8>, SoundError> {
        if !self.began.swap(true, Ordering::Relaxed) {
            while go_on() {
                sleep(Duration::from_millis(1));
            }
            return Err(SoundError::Stopped);
        }
        self.huddles.sound(key, go_on)
    }
}

#[test]
fn a_call_has_the_computer_to_itself() {
    let b = Bench::default();
    b.recorder.finish("1", huddle(T0));
    let slow = Arc::new(Slow { huddles: b.recorder.clone(), began: AtomicBool::new(false) });
    let huddles = Arc::new(b.huddles(slow.clone()));
    huddles.call_is_on(true);
    assert_eq!(huddles.turn("Davi", English), None);
    assert!(!slow.began.load(Ordering::Relaxed), "nothing begins during a call");

    huddles.call_is_on(false);
    let working = huddles.clone();
    let turn = spawn(move || working.turn("Davi", English));
    let start = Instant::now();
    while !slow.began.load(Ordering::Relaxed) {
        assert!(start.elapsed() < Duration::from_secs(5));
        sleep(Duration::from_millis(1));
    }
    huddles.call_is_on(true);
    assert_eq!(turn.join().unwrap(), None, "a call that begins stops it");
    assert_eq!((b.store.ids().unwrap(), huddles.state()["failed"].clone()), (vec![], json!(0)));

    huddles.call_is_on(false);
    assert!(huddles.turn("Davi", English).is_some(), "and it comes in after the call");
    assert_eq!(huddles.turn("Davi", English), None);
}

#[test]
fn one_that_fails_waits_for_the_user_and_keeps_no_other_out() {
    let b = Bench::default();
    b.recorder.set(Readiness { there: true, open: true, records: true, ends: true, ..Readiness::default() });
    b.recorder.finish("1", huddle(T0));
    b.recorder.finish("2", huddle(T0 + 60 * MINUTE));
    let huddles = b.huddles(b.recorder.clone());
    b.recorder.fail_next(Trouble::NoTool);
    let second = huddles.turn("Davi", English).unwrap();
    assert_eq!(b.store.load(&second).unwrap().started_at, T0 + 60 * MINUTE);
    assert_eq!(huddles.turn("Davi", English), None, "it is not tried again and again");
    let state = huddles.state();
    let expected = json!({
        "there": true, "open": true, "records": true, "ends": true, "stuck": 0,
        "failed": 1, "why": { "kind": "no_tool" },
    });
    assert_eq!(state, expected);
    assert_eq!(*b.told.lock().unwrap(), [json!({ "kind": "huddles" })], "the screens hear of it once");

    huddles.try_again();
    b.recorder.fail_next(Trouble::NoTool);
    assert_eq!(huddles.turn("Davi", English), None);
    assert_eq!((huddles.state(), b.told.lock().unwrap().len()), (expected, 2), "and once more when it was asked for");

    huddles.try_again();
    assert!(huddles.turn("Davi", English).is_some());
    assert_eq!((huddles.state()["failed"].clone(), huddles.state()["why"].clone()), (json!(0), Value::Null));
    assert_eq!(b.told.lock().unwrap().len(), 3);
}

/// hex has it for days after that.
#[test]
fn one_that_was_left_in_the_middle_is_told_until_it_is_here() {
    let b = Bench::default();
    b.recorder.set(Readiness { stuck: 2, left: vec![HuddleKey("1".into())], ..Readiness::default() });
    let huddles = b.huddles(b.recorder.clone());
    let out = || (huddles.state()["stuck"].clone(), huddles.state()["failed"].clone());
    assert_eq!(out(), (json!(3), json!(0)), "nobody knows yet whether its recorder takes it up again");
    assert_eq!(huddles.state()["left"], Value::Null, "the screens have no use for its name");
    b.recorder.finish("1", huddle(T0));
    b.recorder.fail_next(Trouble::NoTool);
    assert_eq!(huddles.turn("Davi", English), None);
    assert_eq!(out(), (json!(2), json!(1)), "one that failed is not told twice");
    huddles.try_again();
    assert!(huddles.turn("Davi", English).is_some());
    assert_eq!(out(), (json!(2), json!(0)));
}

#[test]
fn one_that_its_recorder_threw_away_is_not_waited_for() {
    let b = Bench::default();
    b.recorder.finish("1", huddle(T0));
    b.recorder.fail_next(Trouble::DiskFull);
    let huddles = b.huddles(b.recorder.clone());
    let turn = || {
        assert_eq!(huddles.turn("Davi", English), None);
        (huddles.state()["failed"].clone(), b.told.lock().unwrap().len())
    };
    assert_eq!(turn(), (json!(1), 1));
    b.recorder.is_moving.store(true, Ordering::Relaxed);
    assert_eq!(turn(), (json!(1), 1), "nobody can see what is there");
    b.recorder.is_moving.store(false, Ordering::Relaxed);
    b.recorder.throw_away("1");
    assert_eq!(turn(), (json!(0), 2), "and the screens hear of it");
}

#[test]
fn one_that_was_left_in_the_middle_and_failed_is_not_forgotten_while_its_recorder_is_at_work() {
    let b = Bench::default();
    b.recorder.set(Readiness { left: vec![HuddleKey("1".into())], ..Readiness::default() });
    b.recorder.finish("1", huddle(T0));
    b.recorder.fail_next(Trouble::Other { said: "it is not there".into() });
    let huddles = b.huddles(b.recorder.clone());
    let out = || {
        assert_eq!(huddles.turn("Davi", English), None);
        (huddles.state()["stuck"].clone(), huddles.state()["failed"].clone())
    };
    assert_eq!(out(), (json!(0), json!(1)));
    b.recorder.throw_away("1");
    assert_eq!(out(), (json!(0), json!(1)), "it does not wait now, and is still there");
    b.recorder.set(Readiness::default());
    assert_eq!(out(), (json!(0), json!(0)), "it is gone, or was taken up again");
}

#[test]
fn what_somebody_mends_without_a_word_comes_in_within_the_hour() {
    let other = Trouble::Other { said: "it is not there".into() };
    for (why, comes) in [(Trouble::DiskFull, true), (Trouble::NoTool, true), (other, false)] {
        let b = Bench::default();
        b.recorder.finish("1", huddle(T0));
        let huddles = b.huddles(b.recorder.clone());
        b.recorder.fail_next(why.clone());
        assert_eq!(huddles.turn("Davi", English), None);
        b.clock.set(60 * MINUTE - 1);
        assert_eq!(huddles.turn("Davi", English), None, "{why:?}");
        b.clock.set(60 * MINUTE);
        assert_eq!(huddles.turn("Davi", English).is_some(), comes, "{why:?}");
        assert_eq!(huddles.state()["failed"], usize::from(!comes), "{why:?}");
    }
}
