//! A call from the first sight of it to the recording in the library, over the in-memory adapters.

use std::sync::Arc;

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::meeting_feed::MemoryFeed;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::application::live::{LivePorts, LiveRecorder, Notice};
use recorder_core::application::{library, recover};
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::domain::settings::{Scribe, Settings};
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::Content;

const T0: i64 = 1_798_036_200_000;
const CALL: &str = "aaa-aaaa-aaa";

struct Bench {
    recorder: LiveRecorder,
    store: Arc<MemoryRecordingStore>,
    catalog: Arc<MemoryCatalog>,
    feed: Arc<MemoryFeed>,
    clock: Arc<ManualClock>,
}

fn bench(settings: Settings) -> Bench {
    bench_over(MemoryRecordingStore::default(), settings)
}

fn bench_over(store: MemoryRecordingStore, settings: Settings) -> Bench {
    let store = Arc::new(store);
    let catalog = Arc::new(MemoryCatalog::default());
    let feed = Arc::new(MemoryFeed::default());
    let clock = Arc::new(ManualClock::at(T0));
    let ports = LivePorts { store: store.clone(), catalog: catalog.clone(), feed: feed.clone(), clock: clock.clone() };
    Bench { recorder: LiveRecorder::new(ports, settings), store, catalog, feed, clock }
}

impl Bench {
    fn say(&mut self, at: i64, json: &str) -> Vec<Notice> {
        self.clock.set(T0 + at);
        let event: FeedEvent = serde_json::from_str(&json.replacen('{', &format!("{{\"t\":{},", T0 + at), 1)).unwrap();
        self.recorder.event(event)
    }

