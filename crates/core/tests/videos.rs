//! The one video of each recording, over the in-memory adapters.

use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::Duration;

use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::downloads::MemoryDownloads;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::adapters::driving::videos::{Videos, VideosPorts};
use recorder_core::domain::faces::faces;
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::huddle::{Sighting, Tile, Window};
use recorder_core::domain::language::Language::Portuguese;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{CameraOff, Recording, RecordingState};
use recorder_core::domain::transcript::{Line, Transcript};
use recorder_core::domain::video::Stretch;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::Content;
use serde_json::{json, Value};

/// 2026-12-23, 11:30 of the user's day.
const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;

type Hook = Arc<Mutex<Option<(u32, Box<dyn Fn() + Send>)>>>;

struct Bench {
    videos: Arc<Videos>,
    store: Arc<MemoryRecordingStore>,
    maker: Arc<MemoryVideoMaker>,
    downloads: Arc<MemoryDownloads>,
    told: Arc<Mutex<Vec<Value>>>,
    /// Done once, when so much of the next video is there.
    meanwhile: Hook,
}

fn bench(maker: MemoryVideoMaker) -> Bench {
    let (told, meanwhile, maker) = (Arc::<Mutex<Vec<Value>>>::default(), Hook::default(), Arc::new(maker));
    let (telling, hook) = (told.clone(), meanwhile.clone());
    let (store, downloads) = (Arc::<MemoryRecordingStore>::default(), Arc::<MemoryDownloads>::default());
    let videos = Videos::new(VideosPorts {
        store: store.clone(),
        clock: Arc::new(ManualClock::at(T0)),
        maker: maker.clone(),
        downloads: downloads.clone(),
        tell: Arc::new(move |what: Value| {
            let act = hook.lock().unwrap().take_if(|(share, _)| what["video"]["share"] == *share);
            telling.lock().unwrap().push(what);
            if let Some((_, act)) = act {
                act();
            }
        }),
    });
    Bench { videos: Arc::new(videos), store, maker, downloads, told, meanwhile }
}

/// A call that began so many minutes after the first one, and lasted 15.
fn daily(minutes: i64) -> Recording {
    let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
    let mut call = Recording::begin(code, "Daily".into(), T0 + minutes * MINUTE);
    (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * MINUTE, true);
    call
}

impl Bench {
    fn ended(&self, minutes: i64) -> Recording {
        let call = daily(minutes);
        self.store.create(&call).unwrap();
        self.videos.enlist(&call.id);
        call
    }

    /// A huddle that began so many minutes after the first call.
    fn came_in(&self, minutes: i64) -> Recording {
        let mut huddle = Recording::begin(MeetingCode::huddle(), String::new(), T0 + minutes * MINUTE);
        (huddle.state, huddle.duration, huddle.seekable) = (RecordingState::Finished, 15 * MINUTE, true);
        self.store.create(&huddle).unwrap();
        self.videos.enlist(&huddle.id);
        huddle
    }

    fn turn(&self) -> bool {
        self.videos.turn("Davi", Portuguese, &|_| false)
    }

    fn of(&self, call: &Recording) -> Value {
        self.videos.of(&call.id)
    }

    fn ask(&self, what: &str, call: &Recording) -> Result<Value, String> {
        self.videos.ask(what, &json!({ "id": call.id })).expect("a question it knows")
    }

    fn kept(&self, call: &Recording) -> Recording {
        self.store.load(&call.id).unwrap()
    }

    fn meanwhile(&self, act: impl Fn() + Send + 'static) {
        self.at(50, act);
    }

    fn at(&self, share: u32, act: impl Fn() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some((share, Box::new(act)));
    }
}

#[test]
fn a_call_has_its_video_after_it_ends_and_the_screens_hear_how_it_goes() {
    let b = bench(MemoryVideoMaker::default());
    let off = CameraOff { track: "camera-00".into(), from: 1000, to: 12_000 };
    b.maker.cameras_off.lock().unwrap().push(off.clone());
    let call = b.ended(0);
    assert!(b.turn() && !b.turn());
    let told: Vec<Value> = b.told.lock().unwrap().iter().map(|told| told["video"].clone()).collect();
    let making = |share: u32| json!({ "is": "making", "share": share });
    assert_eq!(told, [json!({ "is": "waiting" }), making(50), making(100), json!({ "is": "ready" })]);
    let made = b.maker.made.lock().unwrap()[&call.id].clone();
    assert_eq!(
        (made.plan.parts, made.plan.frame.height),
        (vec![Stretch { from: 0, to: 15 * MINUTE }], 720),
        "whole, at its best"
    );
    assert_eq!(made.when, "quarta, 23 de dezembro, 11:30", "and not a name that the user can change afterwards");
    assert!(b.store.video(&call.id).is_ok() && !b.kept(&call).video_due);
    assert_eq!(b.kept(&call).cameras_off, [off], "whoever made it has seen every picture");
    // As when the app opens again.
    b.videos.enlist(&call.id);
    assert!(!b.turn());
}

