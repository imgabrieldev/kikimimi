//! A newer version of the app and whatever else goes on at the desk, over the in-memory adapters.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::MemoryAccounts;
use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::downloads::MemoryDownloads;
use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
use recorder_core::adapters::driven::idle_time::MemoryIdle;
use recorder_core::adapters::driven::meeting_feed::MemoryFeed;
use recorder_core::adapters::driven::messenger::memory::MemoryMessenger;
use recorder_core::adapters::driven::outbox_store::MemoryOutbox;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::MemorySettings;
use recorder_core::adapters::driven::transcriber::memory::MemoryTranscriber;
use recorder_core::adapters::driven::updates::memory::MemoryUpdates;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::domain::account::AccountId;
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::huddle::{Sighting, Tile, Window};
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Outbox, Secret, Service};
use recorder_core::domain::pages::Page;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::domain::settings::Settings;
use recorder_core::domain::speech::Speech;
use recorder_core::domain::update::{Fault, May, Release, Scene, Sight, Version};
use recorder_core::ports::driven::clock::Clock;
use recorder_core::ports::driven::media_finisher::MediaFinisher;
use recorder_core::ports::driven::outbox_store::OutboxStore;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::settings_store::SettingsStore;
use recorder_core::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};
use recorder_core::ports::driven::updates::Updates;
use recorder_core::ports::driven::video_maker::{Made, VideoError, VideoMaker, VideoOrder};
use recorder_core::ports::driven::{Content, StorageError};
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;
const LONG_ENOUGH_TO_SAY_NO: i64 = 10_000;
const NOBODY_THERE: i64 = 2 * 60_000;

type Gate = Arc<Mutex<()>>;

/// Does its work once the gate is open.
#[derive(Clone, Default)]
struct Held(Gate);

impl Held {
    fn wait(&self) {
        drop(self.0.lock().unwrap());
    }
}

impl MediaFinisher for Held {
    fn finish(&self, _: &RecordingId, _: &Track) -> Result<(), StorageError> {
        self.wait();
        Ok(())
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        self.wait();
        Ok(recording.tracks[0].clone())
    }
}

impl Transcriber for Held {
    fn readiness(&self, _: &str) -> Readiness {
        Readiness::Ready
    }

    fn fetch(&self, _: &str, _: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        Ok(())
    }

    fn words(&self, _: &Recording, _: &str, _: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        self.wait();
        Ok(Speech::default())
    }
}

impl VideoMaker for Held {
    fn can_make(&self) -> bool {
        true
    }

    fn make(&self, order: &VideoOrder, _: &dyn Fn(u32) -> bool) -> Result<Made, VideoError> {
        self.wait();
        let files = order.plan.parts.iter().map(|_| Content::Here(vec![0])).collect();
        Ok(Made { files, cameras_off: Vec::new() })
    }

    fn keep_only(&self, _: &[RecordingId]) {}
}

/// A maker that is held where it looks at what is left of others, which it does before it makes the next thing. When the app
/// opens it is asked for that too, and the app has to open.
#[derive(Clone, Default)]
struct Between(Held, Arc<AtomicBool>);

impl VideoMaker for Between {
    fn can_make(&self) -> bool {
        true
    }

    fn make(&self, order: &VideoOrder, heard: &dyn Fn(u32) -> bool) -> Result<Made, VideoError> {
        self.0.make(order, heard)
    }

    fn keep_only(&self, _: &[RecordingId]) {
        if self.1.swap(true, Ordering::Relaxed) {
            self.0.wait();
        }
    }
}

/// What the desk finds when the app opens.
struct Found {
    store: MemoryRecordingStore,
    outbox: MemoryOutbox,
    updates: MemoryUpdates,
    files: Held,
    transcriber: Held,
    maker: Arc<dyn VideoMaker>,
    day: Vec<ScheduledMeeting>,
    sight: Sight,
}

