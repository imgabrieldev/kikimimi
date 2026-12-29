//! A huddle from the first sight of it to one sound in the library, over the in-memory adapters.

use std::sync::{Arc, Mutex, OnceLock};

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::application::huddles::{look, HuddlePorts, HuddleRecorder};
use recorder_core::application::live::Notice;
use recorder_core::application::recover;
use recorder_core::domain::feed::{FeedEvent, TrackMedia};
use recorder_core::domain::huddle::{Caught, Heard, Shown, Side, Sighting, Tile, Window};
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState};
use recorder_core::domain::settings::Settings;
use recorder_core::domain::transcript::{Line, Transcript};
use recorder_core::domain::video::Size;
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::huddle_feed::{Access, HuddleFeed, Need};
use recorder_core::ports::driven::recording_store::RecordingStore;

/// 2026-12-23, 14:30 in UTC.
const T0: i64 = 1_798_036_200_000;
const SECOND: i64 = 1_000;
/// One sample a millisecond, so that a second of one side is 2,000 bytes.
const RATE: u32 = 1_000;

struct Bench {
    recorder: Mutex<HuddleRecorder>,
    slack: Arc<MemoryHuddles>,
    store: Arc<MemoryRecordingStore>,
    catalog: Arc<MemoryCatalog>,
    clock: Arc<ManualClock>,
}

fn bench(own_name: &str) -> Bench {
    bench_over(MemoryRecordingStore::default(), own_name)
}

fn bench_over(store: MemoryRecordingStore, own_name: &str) -> Bench {
    let (slack, store) = (Arc::new(MemoryHuddles::default()), Arc::new(store));
    let (catalog, clock) = (Arc::new(MemoryCatalog::default()), Arc::new(ManualClock::at(T0)));
    let ports =
        HuddlePorts { store: store.clone(), catalog: catalog.clone(), feed: slack.clone(), clock: clock.clone() };
    let settings = Settings { own_name: own_name.into(), ..Settings::default() };
    Bench { recorder: Mutex::new(HuddleRecorder::new(ports, settings)), slack, store, catalog, clock }
}

/// Slack at both sounds, with these people in its window. The user is `Davi`, and who has a `!` is shown as speaking.
fn with(title: &str, people: &[&str]) -> Sighting {
    let tile = |who: &&str| {
        let name = who.trim_end_matches('!');
        Tile { name: name.into(), is_user: name == "Davi", speaks: who.ends_with('!') }
    };
    let window = Some(Window { title: title.into(), tiles: people.iter().map(tile).collect() });
    Sighting { microphone: true, playing: true, window }
}

fn with_ana() -> Sighting {
    with("Huddle: #deploy - Acme - Slack", &["Davi", "Ana!"])
}

/// Slack at both sounds, with its window out of sight.
fn unseen() -> Sighting {
    Sighting { microphone: true, playing: true, window: None }
}

fn nothing() -> Sighting {
    Sighting::default()
}

const SIZE: Size = Size { width: 1920, height: 1080 };

impl Bench {
    /// `count` samples of a side, all of them as loud, from a moment on.
    fn say(&self, side: Side, at: i64, loud: i16, count: usize) {
        self.slack.say(Heard { side, at: T0 + at, rate: RATE, samples: vec![loud; count] });
    }

    /// A film of the huddle's window that began at a moment goes on until another one.
    fn film(&self, film: usize, from: i64, to: i64, bytes: &[u8]) {
        self.slack.film(Shown { film, from: T0 + from, to: T0 + to, size: SIZE, bytes: bytes.into() });
    }

    fn look(&self, at: i64, seen: &Sighting) -> Vec<Notice> {
        self.clock.set(T0 + at);
        self.slack.show(seen.clone());
        look(&self.recorder)
    }

    /// Slack stays like this from one second to another. It is looked at in each of them, and before every look both sides
    /// say something.
    fn stays(&self, from: i64, to: i64, seen: &Sighting) -> Vec<Notice> {
        let a_second = |second: i64| {
            self.say(Side::Others, (second - 1) * SECOND, 5, 1000);
            self.say(Side::User, (second - 1) * SECOND, 7, 1000);
            self.look(second * SECOND, seen)
        };
        (from..to).flat_map(a_second).collect()
    }