#[test]
fn the_last_call_does_not_wait_for_the_ones_before_and_the_one_that_is_asked_for_goes_first() {
    let b = bench(MemoryVideoMaker::default());
    let calls = [0, 60, 120].map(|minutes| b.ended(minutes));
    assert_eq!(b.ask("make-video", &calls[0]), Ok(json!({ "is": "waiting" })));
    b.turn();
    b.turn();
    assert_eq!(calls.each_ref().map(|call| b.of(call)["is"].clone()), ["ready", "waiting", "ready"]);
    assert!(b.turn() && !b.turn(), "the one that was asked for is not there twice");
}

#[test]
fn a_recording_that_says_nothing_of_a_video_waits_for_the_user() {
    let b = bench(MemoryVideoMaker::default());
    let mut old = b.ended(0);
    b.videos.forget(&old.id);
    old.video_due = false;
    b.store.save(&old).unwrap();
    b.videos.enlist(&old.id);
    assert!(!b.turn());
    assert_eq!(b.of(&old), json!({ "is": "none" }));
    assert!(b.ask("download", &old).is_err());
    b.ask("make-video", &old).unwrap();
    assert!(b.kept(&old).video_due, "it is made even when the app is closed before that");
    assert!(b.turn());
    let told = b.told.lock().unwrap().len();
    assert_eq!(b.ask("make-video", &old), Ok(json!({ "is": "ready" })));
    assert!(!b.turn() && b.told.lock().unwrap().len() == told, "it is not made twice");
}

#[test]
fn a_video_that_is_there_already_is_not_made_again() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    // The app was closed after the video was kept, and before it was noted.
    b.store.save_video(&call.id, Content::Here(b"the video".to_vec())).unwrap();
    assert!(b.turn() && b.maker.made.lock().unwrap().is_empty());
    assert!(!b.kept(&call).video_due);
}

#[test]
fn a_huddle_waits_for_the_calls_until_somebody_asks_for_it() {
    let line = |asks: bool| {
        let b = bench(MemoryVideoMaker::default());
        let calls = [0, 60].map(|minutes| b.ended(minutes));
        let huddle = b.came_in(120);
        if asks {
            b.videos.hurry(&huddle.id);
        }
        b.turn();
        b.videos.hurry(&huddle.id);
        let ready = [&calls[0], &calls[1], &huddle].map(|call| b.of(call)["is"] == "ready");
        assert!(b.turn() && b.turn() && !b.turn(), "each is made once");
        ready
    };
    assert_eq!((line(false), line(true)), ([false, true, false], [false, false, true]));
}

#[test]
fn no_huddle_that_comes_in_later_goes_before_one_that_somebody_asked_for() {
    let b = bench(MemoryVideoMaker::default());
    let asked = b.came_in(0);
    b.videos.hurry(&asked.id);
    let later = b.came_in(60);
    b.turn();
    assert_eq!([&asked, &later].map(|huddle| b.of(huddle)["is"] == "ready"), [true, false]);
}

#[test]
fn the_video_of_a_huddle_waits_for_words_that_are_coming() {
    let b = bench(MemoryVideoMaker::default());
    let (call, huddle) = (b.ended(0), b.came_in(60));
    b.videos.hurry(&huddle.id);
    let turn = |are_coming: bool| b.videos.turn("Davi", Portuguese, &|id| are_coming && *id == huddle.id);
    assert!(turn(true));
    assert_eq!([&call, &huddle].map(|one| b.of(one)["is"].clone()), ["ready", "waiting"]);
    assert!(!turn(true) && turn(false));
    assert_eq!(b.of(&huddle)["is"], "ready");
}