impl Default for Found {
    fn default() -> Self {
        Self {
            store: MemoryRecordingStore::default(),
            outbox: MemoryOutbox::default(),
            updates: MemoryUpdates::at(version("0.2.0")),
            files: Held::default(),
            transcriber: Held::default(),
            maker: Arc::new(MemoryVideoMaker::default()),
            day: Vec::new(),
            sight: Sight::InFront,
        }
    }
}

struct Bench {
    desk: Arc<Desk>,
    updates: Arc<MemoryUpdates>,
    idle: Arc<MemoryIdle>,
    clock: Arc<ManualClock>,
    huddles: Arc<MemoryHuddles>,
    discord: Arc<MemoryMessenger>,
    told: Arc<Mutex<Vec<Value>>>,
    has_quit: Arc<AtomicBool>,
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn release(text: &str) -> Release {
    Release { version: version(text), file: format!("Kikimimi-{text}.zip"), bytes: 9, sha256: "0".repeat(64) }
}

fn seen(sight: Sight) -> Scene {
    Scene { sight, tab: "agenda".into(), ..Scene::default() }
}

impl Found {
    /// With 0.3.0 out, and the day's meetings read. The updates are left to the app or not.
    fn open(self, by_itself: bool) -> Bench {
        let bench = self.open_early(by_itself);
        bench.desk.ask("connect-agenda", &Value::Null).unwrap().unwrap();
        bench
    }

    /// Before anybody has read the day.
    fn open_early(self, by_itself: bool) -> Bench {
        let (told, has_quit) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (telling, showing, quitting) = (told.clone(), told.clone(), has_quit.clone());
        let (updates, idle) = (Arc::new(self.updates), Arc::new(MemoryIdle::default()));
        let (clock, huddles) = (Arc::new(ManualClock::at(T0)), Arc::new(MemoryHuddles::default()));
        let discord = Arc::new(MemoryMessenger::with("a webhook", vec![channel()]));
        let (scene, settings) = (seen(self.sight), MemorySettings::default());
        settings.save(&Settings { update_by_itself: by_itself, ..Settings::default() }).unwrap();
        if updates.newest() == Ok(None) {
            updates.publish(Some(release("0.3.0")));
        }
        let desk = Desk::open(DeskPorts {
            store: Arc::new(self.store),
            catalog: Arc::new(MemoryCatalog::default()),
            feed: Arc::new(MemoryFeed::default()),
            clock: clock.clone(),
            finisher: Arc::new(self.files),
            schedule: Arc::new(MemorySchedule::with(self.day)),
            accounts: Arc::new(MemoryAccounts::default()),
            pages: Arc::new(MemoryPages::default()),
            settings: Arc::new(settings),
            outbox: Arc::new(self.outbox),
            maker: self.maker,
            downloads: Arc::new(MemoryDownloads::default()),
            huddles: huddles.clone(),
            apple: Arc::new(MemoryTranscriber::that_cannot(Obstacle::System)),
            parakeet: Arc::new(self.transcriber),
            discord: discord.clone(),
            slack: Arc::new(MemoryMessenger::default()),
            updates: updates.clone(),
            idle: idle.clone(),
            scene: Arc::new(move || scene.clone()),
            quit: Arc::new(move || quitting.store(true, Ordering::Relaxed)),
            language: Language::English,
            spoken: "en-US",
            backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
            show: Box::new(move |page| showing.lock().unwrap().push(json!({ "shown": page }))),
            tell: Arc::new(move |what| telling.lock().unwrap().push(what)),
            recordings: "/recordings".into(),
        });
        let desk = desk.unwrap();
        desk.page_lost(AccountId::FIRST);
        Bench { desk, updates, idle, clock, huddles, discord, told, has_quit }
    }
}

fn open(by_itself: bool) -> Bench {
    Found::default().open(by_itself)
}

impl Bench {
    fn ask(&self, what: &str, data: Value) -> Value {
        self.desk.ask(what, &data).expect("a question the desk knows").unwrap()
    }

    fn leaves_it_to_the_app(&self, by_itself: bool) {
        let mut settings = self.ask("settings", Value::Null);
        settings["update_by_itself"] = json!(by_itself);
        self.ask("save-settings", settings);
    }