    fn only(&self) -> Recording {
        let ids = self.store.ids().unwrap();
        assert_eq!(ids.len(), 1, "{ids:?}");
        self.store.load(&ids[0]).unwrap()
    }

    fn samples(&self, id: &RecordingId, file: &str) -> Vec<i16> {
        self.store.media(id, file).chunks(2).map(|two| i16::from_le_bytes([two[0], two[1]])).collect()
    }
}

/// How often each value stands there in a row.
fn runs(samples: &[i16]) -> Vec<(i16, usize)> {
    samples.chunk_by(|one, other| one == other).map(|run| (run[0], run.len())).collect()
}

#[test]
fn it_is_recorded_from_its_first_second_until_it_was_seen_last() {
    let b = bench("Davi Melo");
    assert_eq!(b.stays(0, 3, &nothing()), []);
    assert!(!b.slack.is_listened_to());
    let began = b.stays(3, 63, &with_ana());
    assert!(
        matches!(&began[..], [Notice::Recording { title, since, .. }] if title == "#deploy" && *since == T0 + 3000)
    );
    assert!(b.slack.is_listened_to());
    let id = b.only().id;
    assert_eq!(b.recorder.lock().unwrap().current(), Some(began[0].clone()));
    assert_eq!(b.stays(63, 80, &nothing()), [Notice::Saved { id: id.clone() }]);
    assert!(!b.slack.is_listened_to());

    let recording = b.only();
    assert_eq!((recording.id.as_str(), recording.state), ("20261223T143003Z-slack-huddle", RecordingState::Finished));
    assert_eq!(recording.duration, 59 * SECOND, "until it was seen, and not until that was sure");
    assert!(recording.words_due && recording.video_due && recording.problems.is_empty(), "{:?}", recording.problems);
    let tracks: Vec<_> = recording.tracks.iter().map(|track| (track.file_name(), track.offset, track.side())).collect();
    assert_eq!(tracks, [("others.pcm".into(), 0, Some(Side::Others)), ("own.pcm".into(), 0, Some(Side::User))]);
    for (track, loud) in recording.tracks.iter().zip([5, 7]) {
        // Both go on until it is sure that it is over, five seconds later.
        assert_eq!(runs(&b.samples(&id, &track.file_name())), [(loud, 64_000)]);
        assert_eq!((track.bytes, track.end), (128_000, 64 * SECOND));
    }
    assert_eq!(b.catalog.list().unwrap()[0].id, id);
}

#[test]
fn the_huddles_window_is_a_track_beside_the_sound_and_another_one_after_it_was_away() {
    let b = bench("Davi Melo");
    b.stays(0, 10, &with_ana());
    // Somebody turns the camera on in the middle.
    b.film(0, 9500, 11_000, &[1, 2]);
    b.stays(10, 13, &with_ana());
    b.film(0, 9500, 13_000, &[3]);
    b.slack.see_window(T0 + 12_000, false);
    b.stays(13, 30, &with_ana());
    b.slack.see_window(T0 + 29_000, true);
    // The next one begins before the last of this one is there.
    b.film(1, 29_000, 30_500, &[4, 5]);
    b.film(0, 9500, 13_500, &[8]);
    b.film(1, 29_000, 31_000, &[6]);
    b.stays(30, 40, &with_ana());
    // The last of it comes when nobody films any more.
    b.film(1, 29_000, 39_500, &[7]);
    b.slack.see_window(T0 + 38_000, false);
    let id = b.only().id;
    b.recorder.lock().unwrap().stop();

    let recording = b.only();
    let films: Vec<_> = recording.tracks.iter().filter(|track| track.media == TrackMedia::Window).collect();
    let told: Vec<_> = films.iter().map(|track| (track.file_name(), track.offset, track.end, track.bytes)).collect();
    assert_eq!(told, [("window.mp4".into(), 9500, 13_500, 4), ("window.2.mp4".into(), 29_000, 39_500, 4)]);
    assert!(films.iter().all(|track| (track.width, track.height) == (1920, 1080) && track.mime == "video/mp4"));
    let gone: Vec<_> = recording.window_gone.iter().map(|gone| (gone.from, gone.to)).collect();
    assert_eq!(gone, [(12_000, 29_000), (38_000, recording.duration)]);
    assert_eq!(b.store.media(&id, "window.mp4"), [1, 2, 3, 8]);
    assert_eq!(b.store.media(&id, "window.2.mp4"), [4, 5, 6, 7]);
    let begun = b.store.events(&id).unwrap().into_iter().filter_map(|event| match event {
        FeedEvent::TrackStarted { t, track, media: TrackMedia::Window, width, .. } => Some((t - T0, track, width)),
        _ => None,
    });
    assert_eq!(begun.collect::<Vec<_>>(), [(9500, "window".into(), 1920), (29_000, "window.2".into(), 1920)]);
    assert_eq!(runs(&b.samples(&id, "others.pcm")), [(5, 39_000)], "and the sound goes on as without it");
}