#[test]
fn the_user_is_silent_in_it_while_nobody_heard_them() {
    let b = bench(MemoryVideoMaker::default());
    let (call, huddle) = (b.ended(0), b.came_in(60));
    let unmuted = FeedEvent::Microphone { t: call.started_at + 5 * MINUTE, muted: Some(false) };
    b.store.append_event(&call.id, &unmuted).unwrap();
    for (at, speaks) in [(0, false), (10_500, true), (13_500, false)] {
        let tile = |name: &str, is_user, speaks| Tile { name: name.into(), is_user, speaks };
        let window =
            Some(Window { title: String::new(), tiles: vec![tile("Davi", true, speaks), tile("Ana", false, false)] });
        let seen = Sighting { microphone: true, playing: true, window };
        b.store.append_event(&huddle.id, &FeedEvent::Huddle { t: huddle.started_at + at, seen }).unwrap();
    }
    let own = |start, end| Line { start, end, speaker: "Davi".into(), is_self: true, text: "x".into() };
    let transcript = Transcript { lines: vec![own(10_000, 12_300), own(60_000, 62_000)] };
    b.store.save_transcript(&huddle.id, &transcript).unwrap();
    assert!(b.turn() && b.turn());
    let voice = |id| b.maker.made.lock().unwrap()[id].own_voice.clone();
    assert_eq!(voice(&call.id), [Stretch { from: 5 * MINUTE - 800, to: 15 * MINUTE }]);
    assert_eq!(voice(&huddle.id), [Stretch { from: 9500, to: 12_300 }], "to the end of what was heard");
    let heard = Transcript { lines: vec![own(10_000, 12_300)] };
    let seen = faces(&b.kept(&huddle), &b.store.events(&huddle.id).unwrap(), &heard, "Davi");
    assert_eq!(b.maker.made.lock().unwrap()[&huddle.id].faces, seen, "nor is it shown that they spoke");
}

#[test]
fn its_files_are_rewritten_first() {
    let b = bench(MemoryVideoMaker::default());
    let mut call = b.ended(0);
    call.seekable = false;
    b.store.save(&call).unwrap();
    assert!(!b.turn());
    assert_eq!(b.of(&call), json!({ "is": "waiting" }));
    call.seekable = true;
    b.store.save(&call).unwrap();
    assert!(b.turn());
}

#[test]
fn a_name_that_is_given_meanwhile_stays() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    let (store, id) = (b.store.clone(), call.id.clone());
    b.meanwhile(move || {
        let mut recording = store.load(&id).unwrap();
        recording.title = "Budget".into();
        store.save(&recording).unwrap();
    });
    b.turn();
    assert_eq!((b.kept(&call).title.as_str(), b.kept(&call).video_due), ("Budget", false));
}

#[test]
fn what_is_being_made_of_a_deleted_recording_stops() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    // All of it may be there already, and only its place gone.
    for share in [50, 100] {
        let other = b.ended(60);
        let (store, videos, id) = (b.store.clone(), b.videos.clone(), other.id.clone());
        b.at(share, move || {
            store.delete(&id).unwrap();
            videos.forget(&id);
        });
        b.turn();
        let last = b.told.lock().unwrap().last().cloned().unwrap();
        assert_eq!(
            [&last["id"], &last["video"]["share"]],
            [&json!(other.id), &json!(share)],
            "and nothing more is said of it"
        );
        assert_eq!((b.of(&other), b.maker.made.lock().unwrap().len()), (json!({ "is": "none" }), 0));
    }
    assert!(b.turn() && b.of(&call)["is"] == "ready");
    // One that waits is not begun.
    let call = b.ended(120);
    b.videos.forget(&call.id);
    assert!(!b.turn());
}

#[test]
fn a_call_comes_first_and_the_video_goes_on_after_it() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    assert!(b.videos.call_is_on(true));
    assert!(!b.turn(), "nothing is begun beside a call");
    assert_eq!(b.of(&call), json!({ "is": "after_the_call", "share": 0 }));
    assert_eq!(b.told.lock().unwrap().last().unwrap()["video"], b.of(&call), "and the screens say so");
    assert!(!b.videos.call_is_on(true) && b.videos.call_is_on(false) && !b.videos.call_is_on(false), "it is news once");
    assert_eq!(b.told.lock().unwrap().last().unwrap()["video"], json!({ "is": "waiting" }));

    // Another call begins when half of it is there.
    let videos = b.videos.clone();
    b.meanwhile(move || assert!(videos.call_is_on(true)));
    let videos = b.videos.clone();
    let turn = spawn(move || videos.turn("Davi", Portuguese, &|_| false));
    let held = json!({ "is": "after_the_call", "share": 50 });
    while b.of(&call) != held {
        assert!(!turn.is_finished(), "it does not wait");
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(300));
    assert_eq!((b.of(&call), turn.is_finished()), (held, false));
    b.videos.call_is_on(false);
    assert!(turn.join().unwrap());
    assert_eq!(b.of(&call), json!({ "is": "ready" }));
}