    fn presence(&mut self, at: i64, code: &str, in_call: bool) -> Vec<Notice> {
        self.say(at, &format!(r#"{{"kind":"presence","code":"{code}","title":"Meet - Planning","in_call":{in_call}}}"#))
    }

    fn track(&mut self, at: i64, name: &str) -> Vec<Notice> {
        let media = if name.starts_with("sound") { "sound" } else { "camera" };
        self.say(at, &format!(r#"{{"kind":"track_started","track":"{name}","media":"{media}","mime":"video/mp4"}}"#))
    }

    fn piece(&mut self, at: i64, name: &str, seq: u64, bytes: &[u8]) -> Vec<Notice> {
        self.clock.set(T0 + at);
        self.recorder.piece(name, seq, bytes)
    }

    fn tick(&mut self, at: i64) -> Vec<Notice> {
        self.clock.set(T0 + at);
        self.recorder.tick()
    }

    fn only(&self) -> RecordingId {
        let ids = self.store.ids().unwrap();
        assert_eq!(ids.len(), 1, "{ids:?}");
        ids[0].clone()
    }
}

#[test]
fn a_call_becomes_a_recording_in_the_library() {
    let mut b = bench(Settings { own_name: "Davi".into(), ..Settings::default() });
    assert!(b.presence(0, CALL, false).is_empty(), "the lobby");
    assert!(matches!(&b.presence(1000, CALL, true)[..], [Notice::Recording { title, .. }] if title == "Planning"));
    assert_eq!(b.feed.asked(), ["caption_language pt-BR", "begin"], "in time for the first word");
    b.track(1200, "sound");
    b.track(1300, "camera-00");
    b.say(1400, r#"{"kind":"tile","participant":"p1","name":"Ana","track":"camera-00"}"#);
    b.piece(2200, "sound", 0, b"snd");
    b.piece(2300, "camera-00", 0, b"cam");
    b.say(3000, r#"{"kind":"captions","rows":[{"row":1,"speaker":"You","text":"Bom dia"}]}"#);
    b.presence(60_000, CALL, false);
    b.piece(78_000, "sound", 1, b"snd");
    b.piece(78_000, "camera-00", 1, b"cam");
    assert!(b.tick(79_000).is_empty());
    assert!(matches!(&b.tick(80_000)[..], [Notice::Saving { .. }]));
    assert_eq!(b.feed.asked(), ["end"]);
    b.piece(80_100, "sound", 2, b"end");
    assert!(b.say(80_200, r#"{"kind":"track_ended","track":"sound"}"#).is_empty());
    assert!(matches!(&b.say(80_300, r#"{"kind":"track_ended","track":"camera-00"}"#)[..], [Notice::Saved { .. }]));

    let id = b.only();
    let opened = library::open(b.store.as_ref(), &id).unwrap();
    assert_eq!(opened.recording.state, RecordingState::Finished);
    assert_eq!(opened.recording.duration, 59_000, "until the user left, not until it was confirmed");
    assert_eq!(opened.recording.tracks.iter().map(|t| (t.offset, t.bytes)).collect::<Vec<_>>(), [(200, 9), (300, 6)]);
    assert_eq!(opened.recording.tiles[0].name, "Ana");
    assert_eq!(opened.transcript.lines[0].speaker, "Davi");
    assert_eq!(b.catalog.list().unwrap()[0].id, id);
}

#[test]
fn a_picture_is_kept_beside_the_call_and_out_of_its_log() {
    const JPEG: &[u8] = b"\xff\xd8\xff picture";
    let mut b = bench(Settings::default());
    b.recorder.portrait("Ana", JPEG);
    b.presence(0, CALL, true);
    b.recorder.portrait("Ana", JPEG);
    b.recorder.portrait("Ana", b"\xff\xd8\xff another");
    b.recorder.portrait("Bia", b"<svg/>");
    let id = b.only();
    let kept = b.store.load(&id).unwrap().portraits;
    assert_eq!(kept.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Ana"], "safe before the call is over");
    assert_eq!(b.store.portrait(&id, &kept[0]).unwrap(), Content::Here(JPEG.into()), "the first of each");
    assert_eq!(b.store.events(&id).unwrap(), []);
    b.track(1000, "sound");
    b.piece(2000, "sound", 0, b"snd");
    b.recorder.page_lost();
    assert_eq!(b.store.load(&id).unwrap().portraits, kept);
}

#[test]
fn a_picture_that_finds_no_room_does_not_end_the_recording() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.store.set_room(0);
    b.recorder.portrait("Ana", b"\xff\xd8\xff");
    b.store.set_room(1000);
    assert!(b.recorder.current().is_some());
    assert!(b.track(1000, "sound").is_empty());
    assert_eq!(b.store.load(&b.only()).unwrap().portraits, [], "and nothing points to it");
}

#[test]
fn a_guest_who_goes_by_you_does_not_speak_for_the_user() {
    let mut b = bench(Settings { own_name: "Davi".into(), ..Settings::default() });
    b.presence(0, CALL, true);
    b.track(200, "camera-00");
    b.say(300, r#"{"kind":"tile","participant":"p2","name":"You","track":"camera-00"}"#);
    b.piece(1000, "camera-00", 0, b"cam");
    b.say(3000, r#"{"kind":"captions","rows":[{"row":1,"speaker":"You","text":"Hello"}]}"#);
    b.recorder.page_lost();
    let said = library::open(b.store.as_ref(), &b.only()).unwrap().transcript.lines.remove(0);
    assert_eq!((said.speaker.as_str(), said.is_self), ("You", false), "and does not open their microphone");
}

#[test]
fn the_captions_follow_the_language_chosen_in_the_middle_of_a_call() {
    let spanish = Settings { caption_language: "es-ES".into(), ..Settings::default() };
    let mut b = bench(Settings::default());
    b.recorder.set_settings(spanish.clone());
    b.recorder.set_settings(Settings::default());
    assert!(b.feed.asked().is_empty(), "nothing to say outside a call");
    b.presence(0, CALL, true);
    b.feed.asked();
    b.recorder.set_settings(Settings { own_name: "Ana".into(), ..Settings::default() });
    assert!(b.feed.asked().is_empty(), "another setting is not another language");
    b.recorder.set_settings(spanish);
    assert_eq!(b.feed.asked(), ["caption_language es-ES"]);
    assert!(b.say(9000, r#"{"kind":"caption_language","language":"es-ES","set":true}"#).is_empty());
    let refused = b.say(9100, r#"{"kind":"caption_language","language":"es-ES","set":false}"#);
    assert_eq!(refused, [Notice::OtherLanguage]);
}

#[test]
fn a_call_waits_for_the_words_of_its_sound_unless_the_user_wants_its_captions() {
    let wants = |transcription| Settings { transcription, ..Settings::default() };
    let waits = |at_first, later| {
        let mut b = bench(wants(at_first));
        b.presence(0, CALL, true);
        b.track(10, "sound");
        b.piece(1000, "sound", 0, b"aa");
        let id = b.only();
        let from_the_first = b.store.load(&id).unwrap().words_due;
        b.recorder.set_settings(wants(later));
        b.recorder.page_lost();
        (from_the_first, b.store.load(&id).unwrap().words_due)
    };
    assert_eq!(waits(Scribe::Apple, Scribe::Apple), (true, true), "a crash can come before the end");
    assert_eq!(waits(Scribe::Parakeet, Scribe::Parakeet), (true, true));
    assert_eq!(waits(Scribe::Captions, Scribe::Captions), (false, false));
    assert_eq!(waits(Scribe::Captions, Scribe::Apple), (false, true), "what they want when it ends counts");
    assert_eq!(waits(Scribe::Apple, Scribe::Captions), (true, false));
}

#[test]
fn a_piece_given_twice_is_written_once_and_a_lost_one_is_told() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    for (seq, bytes) in [(0, b"aa"), (0, b"aa"), (1, b"bb"), (3, b"dd"), (2, b"cc")] {
        b.piece(1000, "sound", seq, bytes);
    }
    b.piece(1000, "camera-07", 0, b"never announced");
    b.recorder.page_lost();
    let recording = b.store.load(&b.only()).unwrap();
    assert_eq!(recording.tracks[0].bytes, 6);
    assert_eq!(recording.problems, ["sound lost pieces 2 to 2."]);
}

#[test]
fn the_user_who_stops_is_obeyed_until_the_next_call() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.recorder.stop();
    b.say(100, r#"{"kind":"track_ended","track":"sound"}"#);
    assert!(b.recorder.current().is_none());
    assert!(b.presence(2000, CALL, true).is_empty());
    b.recorder.page_lost();
    assert!(b.presence(5000, CALL, true).is_empty(), "a reload does not undo it");
    assert!(matches!(&b.presence(9000, "bbb-bbbb-bbb", true)[..], [Notice::Recording { .. }]));
}

#[test]
fn whoever_comes_back_to_a_call_that_they_hung_up_has_it_recorded_again() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.piece(1000, "sound", 0, b"aa");
    b.recorder.stop();
    b.clock.set(T0 + 3000);
    assert!(matches!(&b.recorder.hung_up()[..], [Notice::Saved { .. }]), "with what its page gave by then");
    assert!(!b.recorder.in_call());
    assert!(b.recorder.hung_up().is_empty());
    assert!(matches!(&b.presence(6000, CALL, true)[..], [Notice::Recording { .. }]));
}

#[test]
fn a_reload_gives_a_second_recording_of_the_same_call() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.piece(1000, "sound", 0, b"aa");
    b.clock.set(T0 + 3000);
    assert!(b.recorder.page_lost().iter().any(|n| matches!(n, Notice::Saved { .. })));
    assert!(matches!(&b.presence(6000, CALL, true)[..], [Notice::Recording { .. }]));
    assert_eq!(b.store.ids().unwrap().len(), 2);
    assert_eq!(b.catalog.list().unwrap().len(), 1);
}

#[test]
fn one_call_right_after_another_gives_two_recordings() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.piece(1000, "sound", 0, b"aa");
    let notices = b.presence(30_000, "bbb-bbbb-bbb", true);
    assert!(
        matches!(&notices[..], [Notice::Saving { .. }, Notice::Saved { .. }, Notice::Recording { .. }]),
        "{notices:?}"
    );
    let again = ["caption_language pt-BR", "begin", "end", "caption_language pt-BR", "begin"];
    assert_eq!(b.feed.asked(), again);
    assert_eq!(b.catalog.list().unwrap()[0].duration, 30_000);
}

#[test]
fn with_automatic_recording_off_only_the_button_records() {
    let mut b = bench(Settings { record_automatically: false, ..Settings::default() });
    assert_eq!(b.recorder.start(), [Notice::NoCall]);
    assert!(b.presence(0, CALL, true).is_empty());
    b.clock.set(T0 + 5000);
    assert!(matches!(&b.recorder.start()[..], [Notice::Recording { since, .. }] if *since == T0 + 5000));
    assert!(b.recorder.start().is_empty(), "one recording at a time");
}

#[test]
fn a_silent_track_is_checked_once() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(0, "camera-00");
    b.piece(1000, "camera-00", 0, b"aa");
    b.feed.asked();
    b.tick(10_999);
    assert!(b.feed.asked().is_empty());
    b.tick(11_000);
    b.tick(12_000);
    assert_eq!(b.feed.asked(), ["check camera-00"]);
}

#[test]
fn a_page_that_never_says_goodbye_does_not_keep_the_recording_open() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.piece(1000, "sound", 0, b"aa");
    b.recorder.stop();
    assert!(b.tick(8999).is_empty());
    assert!(matches!(&b.tick(9000)[..], [Notice::Saved { .. }]));
}

#[test]
fn a_full_disk_stops_the_recording_and_keeps_what_was_written() {
    let mut b = bench_over(MemoryRecordingStore::with_room_for(3), Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.piece(1000, "sound", 0, b"aa");
    let notices = b.piece(2000, "sound", 1, b"bb");
    assert_eq!(notices[0], Notice::Failed { id: Some(b.only()), what: "the disk is full".into() });
    assert!(matches!(notices.last(), Some(Notice::Saved { .. })));
    assert!(b.presence(4000, CALL, true).is_empty(), "it does not try again by itself");
    let recording = b.store.load(&b.only()).unwrap();
    assert_eq!(recording.tracks[0].bytes, 2);
    assert_eq!(recording.problems, ["Recording stopped: the disk is full."]);
}

#[test]
fn a_call_that_found_no_room_to_end_is_saved_when_there_is_some() {
    // Some time after it was tried last, or when the clock was set back.
    for again in [23_000, -3_600_000] {
        let mut b = bench(Settings::default());
        b.presence(0, CALL, true);
        b.track(10, "sound");
        b.piece(1000, "sound", 0, b"aa");
        b.store.set_room(0);
        let id = b.only();
        let full = Notice::Failed { id: Some(id.clone()), what: "the disk is full".into() };
        assert_eq!(b.piece(2000, "sound", 1, b"bb"), [full.clone(), Notice::Saving { id: id.clone() }, full]);
        assert!(b.catalog.list().unwrap().is_empty());
        assert_eq!(b.tick(3000), [], "the disk is still full");
        b.store.set_room(1000);
        assert_eq!(b.tick(4000), [], "it was just tried");
        assert_eq!(b.tick(again), [Notice::Saved { id: id.clone() }]);
        assert_eq!(b.tick(60_000), []);
        let recording = b.store.load(&id).unwrap();
        assert_eq!((recording.state, recording.duration), (RecordingState::Finished, 2000));
        assert_eq!(recording.problems, ["Recording stopped: the disk is full."]);
        assert_eq!(b.catalog.list().unwrap().len(), 1);
    }
}

#[test]
fn a_page_tells_of_nothing_but_its_own_call() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.say(10, r#"{"kind":"huddle","seen":{"microphone":true,"playing":true,"window":null}}"#);
    b.say(20, r#"{"kind":"speech","speech":{"others":[{"start":0,"end":1,"text":"Oi"}],"user":[]}}"#);
    b.say(30, r#"{"kind":"captions_state","on":true}"#);
    let events = b.store.events(&b.only()).unwrap();
    assert!(matches!(events[..], [FeedEvent::CaptionsState { .. }]), "{events:?}");
}

#[test]
fn the_agenda_names_the_call_before_the_page_does() {
    let mut b = bench(Settings::default());
    b.recorder.set_agenda(vec![ScheduledMeeting {
        title: "Weekly".into(),
        start: T0,
        end: T0 + 1,
        code: MeetingCode::parse(CALL),
        people: vec![],
        card: None,
    }]);
    assert!(matches!(&b.presence(0, CALL, true)[..], [Notice::Recording { title, .. }] if title == "Weekly"));
}

#[test]
fn the_accounts_name_is_learned_once_and_never_over_the_users() {
    let mut b = bench(Settings::default());
    let name = r#"{"kind":"account","name":"Ana Souza"}"#;
    assert_eq!(b.say(0, name), [Notice::AccountName { name: "Ana Souza".into() }]);
    assert!(b.say(1, r#"{"kind":"account","name":"Other"}"#).is_empty());
}

#[test]
fn a_call_without_captions_cut_by_a_crash_is_as_long_as_its_sound() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    b.say(20, r#"{"kind":"captions_state","on":false}"#);
    b.piece(1000, "sound", 0, b"\0\0\0\x0cmoovabcd\0\0\0\x0cmdatabcd");
    b.piece(900_000, "sound", 1, b"\0\0\0\x0cmdatabcd");
    recover::recover_interrupted(b.store.as_ref(), b.catalog.as_ref(), "Davi").unwrap();
    assert_eq!(b.store.load(&b.only()).unwrap().duration, 900_000);
}

#[test]
fn the_call_that_is_on_says_when_the_user_left_it() {
    let mut b = bench(Settings::default());
    assert!(b.recorder.current_call().is_none());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    let left = |b: &Bench| b.recorder.current_call().map(|(_, code, left)| (code.as_str().to_string(), left));
    assert_eq!(left(&b), Some((CALL.into(), None)));
    b.presence(5000, CALL, false);
    assert_eq!(left(&b), Some((CALL.into(), Some(T0 + 5000))), "before it is sure");
    b.presence(6000, CALL, true);
    assert_eq!(left(&b), Some((CALL.into(), None)), "and they may come back");
    b.presence(9000, CALL, false);
    b.tick(29_000);
    assert_eq!(left(&b), Some((CALL.into(), Some(T0 + 9000))), "while the last pieces are written");
}

#[test]
fn a_crash_leaves_a_recording_that_is_finished_later() {
    let mut b = bench(Settings::default());
    b.presence(0, CALL, true);
    b.track(10, "sound");
    let whole = b"\0\0\0\x0cmoovabcd\0\0\0\x0cmdatabcd";
    b.piece(1000, "sound", 0, whole);
    b.piece(2000, "sound", 1, b"\0\0\0\x30moof");
    b.say(9000, r#"{"kind":"captions","rows":[{"row":1,"speaker":"Ana","text":"Oi"}]}"#);
    let id = b.only();
    assert_eq!(
        recover::recover_interrupted(b.store.as_ref(), b.catalog.as_ref(), "Davi").unwrap(),
        std::slice::from_ref(&id)
    );
    let opened = library::open(b.store.as_ref(), &id).unwrap();
    assert_eq!(opened.recording.tracks[0].bytes, whole.len() as u64);
    assert_eq!(opened.recording.duration, 9000);
    assert_eq!(opened.transcript.lines[0].text, "Oi");
    assert!(recover::recover_interrupted(b.store.as_ref(), b.catalog.as_ref(), "Davi").unwrap().is_empty());
    b.catalog.clear().unwrap();
    recover::rebuild_catalog(b.store.as_ref(), b.catalog.as_ref()).unwrap();
    assert_eq!(b.catalog.search("oi").unwrap().len(), 1);
}

#[test]
fn a_recording_that_cannot_be_mended_does_not_keep_the_others_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    let [broken, whole] =
        [T0, T0 + 60_000].map(|at| Recording::begin(MeetingCode::parse(CALL).unwrap(), String::new(), at));
    for recording in [&broken, &whole] {
        store.create(recording).unwrap();
    }
    // Something stands where the log of its call should be, and cannot be read.
    std::fs::create_dir(store.folder(&broken.id).join("events.jsonl")).unwrap();
    assert_eq!(recover::recover_interrupted(&store, &MemoryCatalog::default(), "Davi"), Ok(vec![whole.id]));
    assert_eq!(store.load(&broken.id).unwrap().state, RecordingState::Open, "it is tried again the next time");
}