#[test]
fn what_was_no_huddle_leaves_nothing_and_nobody_hears_of_it() {
    let b = bench("");
    assert_eq!(b.stays(0, 12, &unseen()), [], "somebody watches a video in Slack");
    assert!(b.recorder.lock().unwrap().is_on() && b.slack.is_listened_to());
    assert_eq!((b.store.ids().unwrap().len(), b.recorder.lock().unwrap().current()), (1, None));
    assert_eq!(b.stays(12, 40, &nothing()), []);
    assert!(!b.recorder.lock().unwrap().is_on() && !b.slack.is_listened_to());
    assert_eq!((b.store.ids().unwrap(), b.catalog.list().unwrap()), (vec![], vec![]));
}

#[test]
fn one_that_nobody_can_see_is_told_late_and_has_its_beginning() {
    let b = bench("Davi");
    assert_eq!(b.stays(0, 20, &unseen()), []);
    assert!(matches!(&b.stays(20, 21, &unseen())[..], [Notice::Recording { since, .. }] if *since == T0));
    b.stays(21, 61, &unseen());
    b.stays(61, 80, &nothing());
    let recording = b.only();
    assert_eq!((recording.title.as_str(), recording.duration), ("", 60 * SECOND));
    assert_eq!(recording.problems, ["Slack's window could not be read, so nobody has a name here."]);
    assert_eq!(b.samples(&recording.id, "others.pcm").len(), 75_000);
}

#[test]
fn it_has_the_name_of_whom_it_is_with() {
    let b = bench("Davi");
    // Slack draws the people first, and the title a moment later.
    b.look(0, &with("Slack", &["Davi", "Ana"]));
    let id = b.only().id;
    let named = b.look(1000, &with("Huddle: Ana Lima - Acme - Slack", &["Davi", "Ana"]));
    assert_eq!(named, [Notice::Recording { id, since: T0, title: "Ana Lima".into() }]);
    assert_eq!(b.look(2000, &with("Huddle: #deploy - Acme - Slack", &["Davi", "Ana"])), []);
    assert_eq!(b.only().title, "Ana Lima", "and keeps it");
}

#[test]
fn a_name_that_slack_shows_before_it_is_sure_is_told_with_the_huddle_and_not_before() {
    let b = bench("Davi");
    let title = "Huddle: #deploy - Acme - Slack";
    assert_eq!(b.look(0, &unseen()), []);
    assert_eq!(b.look(1000, &with(title, &["Davi"])), []);
    assert_eq!(b.only().title, "#deploy");
    let told = b.look(2000, &with(title, &["Davi", "Ana"]));
    assert!(matches!(&told[..], [Notice::Recording { title, since, .. }] if title == "#deploy" && *since == T0));
}

#[test]
fn the_user_goes_by_what_slack_calls_them_until_a_name_is_known() {
    let news = |own_name: &str, tile: &str| {
        let b = bench(own_name);
        let seen = |name: &str| {
            let user = Tile { name: name.into(), is_user: true, speaks: false };
            let ana = Tile { name: "Ana".into(), is_user: false, speaks: false };
            Sighting { window: Some(Window { title: String::new(), tiles: vec![user, ana] }), ..unseen() }
        };
        let mut told = b.look(0, &seen(tile));
        told.extend(b.look(1000, &seen(tile)));
        told.retain(|notice| matches!(notice, Notice::AccountName { .. }));
        told
    };
    assert_eq!(news("", "Davi Melo (you)"), [Notice::AccountName { name: "Davi Melo".into() }], "once");
    assert_eq!(news("Davi", "Davi Melo (you)"), []);
    assert_eq!([news("", ""), news("", "You")], [vec![], vec![]], "that is no name");
}