#[test]
fn a_video_that_waits_for_a_call_stops_when_its_recording_is_deleted() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    let videos = b.videos.clone();
    b.meanwhile(move || assert!(videos.call_is_on(true)));
    let videos = b.videos.clone();
    let turn = spawn(move || videos.turn("Davi", Portuguese, &|_| false));
    while b.of(&call)["is"] != "after_the_call" {
        assert!(!turn.is_finished(), "it does not wait");
        sleep(Duration::from_millis(5));
    }
    b.videos.forget(&call.id);
    sleep(Duration::from_millis(500));
    assert!(turn.is_finished(), "and not when the call ends");
    assert_eq!((b.of(&call), b.maker.made.lock().unwrap().len()), (json!({ "is": "none" }), 0));
}

#[test]
fn who_needs_a_video_can_tell_whether_it_is_coming() {
    let b = bench(MemoryVideoMaker::missing());
    let (call, before) = (b.ended(60), daily(0));
    assert!(!b.videos.is_coming(&call.id), "nobody knows when there is a tool");
    b.maker.install();
    assert!(b.videos.is_coming(&call.id) && !b.videos.is_coming(&before.id));
    let (videos, id, coming) = (b.videos.clone(), call.id.clone(), Arc::new(Mutex::new(false)));
    let seen = coming.clone();
    b.meanwhile(move || *seen.lock().unwrap() = videos.is_coming(&id));
    b.turn();
    assert!(*coming.lock().unwrap(), "while it is made");
    assert!(!b.videos.is_coming(&call.id));
}

#[test]
fn a_computer_without_the_tool_says_so_until_there_is_one() {
    let b = bench(MemoryVideoMaker::missing());
    let call = b.ended(0);
    assert!(!b.turn());
    assert_eq!(b.of(&call), json!({ "is": "failed", "why": { "kind": "no_tool" } }));
    b.maker.install();
    assert!(b.turn());
    assert_eq!(b.of(&call), json!({ "is": "ready" }));
}

#[test]
fn one_that_went_wrong_is_the_users_to_ask_for_again() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    b.maker.fail_next(Trouble::Other { said: "no".into() });
    assert!(b.turn());
    let failed = json!({ "is": "failed", "why": { "kind": "other", "said": "no" } });
    assert_eq!((b.of(&call), b.kept(&call).video_due), (failed, false), "not even when the app opens again");
    b.videos.enlist(&call.id);
    assert!(!b.turn());

    // A disk may have room the next day.
    let next = b.ended(60);
    b.maker.fail_next(Trouble::DiskFull);
    assert!(b.turn());
    b.videos.enlist(&next.id);
    assert!(!b.turn(), "but it does not go on trying");
    assert_eq!((b.of(&next)["why"]["kind"].as_str(), b.kept(&next).video_due), (Some("disk_full"), true));

    assert_eq!(b.ask("make-video", &call), Ok(json!({ "is": "waiting" })));
    assert!(b.turn() && b.of(&call)["is"] == "ready");
    b.store.throw_away_video(&call.id);
    assert_eq!(b.of(&call), json!({ "is": "none" }), "what went wrong before is not told of it");
}

#[test]
fn a_copy_goes_to_the_downloads_under_the_meetings_name() {
    let b = bench(MemoryVideoMaker::default());
    let call = b.ended(0);
    b.store.save_video(&call.id, Content::Here(b"the video".to_vec())).unwrap();
    let place = |name: &str| Ok(json!({ "path": format!("/downloads/{name}") }));
    assert_eq!(b.ask("download", &call), place("daily-2026-12-23.mp4"));
    assert_eq!(b.ask("download", &call), place("daily-2026-12-23 (2).mp4"));
    assert_eq!(b.downloads.0.lock().unwrap()["daily-2026-12-23.mp4"], b"the video");
}

#[test]
fn a_call_that_is_still_going_on_has_no_video() {
    let b = bench(MemoryVideoMaker::default());
    let open = Recording::begin(MeetingCode::parse("bbb-bbbb-bbb").unwrap(), "Now".into(), T0);
    b.store.create(&open).unwrap();
    b.videos.enlist(&open.id);
    assert_eq!(b.of(&open), json!({ "is": "none" }), "nor does it wait for one");
    assert!(b.ask("make-video", &open).is_err() && !b.turn());
    assert!(b.videos.ask("make-video", &json!({ "id": "../x" })).unwrap().is_err());
    assert!(b.videos.ask("hold", &Value::Null).is_none());
}