    fn state(&self) -> Value {
        self.ask("updates", Value::Null)
    }

    fn is(&self) -> String {
        self.state()["how"]["is"].as_str().unwrap().into()
    }

    fn until(&self, what: &str, is: impl Fn() -> bool) {
        let began = Instant::now();
        while !is() {
            assert!(began.elapsed() < Duration::from_secs(8), "not within eight seconds: {what}, {}", self.state());
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn until_it_is(&self, how: &str) {
        self.until(how, || self.is() == how);
    }

    fn time_goes_on(&self, ms: i64) {
        self.clock.set(self.clock.now() + ms);
    }

    fn passes(&self, ms: i64) {
        self.time_goes_on(ms);
        self.ring();
    }

    /// The work looks at everything once more.
    fn ring(&self) {
        self.ask("fetch-again", Value::Null);
    }

    fn says(&self, event: Value) {
        self.desk.event(Page::Own(AccountId::FIRST), serde_json::from_value(event).unwrap());
    }

    fn stands(&self, in_call: bool) {
        self.says(json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Daily", "in_call": in_call }));
    }

    /// Nothing of it was put in place, however long one waits.
    fn assert_it_waits(&self, why: &str) {
        self.ring();
        // Longer than it takes to look once more.
        thread::sleep(Duration::from_millis(1200));
        assert_eq!((self.updates.placed(), self.has_quit.load(Ordering::Relaxed)), (vec![], false), "{why}");
    }

    /// The screens show the window.
    fn sees_it(&self) {
        self.ask("update-seen", json!({ "on": true }));
    }

    fn until_it_ends(&self) {
        self.until("the app ends", || self.has_quit.load(Ordering::Relaxed));
        assert_eq!(self.updates.placed(), [seen(Sight::InFront)]);
        assert_eq!(self.is(), "placing", "there is nothing more to do in this one");
    }
}

#[test]
fn a_newer_version_comes_by_itself_and_takes_its_place_when_nobody_says_no() {
    let b = open(true);
    b.until_it_is("ready");
    let state = b.state();
    let told = json!([state["mine"], state["newest"], state["window"], state["asked"], state["by_itself"]]);
    assert_eq!(told, json!(["0.2.0", "0.3.0", true, false, true]));
    b.time_goes_on(LONG_ENOUGH_TO_SAY_NO);
    b.assert_it_waits("another window is in front of the one that says it");
    b.sees_it();
    b.assert_it_waits("somebody may still say no");
    b.time_goes_on(LONG_ENOUGH_TO_SAY_NO);
    // Without a ring: it looks for that by itself, every second.
    b.until_it_ends();
    let told = b.told.lock().unwrap();
    assert!(told.iter().filter(|told| told["kind"] == "updates").count() >= 4, "the screens follow it");
}

#[test]
fn nothing_begins_before_the_screens_are_there() {
    let b = Found::default().open_early(true);
    thread::sleep(Duration::from_millis(60));
    assert!(!b.updates.is_open(), "a window that stays white is no app that has opened");
    assert!(!b.told.lock().unwrap().iter().any(|told| told["kind"] == "updates"));
    b.state();
    assert!(b.updates.is_open());
    b.until_it_is("ready");
}

#[test]
fn whoever_says_no_has_it_when_nobody_is_at_the_computer() {
    let b = open(true);
    b.until_it_is("ready");
    b.ask("not-now", Value::Null);
    assert_eq!(b.state()["window"], false);
    b.idle.set(Some(NOBODY_THERE - 1));
    b.passes(LONG_ENOUGH_TO_SAY_NO);
    b.assert_it_waits("somebody was there a moment ago");
    b.ask("playing", json!({ "on": true }));
    b.idle.set(Some(NOBODY_THERE));
    b.assert_it_waits("somebody listens to a recording, and touches nothing");
    b.ask("playing", json!({ "on": false }));
    b.ring();
    b.until_it_ends();
}

#[test]
fn with_the_switch_off_it_waits_to_be_asked() {
    let b = open(false);
    b.until_it_is("found");
    let told = || b.told.lock().unwrap().iter().filter(|told| told["kind"] == "updates").count();
    // It is found a moment before the screens hear of it.
    b.until("they are told that it looks, and what it found", || told() == 2);
    b.idle.set(Some(NOBODY_THERE));
    b.passes(LONG_ENOUGH_TO_SAY_NO);
    b.assert_it_waits("nobody asked");
    assert_eq!(told(), 2, "there is nothing new to say");
    assert_eq!((b.is(), b.state()["window"].clone()), ("found".into(), json!(true)));
    b.ask("update-now", Value::Null);
    b.until_it_ends();
}

#[test]
fn whoever_turns_the_switch_on_does_not_have_to_ask_too() {
    let b = open(false);
    b.until_it_is("found");
    b.leaves_it_to_the_app(true);
    b.until_it_is("ready");
}

/// What is in the way, and how it is told meanwhile. It is asked for, so that nothing but this keeps it.
fn is_kept(b: &Bench, what: &str, why: &str) {
    b.until("it is found", || b.state()["newest"] == "0.3.0");
    b.ask("update-now", Value::Null);
    b.until(why, || b.state()["how"] == json!({ "is": "waiting", "for": what }));
    b.assert_it_waits(why);
}

#[test]
fn a_call_is_not_ended_for_it_and_neither_is_one_that_is_about_to_begin() {
    let b = open(false);
    b.until_it_is("found");
    b.ask("open", json!({ "link": "aaa-aaaa-aaa" }));
    is_kept(&b, "call", "its page is loading");
    b.desk.page_came(AccountId::FIRST);
    b.stands(false);
    is_kept(&b, "call", "somebody is at its door");
    b.stands(true);
    is_kept(&b, "call", "somebody is in it");
    b.stands(false);
    is_kept(&b, "call", "Meet says so too when a connection breaks");
    b.desk.leave_call(Duration::ZERO);
    b.until_it_ends();
}

#[test]
fn a_huddle_is_not_ended_for_it() {
    let b = open(false);
    b.until_it_is("found");
    let tile = |name: &str, is_user| Tile { name: name.into(), is_user, speaks: !is_user };
    let window = Window { title: "Huddle: #deploy - Acme".into(), tiles: vec![tile("Davi", true), tile("Bia", false)] };
    b.huddles.show(Sighting { microphone: true, playing: true, window: Some(window) });
    b.desk.look_at_slack();
    is_kept(&b, "call", "a huddle is on");
    b.huddles.show(Sighting::default());
    b.until("the huddle is over", || {
        b.time_goes_on(15_000);
        b.desk.look_at_slack();
        b.has_quit.load(Ordering::Relaxed)
    });
}

/// One that ended a day ago, with nothing made of it yet.
fn ended(code: MeetingCode) -> Recording {
    let mut recording = Recording::begin(code, "Daily".into(), T0 - 24 * 3_600_000);
    (recording.state, recording.duration, recording.seekable) = (RecordingState::Finished, 15 * 60_000, true);
    recording.tracks.push(Track {
        name: "sound".into(),
        media: TrackMedia::Sound,
        mime: "audio/mp4".into(),
        offset: 0,
        width: 0,
        height: 0,
        bytes: 1,
        end: 1,
    });
    recording
}

fn daily() -> MeetingCode {
    MeetingCode::parse("aaa-aaaa-aaa").unwrap()
}

#[test]
fn a_recording_whose_files_are_being_rewritten_is_waited_for() {
    let files = Held::default();
    let in_hand = files.0.lock().unwrap();
    let found = Found { files: files.clone(), ..Found::default() };
    let recording = Recording { seekable: false, video_due: false, ..ended(daily()) };
    found.store.create(&recording).unwrap();
    let b = found.open(false);
    is_kept(&b, "recordings", "its files are being rewritten");
    drop(in_hand);
    b.until_it_ends();
}

/// A call ends, and its video is made at once, when nothing else is.
fn a_video_is_waited_for(b: &Bench, in_hand: MutexGuard<impl Sized>) {
    b.stands(true);
    b.says(json!({ "kind": "track_started", "t": T0, "track": "camera-00", "media": "camera", "mime": "video/mp4" }));
    b.desk.piece(AccountId::FIRST, "camera-00", 0, b"x");
    b.time_goes_on(15 * 60_000);
    b.desk.leave_call(Duration::ZERO);
    b.until("the recording is whole", || b.told.lock().unwrap().iter().any(|told| told["kind"] == "completed"));
    is_kept(b, "recordings", "a video is still to be made");
    drop(in_hand);
    b.until_it_ends();
}

#[test]
fn a_video_that_is_being_made_is_waited_for() {
    let maker = Held::default();
    let in_hand = maker.0.lock().unwrap();
    let b = Found { maker: Arc::new(maker.clone()), ..Found::default() }.open(false);
    b.until_it_is("found");
    a_video_is_waited_for(&b, in_hand);
}

/// An app that has opened. It is held from the start: later on it may be past the place, and does the next thing at once.
fn with(maker: &Between, found: Found) -> Bench {
    let b = Found { maker: Arc::new(maker.clone()), ..found }.open(false);
    b.until_it_is("found");
    b
}

#[test]
fn the_next_video_is_waited_for() {
    let maker = Between::default();
    let in_hand = maker.0 .0.lock().unwrap();
    let b = with(&maker, Found::default());
    a_video_is_waited_for(&b, in_hand);
}

#[test]
fn the_next_words_are_waited_for() {
    let maker = Between::default();
    let in_hand = maker.0 .0.lock().unwrap();
    let found = Found::default();
    found.store.create(&Recording { video_due: false, ..ended(MeetingCode::huddle()) }).unwrap();
    let b = with(&maker, found);
    is_kept(&b, "recordings", "the words of a huddle are the next");
    drop(in_hand);
    b.until_it_ends();
}

#[test]
fn the_next_sending_is_waited_for() {
    let maker = Between::default();
    let in_hand = maker.0 .0.lock().unwrap();
    let b = with(&maker, with_something_to_send(Found::default(), T0 + 60_000));
    b.passes(60_000);
    is_kept(&b, "recordings", "something is the next to be sent");
    drop(in_hand);
    b.until_it_ends();
}

#[test]
fn words_that_are_being_written_down_are_waited_for() {
    let transcriber = Held::default();
    let in_hand = transcriber.0.lock().unwrap();
    let found = Found { transcriber: transcriber.clone(), ..Found::default() };
    found.store.create(&Recording { video_due: false, ..ended(MeetingCode::huddle()) }).unwrap();
    let b = found.open(false);
    is_kept(&b, "recordings", "what was said is being written down");
    drop(in_hand);
    b.until_it_ends();
}

fn channel() -> Channel {
    Channel {
        id: ChannelId("daily".into()),
        service: Service::Discord,
        name: "Daily".into(),
        team: String::new(),
        private: false,
        place: "1".into(),
        key: Secret::new("the key"),
        limit: 1 << 30,
    }
}

/// A recording of a day ago that somebody sends, from then on.
fn with_something_to_send(found: Found, from: i64) -> Found {
    let (recording, mut channels) = (Recording { video_due: false, ..ended(daily()) }, Outbox::default());
    found.store.create(&recording).unwrap();
    channels.add(channel());
    assert!(channels.ask(&recording.id, &channel().id, false, from));
    found.outbox.save(&channels).unwrap();
    found
}

#[test]
fn what_is_on_its_way_to_a_channel_is_waited_for() {
    // In a minute, so that whoever posts can be held before.
    let b = with_something_to_send(Found::default(), T0 + 60_000).open(false);
    b.until_it_is("found");
    let in_hand = b.discord.posted.lock().unwrap();
    b.passes(60_000);
    is_kept(&b, "recordings", "it is on its way to a channel");
    let is_posting = |told: &Value| !told["deliveries"][0]["doing"].is_null();
    b.until("it is being posted", || b.told.lock().unwrap().iter().any(is_posting));
    b.ask("hold", json!({ "id": ended(daily()).id, "channel": "daily" }));
    b.assert_it_waits("it is not wanted any more, and whoever posts it has not heard that yet");
    drop(in_hand);
    b.until_it_ends();
}

#[test]
fn a_call_that_begins_stops_the_download_and_it_goes_on_after_the_call() {
    let b = open(false);
    b.until_it_is("found");
    let desk = b.desk.clone();
    b.updates.meanwhile(move || {
        let begins = json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Daily", "in_call": true });
        desk.event(Page::Own(AccountId::FIRST), serde_json::from_value(begins).unwrap());
    });
    is_kept(&b, "call", "the call has the network to itself");
    assert!(!b.updates.is_here(), "it was stopped before its end");
    b.desk.leave_call(Duration::ZERO);
    b.until_it_ends();
}

#[test]
fn whoever_says_no_in_the_middle_of_it_stops_the_download() {
    let b = open(false);
    b.until_it_is("found");
    let desk = b.desk.clone();
    b.updates.meanwhile(move || {
        desk.ask("not-now", &Value::Null);
    });
    b.ask("update-now", Value::Null);
    b.until("it is stopped", || b.is() == "found" && b.state()["asked"] == false);
    b.assert_it_waits("nobody wants it any more");
    assert!(!b.updates.is_here());
}

#[test]
fn what_could_not_be_put_in_place_says_why_and_is_tried_again_only_when_asked() {
    let b = open(true);
    b.until_it_is("ready");
    b.updates.fail_next(Fault::NotAllowed);
    b.sees_it();
    b.time_goes_on(LONG_ENOUGH_TO_SAY_NO);
    b.until_it_is("failed");
    assert_eq!(b.state()["how"], json!({ "is": "failed", "at": "placing", "why": { "kind": "not_allowed" } }));
    b.idle.set(Some(NOBODY_THERE));
    b.passes(3_600_000);
    b.assert_it_waits("the system would refuse it again");
    b.ask("allow-updates", Value::Null);
    assert_eq!(b.updates.asked_for_leave(), 1);
    b.ask("update-now", Value::Null);
    b.until_it_ends();
}

#[test]
fn whoever_looks_for_one_hears_what_came_of_it() {
    let found = Found::default();
    found.updates.publish(Some(release("0.2.0")));
    let b = found.open(true);
    b.until_it_is("newest");
    assert_eq!(b.state()["window"], false);
    b.ask("what-is-new", Value::Null);
    assert!(b.told.lock().unwrap().contains(&json!({ "shown": "https://example.com/releases/tag/v0.2.0" })));
    b.updates.fail_next(Fault::Offline);
    b.ask("look-for-updates", Value::Null);
    b.until_it_is("failed");
    assert_eq!(b.state()["how"]["at"], "looking");
    b.updates.publish(Some(release("0.3.0")));
    b.ask("look-for-updates", Value::Null);
    b.until_it_is("ready");
    b.assert_it_waits("only the window at the opening may close the app under somebody's hands");
}

#[test]
fn what_came_of_the_last_one_is_told_once() {
    for (breaks, came) in [(false, "updated"), (true, "fell_back")] {
        let found = Found::default();
        if breaks {
            found.updates.break_next();
        }
        found.updates.fetch(&release("0.3.0"), &|_| true).unwrap();
        found.updates.put_in_place(&release("0.3.0"), &seen(Sight::Behind)).unwrap();
        let b = found.open(true);
        assert_eq!((b.desk.last_scene(), b.desk.last_scene()), (Some(seen(Sight::Behind)), None));
        assert_eq!(b.state()["came"], json!({ "is": came, "version": "0.3.0" }));
        b.ask("seen-update", Value::Null);
        assert_eq!((b.state()["came"].clone(), b.updates.came_of_the_last()), (Value::Null, None));
        b.until_it_is(if breaks { "found" } else { "newest" });
        let state = b.state();
        assert_eq!((&state["window"], &state["by_itself"]), (&json!(false), &json!(false)), "not once more by itself");
    }
}

#[test]
fn an_app_without_its_window_updates_without_showing_one() {
    let b = Found { sight: Sight::Out, ..Found::default() }.open(true);
    b.until_it_is("ready");
    assert_eq!(b.state()["window"], false);
    b.passes(LONG_ENOUGH_TO_SAY_NO);
    b.assert_it_waits("somebody may be at the computer");
    b.idle.set(Some(NOBODY_THERE));
    b.ring();
    b.until("the app ends", || b.has_quit.load(Ordering::Relaxed));
    assert_eq!(b.updates.placed(), [seen(Sight::Out)], "and the next one opens without its window too");
}

#[test]
fn whoever_brings_the_window_back_is_asked_again() {
    let b = open(false);
    b.until_it_is("found");
    b.ask("not-now", Value::Null);
    b.stands(true);
    b.desk.opens_again();
    assert_eq!(b.state()["window"], false, "not in the middle of a call");
    b.desk.leave_call(Duration::ZERO);
    b.desk.opens_again();
    assert_eq!(b.state()["window"], true);
}

#[test]
fn nobody_who_comes_for_a_meeting_finds_the_app_closing() {
    let hour = 3_600_000;
    let daily = ScheduledMeeting {
        title: "Daily".into(),
        start: T0 + hour,
        end: T0 + 2 * hour,
        code: Some(daily()),
        people: vec![],
        card: None,
    };
    let b = Found { day: vec![daily], ..Found::default() }.open(true);
    b.until_it_is("ready");
    b.time_goes_on(hour);
    b.idle.set(Some(NOBODY_THERE));
    b.assert_it_waits("the meeting begins, and they may only look at it");
    assert_eq!(b.state()["how"], json!({ "is": "waiting", "for": "meeting" }));
    b.ask("update-now", Value::Null);
    b.until_it_ends();
}

#[test]
fn before_the_day_is_read_nobody_knows_whether_they_came_for_a_meeting() {
    let b = Found::default().open_early(true);
    b.until_it_is("ready");
    b.idle.set(Some(NOBODY_THERE));
    b.assert_it_waits("the day is being read");
    b.ask("connect-agenda", Value::Null);
    b.ring();
    b.until_it_ends();
}

#[test]
fn what_is_typed_and_not_saved_is_not_lost() {
    let b = open(true);
    b.until_it_is("ready");
    b.ask("typing", json!({ "on": true }));
    b.idle.set(Some(NOBODY_THERE));
    b.assert_it_waits("they went for a coffee in the middle of a word");
    b.ask("typing", json!({ "on": false }));
    b.ring();
    b.until_it_ends();
}

#[test]
fn what_is_new_is_shown_in_the_browser() {
    let b = open(false);
    b.until_it_is("found");
    b.ask("what-is-new", Value::Null);
    assert!(b.told.lock().unwrap().contains(&json!({ "shown": "https://example.com/releases/tag/v0.3.0" })));
}

#[test]
fn an_app_that_its_user_may_not_replace_says_that_there_is_a_newer_one() {
    let found = Found::default();
    found.updates.allow(May::Tell);
    let b = found.open(true);
    b.until_it_is("found");
    b.ask("update-now", Value::Null);
    b.idle.set(Some(NOBODY_THERE));
    b.assert_it_waits("it could not be put in place");
    let state = b.state();
    let told = json!([state["can"], state["only_tells"], state["newest"], state["window"], state["how"]["is"]]);
    assert_eq!(told, json!([true, true, "0.3.0", false, "found"]));
}

#[test]
fn a_program_that_is_no_installed_app_looks_for_nothing() {
    let found = Found::default();
    found.updates.allow(May::Nothing);
    let b = found.open(true);
    b.ask("look-for-updates", Value::Null);
    b.assert_it_waits("there is nothing it could do with one");
    let state = b.state();
    assert_eq!(json!([state["mine"], state["can"], state["how"]["is"]]), json!(["0.2.0", false, "unknown"]));
}