#[test]
fn its_log_has_a_line_for_each_change() {
    let b = bench("Davi");
    let ana_speaks = with_ana();
    let bia_speaks = with("Huddle: #deploy - Acme - Slack", &["Davi", "Ana", "Bia!"]);
    b.stays(0, 5, &ana_speaks);
    b.stays(5, 9, &bia_speaks);
    b.stays(9, 10, &ana_speaks);
    let events = b.store.events(&b.only().id).unwrap();
    let seen: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            FeedEvent::Huddle { t, seen } => Some((t - T0, seen.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(seen, [(0, ana_speaks.clone()), (5000, bia_speaks), (9000, ana_speaks)]);
    let files = events.iter().filter(|event| matches!(event, FeedEvent::TrackStarted { .. })).count();
    assert_eq!((files, events.len()), (2, 5));
}

#[test]
fn what_was_lost_is_there_as_silence_and_after_a_long_time_in_another_file() {
    let b = bench("Davi");
    b.stays(0, 11, &with_ana());
    // Headphones are put on, and for four seconds nothing comes of the microphone. Then for half a minute.
    let without_the_user = |from: i64, to: i64| {
        for second in from..to {
            b.say(Side::Others, (second - 1) * SECOND, 5, 1000);
            b.look(second * SECOND, &with_ana());
        }
    };
    without_the_user(11, 15);
    b.stays(15, 21, &with_ana());
    without_the_user(21, 51);
    b.stays(51, 61, &with_ana());
    b.stays(61, 80, &nothing());

    let recording = b.only();
    let tracks: Vec<_> = recording.tracks.iter().map(|track| (track.name.as_str(), track.offset)).collect();
    assert_eq!(tracks, [("others", 0), ("own", 0), ("own.2", 50 * SECOND)]);
    assert_eq!(runs(&b.samples(&recording.id, "own.pcm")), [(7, 10_000), (0, 4000), (7, 6000)]);
    assert_eq!(recording.tracks[1].end, 20 * SECOND);
    assert_eq!(runs(&b.samples(&recording.id, "own.2.pcm")), [(7, 15_000)]);
    assert_eq!(runs(&b.samples(&recording.id, "others.pcm")), [(5, 65_000)], "the others lose nothing by it");
    assert_eq!(recording.problems, [] as [&str; 0]);
}

#[test]
fn what_comes_twice_is_there_once() {
    let b = bench("Davi");
    b.stays(0, 6, &with_ana());
    // Another device begins with the last half second of what is there already.
    let samples = [vec![5; 500], vec![9; 500]].concat();
    b.slack.say(Heard { side: Side::Others, at: T0 + 4500, rate: RATE, samples });
    b.look(6 * SECOND, &with_ana());
    b.recorder.lock().unwrap().stop();
    assert_eq!(runs(&b.samples(&b.only().id, "others.pcm")), [(5, 5000), (9, 500)]);
}

#[test]
fn a_device_with_another_rate_gets_another_file() {
    let b = bench("Davi");
    b.stays(0, 6, &with_ana());
    let at = T0 + 5 * SECOND;
    b.slack.say(Heard { side: Side::Others, at, rate: 2 * RATE, samples: vec![9; 2000] });
    b.look(6 * SECOND, &with_ana());
    b.recorder.lock().unwrap().stop();
    let recording = b.only();
    let of = |name: &str| recording.tracks.iter().find(|track| track.name == name).unwrap();
    assert_eq!((of("others").rate(), of("others.2").rate()), (Some(RATE), Some(2 * RATE)));
    assert_eq!((of("others.2").offset, of("others.2").end), (5 * SECOND, 6 * SECOND));
    assert_eq!(runs(&b.samples(&recording.id, "others.2.pcm")), [(9, 2000)]);
}

#[test]
fn a_full_disk_ends_it_and_the_rest_of_the_huddle_has_none() {
    // Ten seconds of both sides, and no more than a note.
    let b = bench_over(MemoryRecordingStore::with_room_for(41_000), "Davi");
    let told = b.stays(0, 60, &with_ana());
    let id = b.only().id;
    let ends =
        [Notice::Failed { id: Some(id.clone()), what: "the disk is full".into() }, Notice::Saved { id: id.clone() }];
    assert_eq!(told[1..], ends, "once, though the huddle goes on");
    assert!(!b.slack.is_listened_to());
    let recording = b.only();
    assert_eq!(recording.problems, ["Recording stopped: the disk is full."]);
    assert_eq!(recording.duration, 11 * SECOND);
    assert_eq!(b.samples(&id, "own.pcm").len(), 10_000);
    b.stays(60, 80, &nothing());
    assert!(matches!(b.stays(80, 81, &with_ana())[..], [Notice::Recording { .. }]), "the next one is tried again");
}

#[test]
fn one_that_found_no_room_to_begin_has_none_until_the_user_wants_it() {
    let b = bench_over(MemoryRecordingStore::with_room_for(0), "Davi");
    let told = b.stays(0, 10, &with_ana());
    assert_eq!(told, [Notice::Failed { id: None, what: "the disk is full".into() }], "once");
    b.store.set_room(1_000_000);
    assert_eq!(b.stays(10, 20, &with_ana()), []);
    b.recorder.lock().unwrap().start();
    assert!(matches!(&b.stays(20, 21, &with_ana())[..], [Notice::Recording { since, .. }] if *since == T0 + 20_000));
}

#[test]
fn a_side_that_never_found_room_is_no_part_of_it() {
    // A second of one side, and no more than a note.
    let b = bench_over(MemoryRecordingStore::with_room_for(3_000), "Davi");
    b.stays(0, 10, &with_ana());
    let sides: Vec<_> = b.only().tracks.iter().map(|track| (track.name.clone(), track.bytes)).collect();
    assert_eq!(sides, [("others".to_string(), 2_000)]);
}

#[test]
fn a_huddle_that_found_no_room_to_end_is_saved_when_there_is_some() {
    for wants_more in [true, false] {
        let b = bench("Davi");
        b.stays(0, 31, &with_ana());
        b.store.set_room(0);
        let id = b.only().id;
        let full = Notice::Failed { id: Some(id.clone()), what: "the disk is full".into() };
        assert_eq!(b.stays(31, 40, &with_ana()), [full]);
        assert!(b.catalog.list().unwrap().is_empty());
        let settings = Settings { own_name: "Davi".into(), huddles: wants_more, ..Settings::default() };
        assert_eq!(b.recorder.lock().unwrap().set_settings(settings), []);
        b.store.set_room(1000);
        assert_eq!(b.stays(40, 70, &with_ana()), [Notice::Saved { id: id.clone() }], "though the huddle still goes on");
        let recording = b.only();
        assert_eq!((recording.state, recording.duration), (RecordingState::Finished, 31 * SECOND));
        assert_eq!(recording.problems, ["Recording stopped: the disk is full."]);
        assert_eq!(b.catalog.list().unwrap()[0].id, id);
    }
}

#[test]
fn what_was_made_of_a_huddle_stays_when_it_gets_its_place_in_the_list() {
    let b = bench("Davi");
    b.stays(0, 31, &with_ana());
    b.catalog.set_full(true);
    b.stays(31, 50, &nothing());
    let id = b.only().id;
    assert_eq!((b.only().state, b.catalog.list().unwrap().len()), (RecordingState::Finished, 0));
    // Meanwhile its sides have become one sound, and its words are written down.
    let line = Line { start: 0, end: 1, speaker: "Ana".into(), is_self: false, text: "Bom dia".into() };
    b.store.save_transcript(&id, &Transcript { lines: vec![line] }).unwrap();
    let words_are_there = |recording: &mut Recording| {
        recording.tracks.truncate(1);
        recording.words_due = false;
    };
    let made = b.store.change(&id, &words_are_there).unwrap();
    b.catalog.set_full(false);
    assert_eq!(b.stays(70, 72, &nothing()), [Notice::Saved { id: id.clone() }]);
    assert_eq!(b.only(), made);
    assert_eq!(b.catalog.search("bom dia").unwrap().len(), 1);
}

#[test]
fn who_has_a_huddle_that_nobody_can_see_hears_of_a_full_disk_too() {
    let b = bench_over(MemoryRecordingStore::with_room_for(8_000), "Davi");
    let told = b.stays(0, 600, &unseen());
    assert_eq!(told, [Notice::Failed { id: None, what: "the disk is full".into() }]);
    assert_eq!(b.store.ids().unwrap(), [], "it was not sure yet that it was one");
}

#[test]
fn another_huddle_soon_after_the_first_has_a_recording_of_its_own() {
    // Slack keeps the microphone after a huddle, and none of its windows has one in it any more.
    let window = Window { title: "deploy (Channel) - Acme - Slack".into(), tiles: vec![] };
    let after = Sighting { microphone: true, playing: false, window: Some(window) };
    let with_bia = || with("Huddle: Bia Souza - Acme - Slack", &["Davi", "Bia!"]);
    for is_stopped in [false, true] {
        let b = bench("Davi");
        b.stays(0, 41, &with_ana());
        if is_stopped {
            b.recorder.lock().unwrap().stop();
        }
        b.stays(41, 61, &with_ana());
        b.stays(61, 101, &after);
        let told = b.stays(101, 161, &with_bia());
        assert!(matches!(&told[..], [Notice::Recording { title, .. }] if title == "Bia Souza"), "{told:?}");
        b.stays(161, 180, &nothing());
        let all: Vec<_> = b.catalog.list().unwrap().into_iter().map(|one| (one.title, one.duration / 1000)).collect();
        let first = if is_stopped { 40 } else { 60 };
        assert_eq!(all, [("Bia Souza".to_string(), 59), ("#deploy".to_string(), first)]);
    }
}

#[test]
fn a_side_that_found_no_room_at_all_has_no_file() {
    let b = bench_over(MemoryRecordingStore::with_room_for(2_000), "Davi");
    b.stays(0, 5, &with_ana());
    let files: Vec<_> = b.only().tracks.into_iter().map(|track| track.name).collect();
    assert_eq!(files, ["others"]);
}

#[test]
fn who_stops_it_has_the_rest_for_themselves_until_they_want_it_again() {
    let b = bench("Davi");
    b.stays(0, 41, &with_ana());
    b.clock.set(T0 + 40_500);
    let stopped = b.recorder.lock().unwrap().stop();
    assert!(matches!(stopped[..], [Notice::Saved { .. }]));
    assert_eq!(b.only().duration, 40_500);
    assert_eq!(b.stays(41, 60, &with_ana()), []);
    b.recorder.lock().unwrap().start();
    assert!(matches!(&b.stays(60, 61, &with_ana())[..], [Notice::Recording { since, .. }] if *since == T0 + 60_000));
    assert_eq!(b.store.ids().unwrap().len(), 2);
}

#[test]
fn slack_is_looked_at_more_often_only_for_a_recording() {
    let b = bench("Davi");
    let rest_after = |second: i64, seen: &Sighting| {
        b.look(second * SECOND, seen);
        b.recorder.lock().unwrap().rest()
    };
    let seldom = rest_after(0, &nothing());
    assert!(rest_after(1, &with_ana()) < seldom);
    b.recorder.lock().unwrap().stop();
    assert_eq!(rest_after(2, &with_ana()), seldom, "nobody notes who speaks in the rest of it");
}

/// Slack, and a user who wants no huddles any more just while it is looked at.
#[derive(Default)]
struct Meanwhile {
    slack: MemoryHuddles,
    recorder: OnceLock<Arc<Mutex<HuddleRecorder>>>,
}

impl HuddleFeed for Meanwhile {
    fn access(&self) -> Option<Access> {
        self.slack.access()
    }

    fn ask_for(&self, need: Need) {
        self.slack.ask_for(need);
    }

    fn look(&self) -> Sighting {
        let mut recorder = self.recorder.get().unwrap().try_lock().expect("nobody waits for a look");
        recorder.set_settings(Settings { huddles: false, ..Settings::default() });
        self.slack.look()
    }

    fn listen(&self) {
        self.slack.listen();
    }

    fn caught(&self) -> Caught {
        self.slack.caught()
    }

    fn stop(&self) -> Caught {
        self.slack.stop()
    }
}

#[test]
fn who_switches_huddles_off_during_a_look_waits_for_nothing_and_has_none() {
    let (slack, store) = (Arc::new(Meanwhile::default()), Arc::new(MemoryRecordingStore::default()));
    let (catalog, clock) = (Arc::new(MemoryCatalog::default()), Arc::new(ManualClock::at(T0)));
    let ports = HuddlePorts { store: store.clone(), catalog, feed: slack.clone(), clock };
    let recorder = Arc::new(Mutex::new(HuddleRecorder::new(ports, Settings::default())));
    assert!(slack.recorder.set(recorder.clone()).is_ok());
    slack.slack.show(with_ana());
    assert_eq!(look(&recorder), []);
    assert_eq!((store.ids().unwrap(), slack.slack.is_listened_to()), (vec![], false));
}

#[test]
fn what_is_stopped_before_it_is_sure_is_gone() {
    let b = bench("Davi");
    b.stays(0, 5, &unseen());
    assert_eq!(b.recorder.lock().unwrap().stop(), []);
    assert_eq!((b.store.ids().unwrap(), b.slack.is_listened_to()), (vec![], false));
}

#[test]
fn who_wants_no_huddles_has_none() {
    let b = bench("Davi");
    let wants = |huddles| {
        let settings = Settings { own_name: "Davi".into(), huddles, ..Settings::default() };
        b.recorder.lock().unwrap().set_settings(settings)
    };
    assert_eq!(wants(false), []);
    assert_eq!(b.stays(0, 40, &with_ana()), []);
    assert_eq!(b.store.ids().unwrap(), []);
    wants(true);
    assert_eq!(b.stays(40, 80, &with_ana()).len(), 1);
    assert!(matches!(wants(false)[..], [Notice::Saved { .. }]), "one that is on ends with it");
    assert!(!b.slack.is_listened_to());
}

#[test]
fn what_was_not_heard_is_told() {
    let problems = |seconds: i64, others: i16, own: i16| {
        let b = bench("Davi");
        for second in 0..=seconds {
            b.say(Side::Others, (second - 1) * SECOND, others, 1000);
            b.say(Side::User, (second - 1) * SECOND, own, 1000);
            b.look(second * SECOND, &with_ana());
        }
        b.recorder.lock().unwrap().stop();
        b.only().problems
    };
    let [others, own] = ["Nothing was heard of the others.", "Nothing was heard of the microphone."];
    assert_eq!(problems(30, 5, 7), [] as [&str; 0]);
    assert_eq!(problems(30, 0, 7), [others]);
    assert_eq!(problems(30, 5, 0), [own]);
    assert_eq!(problems(30, 0, 0), [others, own]);
    assert_eq!(problems(29, 0, 0), [] as [&str; 0], "in a short one that is no wonder");
}

#[test]
fn a_side_that_never_came_is_told_too() {
    let b = bench("Davi");
    for second in 0..=30 {
        b.look(second * SECOND, &with_ana());
    }
    b.recorder.lock().unwrap().stop();
    assert_eq!((b.only().problems.len(), b.only().tracks.len()), (2, 0));
}

#[test]
fn one_that_the_app_was_closed_in_is_mended() {
    let b = bench("Davi");
    b.stays(0, 46, &with_ana());
    let open = b.only();
    let own = open.tracks.iter().find(|track| track.name == "own").unwrap();
    // The power went away in the middle of a sample.
    b.store.append_piece(&open.id, own, T0 + 46_000, &[1; 501]).unwrap();
    let recovered = recover::recover_interrupted(b.store.as_ref(), b.catalog.as_ref(), "Davi").unwrap();
    assert_eq!(recovered, std::slice::from_ref(&open.id));
    let recording = b.only();
    assert_eq!((recording.state, recording.duration), (RecordingState::Finished, 46_000));
    assert_eq!(recording.tracks.iter().map(|track| track.bytes).collect::<Vec<_>>(), [90_000, 90_500]);
    assert!(recording.words_due, "what was said in it is still written down");
    assert_eq!(recording.problems, ["The app closed while this was being recorded."]);
}
