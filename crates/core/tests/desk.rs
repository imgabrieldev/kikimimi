//! The questions of the app's screens, over the in-memory adapters.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::MemoryAccounts;
use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::downloads::MemoryDownloads;
use recorder_core::adapters::driven::huddle_feed::memory::MemoryHuddles;
use recorder_core::adapters::driven::idle_time::MemoryIdle;
use recorder_core::adapters::driven::media_finisher::memory::MemoryFinisher;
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
use recorder_core::domain::huddle::{Caught, Heard, Side, Sighting, Tile, Window};
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Outbox, Secret, Service, Trouble};
use recorder_core::domain::pages::Page;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::domain::speech::{Speech, Word};
use recorder_core::domain::transcript::{Line, Transcript};
use recorder_core::domain::update::Scene;
use recorder_core::domain::video::Size;
use recorder_core::ports::driven::huddle_feed::{Access, HuddleFeed, Leave, Need};
use recorder_core::ports::driven::media_finisher::MediaFinisher;
use recorder_core::ports::driven::outbox_store::OutboxStore;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::settings_store::SettingsStore;
use recorder_core::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};
use recorder_core::ports::driven::video_maker::{Made, VideoError, VideoMaker, VideoOrder};
use recorder_core::ports::driven::StorageError;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;

struct Bench {
    desk: Arc<Desk>,
    told: Arc<Mutex<Vec<Value>>>,
    settings: Arc<MemorySettings>,
    catalog: Arc<MemoryCatalog>,
    clock: Arc<ManualClock>,
    discord: Arc<MemoryMessenger>,
    maker: Arc<MemoryVideoMaker>,
    huddles: Arc<MemoryHuddles>,
}

/// What a desk finds when it opens.
#[derive(Default)]
struct Found {
    store: Arc<MemoryRecordingStore>,
    catalog: MemoryCatalog,
    outbox: MemoryOutbox,
    /// Otherwise the one that is in memory too.
    finisher: Option<Arc<dyn MediaFinisher>>,
    huddles: MemoryHuddles,
    /// In place of that one.
    slack: Option<Arc<dyn HuddleFeed>>,
    maker: MemoryVideoMaker,
    /// In place of that one.
    other_maker: Option<Arc<dyn VideoMaker>>,
    transcriber: Option<Arc<dyn Transcriber>>,
    /// Otherwise the computer has none of its own.
    apple: Option<Arc<dyn Transcriber>>,
}

fn bench(store: MemoryRecordingStore) -> Bench {
    Found { store: Arc::new(store), ..Found::default() }.open()
}

impl Found {
    fn open(self) -> Bench {
        let told = Arc::new(Mutex::new(Vec::new()));
        let (telling, showing) = (told.clone(), told.clone());
        let settings = Arc::new(MemorySettings::default());
        let clock = Arc::new(ManualClock::at(T0));
        let discord = Arc::new(MemoryMessenger::with("a webhook", vec![daily()]));
        let (catalog, maker, huddles) = (Arc::new(self.catalog), Arc::new(self.maker), Arc::new(self.huddles));
        let finisher = self.finisher.unwrap_or_else(|| Arc::new(MemoryFinisher(self.store.clone())));
        let meeting = ScheduledMeeting {
            title: "Weekly".into(),
            start: T0,
            end: T0 + 1,
            code: MeetingCode::parse("aaa-aaaa-aaa"),
            people: vec![],
            card: None,
        };
        let desk = Desk::open(DeskPorts {
            store: self.store,
            catalog: catalog.clone(),
            feed: Arc::new(MemoryFeed::default()),
            clock: clock.clone(),
            finisher,
            schedule: Arc::new(MemorySchedule::with(vec![meeting])),
            accounts: Arc::new(MemoryAccounts::default()),
            pages: Arc::new(MemoryPages::default()),
            settings: settings.clone(),
            outbox: Arc::new(self.outbox),
            maker: self.other_maker.unwrap_or_else(|| maker.clone()),
            downloads: Arc::new(MemoryDownloads::default()),
            huddles: self.slack.unwrap_or_else(|| huddles.clone()),
            apple: self.apple.unwrap_or_else(|| Arc::new(MemoryTranscriber::that_cannot(Obstacle::System))),
            parakeet: self.transcriber.unwrap_or_else(|| Arc::new(MemoryTranscriber::hearing(good_morning()))),
            language: Language::Portuguese,
            spoken: "es-MX",
            discord: discord.clone(),
            slack: Arc::new(MemoryMessenger::default()),
            updates: Arc::new(MemoryUpdates::default()),
            idle: Arc::new(MemoryIdle::default()),
            scene: Arc::new(Scene::default),
            quit: Arc::new(|| {}),
            backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
            show: Box::new(move |page| showing.lock().unwrap().push(json!({ "shown": page }))),
            tell: Arc::new(move |what| telling.lock().unwrap().push(what)),
            recordings: "/recordings".into(),
        });
        let desk = desk.unwrap();
        // The first account's page has come.
        desk.page_lost(AccountId::FIRST);
        Bench { desk, told, settings, catalog, clock, discord, maker, huddles }
    }
}

/// What is heard in every huddle here.
fn good_morning() -> Speech {
    let word = |start, text: &str| Word { start, end: start + 300, text: text.into() };
    Speech { others: vec![word(1000, "Bom"), word(1300, "dia.")], user: vec![] }
}

/// Slack in a huddle with Bia, who speaks.
fn with_bia() -> Sighting {
    let tile = |name: &str, is_user| Tile { name: name.into(), is_user, speaks: !is_user };
    let window = Window { title: "Huddle: #deploy - Acme".into(), tiles: vec![tile("Davi", true), tile("Bia", false)] };
    Sighting { microphone: true, playing: true, window: Some(window) }
}

fn daily() -> Channel {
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

/// A call of the day before that nothing was made of yet, and that the daily's channel waits for.
fn left_undone(store: &MemoryRecordingStore, left: &mut Outbox, hours: i64) -> Value {
    let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
    let mut call = Recording::begin(code, "Daily".into(), T0 - 24 * 3_600_000 + hours * 3_600_000);
    (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * 60_000, true);
    store.create(&call).unwrap();
    assert!(left.ask(&call.id, &ChannelId("daily".into()), false, T0));
    json!(call.id)
}

#[test]
fn a_full_disk_does_not_keep_the_app_from_opening() {
    let (store, catalog) = (MemoryRecordingStore::default(), MemoryCatalog::default());
    let mut left = Recording::begin(MeetingCode::huddle(), String::new(), T0);
    left.state = RecordingState::Finished;
    store.create(&left).unwrap();
    catalog.set_full(true);
    let b = Found { store: Arc::new(store), catalog, ..Found::default() }.open();
    assert_eq!(b.ask("recordings", Value::Null).unwrap(), json!([]));
}

/// A recording's name without its hour.
fn of_what(id: &str) -> String {
    id[17..].to_string()
}

fn until(what: &str, is: impl Fn() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < Duration::from_secs(5), "not within five seconds: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Bench {
    fn ask(&self, what: &str, data: Value) -> Result<Value, String> {
        self.desk.ask(what, &data).expect("a question the desk knows")
    }

    fn says(&self, event: Value) {
        self.desk.event(Page::Own(AccountId::FIRST), serde_json::from_value(event).unwrap());
    }

    fn piece(&self, seq: u64) {
        self.desk.piece(AccountId::FIRST, "camera-00", seq, b"x");
    }

    fn call(&self) {
        for event in [
            json!({ "kind": "account", "t": T0, "name": "Ana" }),
            json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true }),
            json!({ "kind": "track_started", "t": T0, "track": "camera-00", "media": "camera", "mime": "video/mp4" }),
            json!({ "kind": "captions", "t": T0, "rows": [{ "row": 1, "speaker": "You", "text": "Olá, orçamento" }] }),
        ] {
            self.says(event);
        }
        self.piece(0);
    }

    /// Which one is being recorded, as the screens show it.
    fn now(&self) -> Option<String> {
        self.ask("state", Value::Null).unwrap()["now"]["id"].as_str().map(of_what)
    }

    /// The recordings that are over, the last one first.
    fn kept(&self) -> Vec<String> {
        let list = self.ask("recordings", Value::Null).unwrap();
        list.as_array().unwrap().iter().map(|one| of_what(one["id"].as_str().unwrap())).collect()
    }

    /// A camera of Bia's in a call of the daily, from a moment on.
    fn joins(&self, at: i64) {
        self.clock.set(at);
        for event in [
            json!({ "kind": "presence", "t": at, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true }),
            json!({ "kind": "track_started", "t": at, "track": "camera-00", "media": "camera", "mime": "video/mp4" }),
        ] {
            self.says(event);
        }
        self.piece(0);
    }

    /// Slack is like this from one moment to another. It is looked at often enough, and both sides say something.
    fn slack_stays(&self, from: i64, to: i64, seen: &Sighting) {
        self.huddles.show(seen.clone());
        for at in (from..=to).step_by(15_000) {
            self.clock.set(at);
            for side in [Side::Others, Side::User] {
                self.huddles.say(Heard { side, at: at - 15_000, rate: 100, samples: vec![5; 1500] });
            }
            self.desk.look_at_slack();
        }
    }

    /// A huddle with Bia in the daily's hour, some days later. It takes a quarter of an hour. Answers with its name.
    fn huddle(&self, day: i64) -> String {
        let (from, to) = (T0 + day * 24 * 3_600_000, T0 + day * 24 * 3_600_000 + 15 * 60_000);
        self.slack_stays(from, to, &with_bia());
        self.slack_stays(to + 15_000, to + 15_000, &Sighting::default());
        format!("202612{}T143000Z-slack-huddle", 23 + day)
    }

    /// The page goes away, and what was recorded has been looked at by whoever sends.
    fn page_lost(&self, at: i64) {
        self.clock.set(at);
        let id = self.ask("state", Value::Null).unwrap()["now"]["id"].clone();
        self.desk.page_lost(AccountId::FIRST);
        self.heard("completed", |told| told["id"] == id);
    }

    /// Waits for the thread that completes recordings.
    fn completed(&self) -> Value {
        self.heard("completed", |_| true)
    }

    /// Waits for something the screens are told.
    fn heard(&self, kind: &str, is: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Some(told) = self.told.lock().unwrap().iter().find(|t| t["kind"] == kind && is(t)) {
                return told.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the screens were not told: {kind}");
    }

    fn heard_times(&self, kind: &str, times: usize) -> Vec<Value> {
        let start = Instant::now();
        loop {
            let told =
                self.told.lock().unwrap().iter().filter(|told| told["kind"] == kind).cloned().collect::<Vec<_>>();
            if told.len() >= times {
                return told;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "the screens were not told {times} times: {kind}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_call_of_a_chosen_meeting_goes_to_its_channel_by_itself() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": "daily", "transcript": false })).unwrap();
    assert_eq!(b.ask("state", Value::Null).unwrap()["goes_to"], Value::Null, "there is no call");
    b.call();
    let state = b.ask("state", Value::Null).unwrap();
    assert_eq!(
        [&state["goes_to"]["channel"]["name"], &state["goes_to"]["transcript"]],
        [&json!("Daily"), &json!(false)]
    );
    b.clock.set(T0 + 15 * 60_000);
    b.piece(1);
    b.desk.page_lost(AccountId::FIRST);
    let sent = b.heard("deliveries", |told| told["deliveries"][0]["state"]["is"] == "sent");
    assert_eq!(b.discord.posted.lock().unwrap().len(), 1);
    let id = json!({ "id": sent["id"] });
    assert_eq!(b.ask("recording", id.clone()).unwrap()["deliveries"], sent["deliveries"]);
    b.ask("delete", id).unwrap();
    let kept = b.ask("sending", Value::Null).unwrap();
    assert_eq!(kept["channels"][0]["name"], "Daily");
    assert_eq!(b.desk.ask("nothing-like-it", &Value::Null), None);
}

#[test]
fn nothing_is_left_of_a_deleted_recording_that_was_waiting_to_be_sent() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": "daily", "transcript": false })).unwrap();
    // It is too large for the channel as it is, and then there is no connection.
    b.ask("describe-channel", json!({ "id": "daily", "name": "", "limit": 6 << 20 })).unwrap();
    b.discord.fail_next(Trouble::Offline);
    b.joins(T0);
    b.page_lost(T0 + 15 * 60_000);
    let failed = |told: &Value| told["deliveries"][0]["state"]["why"]["kind"] == "offline";
    let id = b.heard("deliveries", failed)["id"].clone();
    let left = || b.maker.made.lock().unwrap().len();
    assert_eq!(left(), 1, "for the next try");
    b.ask("delete", json!({ "id": id })).unwrap();
    let start = Instant::now();
    while left() > 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "its files stay in the folder of what is on its way");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn where_a_call_goes_is_settled_when_it_ends_and_not_after_its_copy() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": "daily", "transcript": false })).unwrap();
    b.joins(T0);
    b.page_lost(T0 + 15 * 60_000);
    let told = b.told.lock().unwrap();
    let first = |kind: &str| told.iter().position(|told| told["kind"] == kind).unwrap();
    assert!(first("deliveries") < first("completed"), "the meeting may have another channel by then");
    assert!(first("deliveries") < first("words"), "the copy is made as soon as nobody has anything to write down");
}

#[test]
fn the_player_is_told_who_was_there_and_which_picture_is_a_screen() {
    let b = bench(MemoryRecordingStore::default());
    b.call();
    let say = |at: i64, event: Value| {
        b.clock.set(T0 + at);
        let mut event = event;
        event["t"] = json!(T0 + at);
        b.desk.event(Page::Own(AccountId::FIRST), serde_json::from_value(event).unwrap());
    };
    let started = |track: &str, width: u32, height: u32| {
        let what = json!({ "kind": "track_started", "track": track, "media": "camera", "mime": "video/mp4" });
        let size = json!({ "width": width, "height": height });
        Value::Object([what, size].iter().flat_map(|part| part.as_object().unwrap().clone()).collect())
    };
    let tile = |name: &str| json!({ "kind": "tile", "participant": name, "name": name });
    say(1000, tile("Você"));
    say(2000, tile("Bia"));
    say(2500, started("camera-01", 1920, 1080));
    say(2500, started("camera-02", 640, 360));
    say(3400, json!({ "kind": "tile", "participant": "Caio", "name": "Caio", "track": "camera-02" }));
    for track in ["camera-01", "camera-02"] {
        b.desk.piece(AccountId::FIRST, track, 0, b"cam");
    }
    b.desk.portrait(AccountId::FIRST, "Bia", b"\xff\xd8\xff");
    b.desk.portrait(AccountId(7), "Você", b"\xff\xd8\xff");
    say(9000, json!({ "kind": "captions", "rows": [{ "row": 1, "speaker": "Bia", "text": "Bom dia" }] }));
    say(20_000, json!({ "kind": "tile_gone", "participant": "Bia" }));
    b.page_lost(T0 + 60_000);
    let id = b.ask("recordings", Value::Null).unwrap()[0]["id"].clone();
    let opened = b.ask("recording", json!({ "id": id })).unwrap();
    assert_eq!(opened["screens"], json!(["camera-01"]));
    assert_eq!(opened["own_names"], json!(["Ana"]));
    let tiles = json!([{ "at": 2500, "tile": "camera-02", "name": "Caio" }]);
    assert_eq!(opened["recording"]["tiles"], tiles, "since the camera is there, and not since the page looked");
    let picture = format!("/recordings/{}/face-00.jpg", id.as_str().unwrap());
    let length = opened["recording"]["duration"].clone();
    assert_eq!(
        opened["faces"],
        json!([
            { "name": "Ana", "is_user": true, "here": [[0, length]], "speaks": [[0, 500]], "picture": null },
            { "name": "Bia", "is_user": false, "here": [[2000, 20_000]], "speaks": [[8000, 9500]], "picture": picture },
            { "name": "Caio", "is_user": false, "here": [[3400, length]], "speaks": [], "picture": null },
        ])
    );
}

#[test]
fn a_call_has_its_video_soon_after_it_ends() {
    let b = bench(MemoryRecordingStore::default());
    b.call();
    let id = b.ask("state", Value::Null).unwrap()["now"]["id"].clone();
    assert_eq!(b.ask("recording", json!({ "id": id })).unwrap()["video"], json!({ "is": "none" }));
    b.clock.set(T0 + 15 * 60_000);
    b.desk.page_lost(AccountId::FIRST);
    b.heard("video", |told| told["video"]["is"] == "making");
    let ready = b.heard("video", |told| told["video"]["is"] == "ready");
    assert_eq!(ready["id"], id);
    let list = b.ask("recordings", Value::Null).unwrap();
    assert_eq!([&list[0]["id"], &list[0]["video"]["is"]], [&id, &json!("ready")]);
    assert_eq!(b.ask("recording", json!({ "id": id })).unwrap()["video"]["is"], "ready");
    let place = b.ask("download", json!({ "id": id })).unwrap();
    assert_eq!(place, json!({ "path": "/downloads/google-meet-2026-12-23.mp4" }));
    b.ask("delete", json!({ "id": id })).unwrap();
    assert!(b.ask("download", json!({ "id": id })).is_err());
}

#[test]
fn a_huddle_is_among_the_recordings_by_itself_and_goes_nowhere_by_itself() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    let ids = [0, 1, 2, 5].map(|day| {
        let id = b.huddle(day);
        b.heard("saved", |told| told["id"] == id);
        b.heard("video", |told| told["id"] == id && told["video"]["is"] == "ready");
        b.heard("words", |told| told["id"] == id && told["words"]["is"] == "writing");
        b.heard("words", |told| told["id"] == id && told["words"]["is"] == "none");
        id
    });
    let list = b.ask("recordings", Value::Null).unwrap();
    let shown = |of: &Value| ["id", "code", "title", "people"].map(|what| of[what].clone());
    assert_eq!(shown(&list[3]), [json!(ids[0]), json!("slack-huddle"), json!("#deploy"), json!(["Bia"])]);
    assert_eq!([&list[3]["video"]["is"], &list[3]["words"]["is"]], ["ready", "none"]);
    let sending = b.ask("sending", Value::Null).unwrap();
    assert_eq!(sending["meetings"], json!([]), "at the same hour every day, and still no meeting that repeats");
    let choose = b.ask("choose-channel", json!({ "code": "slack-huddle", "channel": "daily", "transcript": true }));
    assert!(choose.is_err(), "no channel can be chosen for them all");
    assert_eq!(b.discord.posted.lock().unwrap().len(), 0);

    b.ask("send", json!({ "id": ids[0], "channel": "daily", "transcript": true })).unwrap();
    b.heard("deliveries", |told| told["id"] == ids[0] && told["deliveries"][0]["state"]["is"] == "sent");
    let posted = b.discord.posted.lock().unwrap();
    assert_eq!((posted.len(), posted[0].headline.as_str()), (1, "#deploy"));
    assert_eq!(posted[0].files[0].0, "deploy-2026-12-23.mp4");
}

#[test]
fn a_huddle_is_on_the_screens_while_it_goes_on_and_in_the_list_after_it() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("save-settings", json!({ "own_name": "", "record_automatically": true, "backup_folder": "/drive" })).unwrap();
    b.slack_stays(T0, T0 + 60_000, &with_bia());
    let state = b.ask("state", Value::Null).unwrap();
    assert_eq!([&state["now"]["kind"], &state["now"]["title"]], ["recording", "#deploy"]);
    assert_eq!([&state["in_call"], &state["goes_to"]], [&json!(false), &Value::Null]);
    assert_eq!(b.settings.load().unwrap().unwrap().own_name, "Davi", "as Slack calls them");
    let id = state["now"]["id"].clone();
    let during = b.ask("recording", json!({ "id": id })).unwrap();
    assert_eq!([&during["files"], &during["recording"]["tracks"]], [&json!([]), &json!([])], "one side is no sound");
    b.slack_stays(T0 + 75_000, T0 + 75_000, &Sighting::default());
    assert_eq!(b.now(), None);
    // Once as soon as its sound is there, and once with its words.
    assert!(b.heard_times("completed", 2).iter().all(|told| told["backup"] == "done"));
    let opened = b.ask("recording", json!({ "id": id })).unwrap();
    assert_eq!(opened["files"], json!([format!("/recordings/{}/sound.mp4", id.as_str().unwrap())]));
    assert_eq!([&opened["transcript"]["lines"][0]["speaker"], &opened["words"]["is"]], ["Bia", "none"]);
    b.ask("write-down", json!({ "id": id })).unwrap();
    b.heard_times("completed", 3);
    assert!(b.ask("write-down", json!({ "id": "20261223T143000Z-aaa-aaaa-aaa" })).is_err());
}

#[test]
fn the_screens_learn_who_writes_down_what_and_who_did() {
    let apple = Arc::new(MemoryTranscriber::hearing(good_morning()));
    apple.lack(1);
    let b = Found { apple: Some(apple.clone()), ..Found::default() }.open();
    let state = || b.ask("transcription", Value::Null).unwrap();
    // Every call is recorded unless the user says otherwise, so what they need is fetched at once.
    until("it is fetched", || state()["apple"]["is"] == "ready");
    let ready = json!({ "is": "ready" });
    assert_eq!(state(), json!({ "calls": "apple", "huddles": "apple", "apple": ready, "parakeet": ready }));
    let by = |id: &str| b.ask("recording", json!({ "id": id })).unwrap()["by"].clone();
    let written = |id: &str| b.heard("words", |told| told["id"] == id && told["words"]["is"] == "none");
    let huddle = b.huddle(0);
    written(&huddle);
    assert_eq!(by(&huddle), "apple");

    // Another choice counts from the next one on, and what it needs is fetched without waiting any longer.
    let choose = |scribe: &str| {
        let mut settings = b.ask("settings", Value::Null).unwrap();
        settings["transcription"] = json!(scribe);
        b.ask("save-settings", settings).unwrap();
    };
    choose("captions");
    assert_eq!([&state()["calls"], &state()["huddles"]], [&Value::Null, &json!("parakeet")]);
    let next = b.huddle(1);
    written(&next);
    assert_eq!([by(&huddle), by(&next)], ["apple", "parakeet"]);
    apple.lack(1);
    choose("apple");
    until("it is fetched at once", || state()["apple"]["is"] == "ready");
}

#[test]
fn what_calls_need_is_fetched_for_who_has_them_recorded() {
    let apple = Arc::new(MemoryTranscriber::default());
    let b = Found { apple: Some(apple.clone()), ..Found::default() }.open();
    let mut settings = b.ask("settings", Value::Null).unwrap();
    settings["record_automatically"] = json!(false);
    b.ask("save-settings", settings).unwrap();
    apple.lack(1);
    b.ask("fetch-again", Value::Null).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(apple.readiness("pt-BR"), Readiness::Lacks(Some(1)), "there is no Slack here either");
}

#[test]
fn what_can_wait_does_so_during_a_huddle() {
    let (store, mut left) = (MemoryRecordingStore::default(), Outbox::default());
    left.add(daily());
    let call = left_undone(&store, &mut left, 1);
    // Nothing is made before the huddle begins, because the tool is missing.
    let b = Found { store: Arc::new(store), maker: MemoryVideoMaker::missing(), ..Found::default() }.open();
    b.completed();
    // It is looked for, and nobody can be seen in it: it is not sure yet that it is one.
    b.slack_stays(T0, T0, &Sighting { window: None, ..with_bia() });
    b.maker.install();
    b.ask("fetch-again", Value::Null).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let video = || b.ask("recording", json!({ "id": call })).unwrap()["video"]["is"].clone();
    assert_eq!(video(), "after_the_call");
    b.slack_stays(T0 + 15_000, T0 + 15_000, &Sighting::default());
    b.heard("video", |told| told["id"] == call && told["video"]["is"] == "ready");
}

#[test]
fn what_can_wait_does_so_also_in_a_huddle_that_the_user_keeps_for_themselves() {
    let b = bench(MemoryRecordingStore::default());
    b.slack_stays(T0, T0 + 60_000, &with_bia());
    b.ask("record", json!({ "on": false })).unwrap();
    b.slack_stays(T0 + 75_000, T0 + 75_000, &with_bia());
    b.completed();
    std::thread::sleep(Duration::from_millis(100));
    let id = b.ask("recordings", Value::Null).unwrap()[0]["id"].clone();
    let opened = b.ask("recording", json!({ "id": id })).unwrap();
    assert_eq!([&opened["video"]["is"], &opened["words"]["is"]], ["after_the_call"; 2]);
    b.slack_stays(T0 + 90_000, T0 + 90_000, &Sighting::default());
    b.heard("words", |told| told["id"] == id && told["words"]["is"] == "none");
}

#[test]
fn what_the_user_asks_for_during_a_huddle_is_done_after_it() {
    let store = MemoryRecordingStore::default();
    let ended = |code: MeetingCode, hours: i64| {
        let mut recording = Recording::begin(code, String::new(), T0 - hours * 3_600_000);
        (recording.state, recording.duration, recording.seekable) = (RecordingState::Finished, 15 * 60_000, true);
        (recording.video_due, recording.words_due) = (false, false);
        store.create(&recording).unwrap();
        json!(recording.id)
    };
    let (call, huddle) = (ended(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), 3), ended(MeetingCode::huddle(), 2));
    let b = bench(store);
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    b.slack_stays(T0, T0, &with_bia());
    b.ask("send", json!({ "id": call, "channel": "daily", "transcript": false })).unwrap();
    b.ask("write-down", json!({ "id": huddle })).unwrap();
    let doing = json!({ "after_the_call": 0 });
    b.heard("deliveries", |told| told["id"] == call && told["deliveries"][0]["doing"] == doing);
    let words = json!({ "is": "after_the_call", "share": 0 });
    b.heard("words", |told| told["id"] == huddle && told["words"] == words);
    b.slack_stays(T0 + 15_000, T0 + 15_000, &Sighting::default());
    b.heard("deliveries", |told| told["id"] == call && told["deliveries"][0]["state"]["is"] == "sent");
    b.heard("words", |told| told["id"] == huddle && told["words"]["is"] == "none");
}

#[test]
fn what_the_user_records_is_a_huddle_before_that_is_sure_by_itself() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("save-settings", json!({ "own_name": "", "record_automatically": true, "backup_folder": "" })).unwrap();
    let blind = Sighting { window: None, ..with_bia() };
    let has_nothing_to_record = || b.told.lock().unwrap().iter().any(|told| told["kind"] == "no_call");
    b.slack_stays(T0, T0, &blind);
    assert_eq!(b.now(), None);
    b.desk.record(true);
    b.slack_stays(T0 + 15_000, T0 + 15_000, &blind);
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
    // The menu bar offers it also while there is one.
    b.desk.record(true);
    assert!(!has_nothing_to_record());
    b.slack_stays(T0 + 30_000, T0 + 30_000, &Sighting::default());
    b.desk.record(true);
    assert!(has_nothing_to_record());
}

#[test]
fn who_stops_before_a_huddle_is_shown_has_it_for_themselves_too() {
    let b = bench(MemoryRecordingStore::default());
    let blind = Sighting { window: None, ..with_bia() };
    b.slack_stays(T0, T0, &blind);
    b.desk.record(false);
    b.slack_stays(T0 + 15_000, T0 + 60_000, &blind);
    assert_eq!(b.now(), None);
    assert!(b.kept().is_empty());
}

#[test]
fn a_call_stays_on_the_screens_when_a_huddle_begins_beside_it() {
    let b = bench(MemoryRecordingStore::default());
    b.joins(T0);
    b.slack_stays(T0, T0 + 30_000, &with_bia());
    assert_eq!(b.now().as_deref(), Some("aaa-aaaa-aaa"));
    // What the button stops is what is shown.
    b.desk.record(false);
    b.clock.set(T0 + 40_000);
    b.desk.tick();
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
    b.desk.record(false);
    assert_eq!(b.now(), None);
    b.desk.record(true);
    b.desk.tick();
    assert_eq!(b.now().as_deref(), Some("aaa-aaaa-aaa"), "whoever is in a call means the call");
}

#[test]
fn a_name_that_a_call_told_is_not_changed_by_a_huddle() {
    let b = bench(MemoryRecordingStore::default());
    b.call();
    let known = || b.settings.load().unwrap().unwrap().own_name;
    assert_eq!(known(), "Ana");
    // Slack calls them Davi.
    b.slack_stays(T0, T0 + 30_000, &with_bia());
    assert_eq!(known(), "Ana");
}

#[test]
fn who_stopped_a_huddle_can_have_the_rest_of_it() {
    let b = bench(MemoryRecordingStore::default());
    b.slack_stays(T0, T0 + 60_000, &with_bia());
    b.desk.record(false);
    b.slack_stays(T0 + 75_000, T0 + 90_000, &with_bia());
    assert_eq!(b.now(), None, "the rest is theirs");
    b.desk.record(true);
    b.slack_stays(T0 + 105_000, T0 + 105_000, &with_bia());
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
    assert_eq!(b.kept(), ["slack-huddle"]);
}

/// Longer than anybody waits in these tests.
const PATIENCE: Duration = Duration::from_secs(5);

#[test]
fn a_window_that_closes_ends_the_call_and_leaves_the_huddle_on() {
    let b = bench(MemoryRecordingStore::default());
    b.joins(T0);
    b.slack_stays(T0, T0 + 30_000, &with_bia());
    let desk = b.desk.clone();
    let leaving = std::thread::spawn(move || desk.leave_call(PATIENCE));
    // Its page is asked for what it still has, and says meanwhile that the user is in the call.
    b.heard("saving", |_| true);
    b.piece(1);
    b.says(json!({ "kind": "presence", "t": T0 + 30_000, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true }));
    assert!(!leaving.is_finished(), "and its page stays until then");
    assert_eq!(b.kept(), [""; 0]);
    b.says(json!({ "kind": "track_ended", "t": T0 + 30_000, "track": "camera-00" }));
    leaving.join().unwrap();
    assert_eq!(b.kept(), ["aaa-aaaa-aaa"]);
    let state = b.ask("state", Value::Null).unwrap();
    assert_eq!([&state["in_call"], &b.ask("accounts", Value::Null).unwrap()["call"]], [&json!(false), &Value::Null]);
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
    // What the page said last arrives after it is gone.
    b.says(json!({ "kind": "presence", "t": T0 + 31_000, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true }));
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
}

#[test]
fn an_app_that_closes_keeps_what_there_is_of_a_huddle_and_of_a_call_whose_page_does_not_answer() {
    let b = bench(MemoryRecordingStore::default());
    b.joins(T0);
    b.slack_stays(T0 + 15_000, T0 + 30_000, &with_bia());
    let start = Instant::now();
    b.desk.close(Duration::from_millis(150));
    assert!(start.elapsed() >= Duration::from_millis(150));
    assert_eq!(b.now(), None);
    assert_eq!(b.kept(), ["slack-huddle", "aaa-aaaa-aaa"]);
    let start = Instant::now();
    b.desk.close(PATIENCE);
    assert!(start.elapsed() < PATIENCE, "nobody waits for nothing");
}

#[test]
fn it_goes_on_without_its_window_where_a_huddle_may_come() {
    let waits = |access: Option<Access>, wants: bool| {
        let huddles = MemoryHuddles::default();
        if let Some(access) = access {
            huddles.allow(access);
        }
        let b = Found { huddles, ..Found::default() }.open();
        let mut settings = b.ask("settings", Value::Null).unwrap();
        settings["huddles"] = json!(wants);
        b.ask("save-settings", settings).unwrap();
        b.desk.waits_for_huddles()
    };
    let (slack, none) = (Access { slack: true, ..Access::default() }, Access::default());
    assert!(waits(Some(slack), true));
    assert_eq!([waits(Some(slack), false), waits(Some(none), true), waits(None, true)], [false; 3]);
}

#[test]
fn there_are_no_huddles_while_the_user_wants_none() {
    let b = bench(MemoryRecordingStore::default());
    let mut settings = b.ask("settings", Value::Null).unwrap();
    assert_eq!(settings["huddles"], true);
    b.slack_stays(T0, T0 + 60_000, &with_bia());
    settings["huddles"] = json!(false);
    b.ask("save-settings", settings.clone()).unwrap();
    b.heard("saved", |_| true);
    b.slack_stays(T0 + 75_000, T0 + 90_000, &with_bia());
    assert_eq!(b.now(), None);
    settings["huddles"] = json!(true);
    b.ask("save-settings", settings).unwrap();
    b.slack_stays(T0 + 105_000, T0 + 105_000, &with_bia());
    assert_eq!(b.now().as_deref(), Some("slack-huddle"));
}

/// Slack's app is there, and the user allows some of what is needed.
fn allowed(sound: Leave) -> MemoryHuddles {
    let huddles = MemoryHuddles::default();
    huddles.allow(Access { slack: true, sound, microphone: Leave::Given, ..Access::default() });
    huddles
}

#[test]
fn a_huddle_is_looked_for_as_long_as_the_app_is_open() {
    let huddles = allowed(Leave::Given);
    huddles.show(with_bia());
    let b = Found { huddles, ..Found::default() }.open();
    b.heard("recording", |told| told["title"] == "#deploy");
    b.huddles.show(Sighting::default());
    b.clock.set(T0 + 15_000);
    b.heard("saved", |_| true);
}

#[test]
fn the_screens_learn_what_huddles_still_need() {
    let b = bench(MemoryRecordingStore::default());
    assert_eq!(b.ask("huddles", Value::Null).unwrap()["can"], false, "not on every computer");
    let (transcriber, huddles) = (Arc::new(MemoryTranscriber::default()), MemoryHuddles::default());
    transcriber.lack(672_000_000);
    huddles.allow(Access { slack: false, sound: Leave::Refused, ..Access::default() });
    let b = Found { huddles, transcriber: Some(transcriber.clone()), ..Found::default() }.open();
    let expected = json!({
        "can": true, "slack": false, "sound": "refused", "microphone": "unknown", "names": "unknown", "picture": "unknown",
        "words": { "is": "missing", "megabytes": 672 },
    });
    assert_eq!(b.ask("huddles", Value::Null).unwrap(), expected);
    for need in ["sound", "names", "microphone", "picture"] {
        b.ask("allow-huddles", json!({ "need": need })).unwrap();
    }
    assert!(b.ask("allow-huddles", json!({ "need": "screen" })).is_err());
    assert_eq!(b.huddles.asked_for(), [Need::Sound, Need::Names, Need::Microphone, Need::Picture]);
}

#[test]
fn what_huddles_need_is_fetched_for_who_has_slack_and_wants_them() {
    let fetched = |slack: bool, wants: bool| {
        let transcriber = Arc::new(MemoryTranscriber::default());
        transcriber.lack(1);
        transcriber.fail_next(Trouble::Offline);
        let huddles = MemoryHuddles::default();
        huddles.allow(Access { slack, ..Access::default() });
        let b = Found { huddles, transcriber: Some(transcriber.clone()), ..Found::default() }.open();
        let state = || b.ask("huddles", Value::Null).unwrap()["words"]["is"].clone();
        if slack {
            until("it fails once", || state() == "failed");
        }
        let mut settings = b.ask("settings", Value::Null).unwrap();
        settings["huddles"] = json!(wants);
        b.ask("save-settings", settings).unwrap();
        b.ask("fetch-again", Value::Null).unwrap();
        let start = Instant::now();
        while state() != "ready" && start.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(5));
        }
        transcriber.readiness("pt-BR") == Readiness::Ready
    };
    assert_eq!([fetched(true, true), fetched(true, false), fetched(false, true)], [true, false, false]);
}

#[test]
fn what_a_huddle_waits_for_is_fetched_also_for_who_wants_no_more_of_them() {
    let transcriber = Arc::new(MemoryTranscriber::hearing(good_morning()));
    transcriber.lack(1);
    let b = Found { transcriber: Some(transcriber.clone()), ..Found::default() }.open();
    assert!(!b.desk.waits_for_huddles());
    let id = b.huddle(0);
    until("it is fetched", || transcriber.readiness("pt-BR") == Readiness::Ready);
    b.ask("fetch-again", Value::Null).unwrap();
    b.heard("words", |told| told["id"] == id && told["words"]["is"] == "none");
}

#[test]
fn nothing_is_fetched_for_a_huddle_that_was_deleted() {
    let transcriber = Arc::new(MemoryTranscriber::hearing(good_morning()));
    transcriber.lack(1);
    transcriber.fail_next(Trouble::Offline);
    let b = Found { transcriber: Some(transcriber.clone()), ..Found::default() }.open();
    let id = b.huddle(0);
    until("it fails once", || b.ask("huddles", Value::Null).unwrap()["words"]["is"] == "failed");
    b.ask("delete", json!({ "id": id })).unwrap();
    b.ask("fetch-again", Value::Null).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(transcriber.readiness("pt-BR"), Readiness::Lacks(Some(1)));
}

/// Fetches for as long as it may, and is never done. Like the real one, which looks for room on the disk first, it begins
/// before it asks whether it may.
#[derive(Default)]
struct Endless(AtomicUsize);

impl Transcriber for Endless {
    fn readiness(&self, _: &str) -> Readiness {
        Readiness::Lacks(Some(1))
    }

    fn fetch(&self, _: &str, go_on: &dyn Fn(u32) -> bool) -> Result<(), TranscriberError> {
        loop {
            self.0.fetch_add(1, Ordering::Relaxed);
            if !go_on(1) {
                return Err(TranscriberError::Stopped);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn words(&self, _: &Recording, _: &str, _: &dyn Fn(u32) -> bool) -> Result<Speech, TranscriberError> {
        unreachable!("it never has what it needs")
    }
}

#[test]
fn the_fetching_goes_on_only_while_the_user_wants_huddles() {
    let endless = Arc::new(Endless::default());
    let fetched = || endless.0.load(Ordering::Relaxed);
    let b = Found { huddles: allowed(Leave::Given), transcriber: Some(endless.clone()), ..Found::default() }.open();
    let wants = |huddles: bool| {
        let mut settings = b.ask("settings", Value::Null).unwrap();
        settings["huddles"] = json!(huddles);
        b.ask("save-settings", settings).unwrap();
    };
    until("it began", || fetched() > 3);
    wants(false);
    until("it stops", || b.ask("huddles", Value::Null).unwrap()["words"]["is"] == "missing");
    let before = fetched();
    b.ask("fetch-again", Value::Null).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fetched(), before, "it does not even begin");
    wants(true);
    until("it goes on at once", || fetched() > before);
    // Or it would go on beside the other tests.
    wants(false);
}

/// Slack, whose devices are closed no sooner than they may be.
#[derive(Default)]
struct Slow {
    slack: MemoryHuddles,
    in_use: Mutex<()>,
    closes: AtomicUsize,
}

impl HuddleFeed for Slow {
    fn access(&self) -> Option<Access> {
        self.slack.access()
    }

    fn ask_for(&self, need: Need) {
        self.slack.ask_for(need);
    }

    fn look(&self) -> Sighting {
        self.slack.look()
    }

    fn listen(&self) {
        self.slack.listen();
    }

    fn caught(&self) -> Caught {
        self.slack.caught()
    }

    fn stop(&self) -> Caught {
        self.closes.fetch_add(1, Ordering::SeqCst);
        drop(self.in_use.lock().unwrap());
        self.slack.stop()
    }
}

#[test]
fn a_call_that_begins_does_not_wait_for_the_devices_of_a_huddle() {
    let slow = Arc::new(Slow::default());
    slow.slack.show(with_bia());
    let b = Found { slack: Some(slow.clone()), ..Found::default() }.open();
    b.desk.look_at_slack();
    let in_use = slow.in_use.lock().unwrap();
    let on_its_own = |act: fn(&Desk)| {
        let desk = b.desk.clone();
        std::thread::spawn(move || act(&desk))
    };
    let stopping = on_its_own(|desk| desk.record(false));
    until("they are being closed", || slow.closes.load(Ordering::SeqCst) > 0);
    // A screen asks how it is, and at that moment the user joins a call.
    let asking = on_its_own(|desk| {
        desk.ask("state", &Value::Null);
    });
    std::thread::sleep(Duration::from_millis(50));
    let (desk, (joined, has_joined)) = (b.desk.clone(), channel());
    let joining = std::thread::spawn(move || {
        // They stand at its door first, and what a page says comes one after the other.
        for in_call in [false, true] {
            let presence =
                json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": in_call });
            desk.event(Page::Own(AccountId::FIRST), serde_json::from_value(presence).unwrap());
        }
        joined.send(()).unwrap();
    });
    let in_time = has_joined.recv_timeout(Duration::from_secs(5));
    drop(in_use);
    for thread in [stopping, asking, joining] {
        thread.join().unwrap();
    }
    assert!(in_time.is_ok());
}

#[test]
fn a_huddle_that_the_app_was_closed_in_is_finished_when_it_opens() {
    let store = Arc::new(MemoryRecordingStore::default());
    let mut left = Recording::begin(MeetingCode::huddle(), "#deploy".into(), T0);
    left.tracks.push(Track::of_side(Side::Others, "others".into(), 100, 0));
    store.create(&left).unwrap();
    store.append_piece(&left.id, &left.tracks[0], T0 + 60_000, &[5; 12_001]).unwrap();
    let b = Found { store: store.clone(), ..Found::default() }.open();
    b.heard("words", |told| told["words"]["is"] == "writing");
    b.heard("words", |told| told["words"]["is"] == "none");
    let recording = store.load(&left.id).unwrap();
    assert_eq!((recording.duration, recording.tracks[0].file_name()), (60_000, "sound.mp4".to_string()));
    assert_eq!(store.transcript(&left.id).unwrap().lines[0].speaker, "Outros");
}

#[test]
fn what_was_left_undone_is_made_from_the_last_call_on_and_each_is_sent_as_it_is() {
    let (store, outbox, mut left) = (MemoryRecordingStore::default(), MemoryOutbox::default(), Outbox::default());
    left.add(daily());
    let calls = [1, 2, 3].map(|hours| left_undone(&store, &mut left, hours));
    outbox.save(&left).unwrap();
    let b = Found { store: Arc::new(store), outbox, ..Found::default() }.open();
    for id in &calls {
        b.heard("deliveries", |told| told["id"] == *id && told["deliveries"][0]["state"]["is"] == "sent");
    }
    let told = b.told.lock().unwrap();
    let ids = |is: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        told.iter().filter(|told| is(told)).map(|told| told["id"].clone()).collect()
    };
    let [one, two, three] = calls;
    let from_the_last = [three, two, one];
    assert_eq!(ids(&|told| told["video"]["share"] == 50), from_the_last);
    assert_eq!(ids(&|told| told["deliveries"][0]["state"]["is"] == "sent"), from_the_last, "each as soon as it can");
    let made_again = |told: &Value| told["deliveries"][0]["doing"]["making"].as_u64().is_some_and(|share| share > 0);
    assert_eq!(ids(&made_again), Vec::<Value>::new());
}

#[test]
fn a_huddle_that_is_sent_has_its_video_before_the_calls() {
    let store = MemoryRecordingStore::default();
    let ended = |code: MeetingCode, hours: i64| {
        let mut call = Recording::begin(code, String::new(), T0 + hours * 3_600_000);
        (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * 60_000, true);
        // The huddle has its words already, or its video would wait for them.
        call.words_due = false;
        store.create(&call).unwrap();
        json!(call.id)
    };
    let huddle = ended(MeetingCode::huddle(), 0);
    let [older, newer] = [1, 2].map(|hours| ended(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), hours));
    // Nothing is made before the huddle is sent, because the tool is missing.
    let b = Found { store: Arc::new(store), maker: MemoryVideoMaker::missing(), ..Found::default() }.open();
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    let send = |id: &Value, to: &str| b.ask("send", json!({ "id": id, "channel": to, "transcript": false }));
    assert!(send(&huddle, "daily").is_ok() && send(&newer, "nowhere").is_err());
    b.maker.install();
    b.ask("fetch-again", Value::Null).unwrap();
    b.heard("video", |told| told["id"] == older && told["video"]["is"] == "ready");
    let told = b.told.lock().unwrap();
    let made: Vec<_> = told.iter().filter(|told| told["video"]["share"] == 50).map(|told| &told["id"]).collect();
    assert_eq!(made, [&huddle, &newer, &older]);
}

#[test]
fn a_huddle_has_its_words_before_its_video_and_before_it_is_sent() {
    let done = |video_due: bool| {
        let (store, outbox, mut left) = (MemoryRecordingStore::default(), MemoryOutbox::default(), Outbox::default());
        let mut huddle = Recording::begin(MeetingCode::huddle(), String::new(), T0);
        (huddle.state, huddle.duration, huddle.seekable) = (RecordingState::Finished, 15 * 60_000, true);
        huddle.video_due = video_due;
        store.create(&huddle).unwrap();
        left.add(daily());
        assert!(left.ask(&huddle.id, &ChannelId("daily".into()), true, T0));
        outbox.save(&left).unwrap();
        let b = Found { store: Arc::new(store), outbox, ..Found::default() }.open();
        let is_sent = |told: &Value| told["deliveries"][0]["state"]["is"] == "sent";
        b.heard("deliveries", is_sent);
        let is_done = |told: &&Value| told["words"]["is"] == "none" || told["video"]["is"] == "ready" || is_sent(told);
        let told = b.told.lock().unwrap();
        told.iter().filter(is_done).map(|told| told["kind"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(done(true), ["words", "video", "deliveries"]);
    assert_eq!(done(false), ["words", "deliveries"], "and with no video to wait for");
}

/// Has no video to make, and counts how often it is told which ones to keep: once in each round of the work.
#[derive(Default)]
struct Rounds {
    count: AtomicUsize,
    /// Whoever has this has the work in hand.
    work: Mutex<()>,
}

impl VideoMaker for Rounds {
    fn can_make(&self) -> bool {
        true
    }

    fn make(&self, _: &VideoOrder, _: &dyn Fn(u32) -> bool) -> Result<Made, VideoError> {
        unreachable!("there is none to make")
    }

    fn keep_only(&self, _: &[RecordingId]) {
        drop(self.work.lock().unwrap());
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn many_recordings_that_are_done_are_one_round_of_the_work() {
    let store = MemoryRecordingStore::default();
    for hours in 0..30 {
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        let mut call = Recording::begin(code, String::new(), T0 + hours * 3_600_000);
        (call.state, call.seekable, call.video_due) = (RecordingState::Finished, true, false);
        store.create(&call).unwrap();
    }
    let maker = Arc::new(Rounds::default());
    let b = Found { store: Arc::new(store), other_maker: Some(maker.clone()), ..Found::default() }.open();
    b.heard_times("completed", 30);
    // The work has to wait, while all of them are gone over once more.
    let in_hand = maker.work.lock().unwrap();
    b.desk.complete_all();
    b.heard_times("completed", 60);
    let before = maker.count.load(Ordering::Relaxed);
    let rounds = || maker.count.load(Ordering::Relaxed) - before;
    drop(in_hand);
    until("there is one", || rounds() > 0);
    std::thread::sleep(Duration::from_millis(100));
    assert!(rounds() < 5, "{}", rounds());
}

/// Has the files of a recording in hand until it is let go.
struct Busy(Arc<Mutex<()>>);

impl MediaFinisher for Busy {
    fn finish(&self, _: &RecordingId, _: &Track) -> Result<(), StorageError> {
        drop(self.0.lock().unwrap());
        Ok(())
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        drop(self.0.lock().unwrap());
        Ok(recording.tracks[0].clone())
    }
}

#[test]
fn the_files_of_an_older_recording_keep_no_video_and_no_words_waiting() {
    let store = MemoryRecordingStore::default();
    let ended = |code: MeetingCode, hours: i64, seekable| {
        let mut recording = Recording::begin(code, "Daily".into(), T0 + hours * 3_600_000);
        (recording.state, recording.seekable) = (RecordingState::Finished, seekable);
        (recording.duration, recording.video_due) = (15 * 60_000, true);
        let (name, media, mime) = ("sound".into(), TrackMedia::Sound, "audio/mp4".into());
        recording.tracks.push(Track { name, media, mime, offset: 0, width: 0, height: 0, bytes: 1, end: 1 });
        store.create(&recording).unwrap();
        json!(recording.id)
    };
    let call = || MeetingCode::parse("aaa-aaaa-aaa").unwrap();
    let (older, newer) = (ended(call(), 0, false), ended(call(), 1, true));
    let huddle = ended(MeetingCode::huddle(), 2, true);
    let files = Arc::new(Mutex::new(()));
    let in_hand = files.lock().unwrap();
    let finisher: Option<Arc<dyn MediaFinisher>> = Some(Arc::new(Busy(files.clone())));
    let b = Found { store: Arc::new(store), finisher, ..Found::default() }.open();
    let ready = |id: &Value| b.heard("video", |told| told["id"] == *id && told["video"]["is"] == "ready");
    ready(&newer);
    b.heard("words", |told| told["id"] == huddle && told["words"]["is"] == "none");
    assert!(!b.told.lock().unwrap().iter().any(|told| told["kind"] == "completed"));
    drop(in_hand);
    ready(&older);
}

/// A computer without the tool that puts two sides together.
struct NoTool;

impl MediaFinisher for NoTool {
    fn finish(&self, _: &RecordingId, _: &Track) -> Result<(), StorageError> {
        Err(StorageError::Broken("there is no ffmpeg".into()))
    }

    fn join(&self, _: &Recording) -> Result<Track, StorageError> {
        Err(StorageError::Broken("there is no ffmpeg".into()))
    }
}

#[test]
fn a_huddle_that_is_sent_waits_for_its_sound_only_where_something_can_make_it() {
    let sent = |finisher: Arc<dyn MediaFinisher>, maker: MemoryVideoMaker| {
        let (outbox, mut channels) = (MemoryOutbox::default(), Outbox::default());
        channels.add(daily());
        outbox.save(&channels).unwrap();
        let b = Found { finisher: Some(finisher), maker, outbox, ..Found::default() }.open();
        let id = b.huddle(0);
        b.ask("send", json!({ "id": id, "channel": "daily", "transcript": true })).unwrap();
        let start = Instant::now();
        loop {
            let state = b.ask("recording", json!({ "id": id })).unwrap()["deliveries"][0]["state"].clone();
            if state["is"] != "waiting" || start.elapsed() > Duration::from_millis(300) {
                return state;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    assert_eq!(
        sent(Arc::new(NoTool), MemoryVideoMaker::missing()),
        json!({ "is": "failed", "why": { "kind": "no_tool" } })
    );
    let files = Arc::new(Mutex::new(()));
    let in_hand = files.lock().unwrap();
    assert_eq!(sent(Arc::new(Busy(files.clone())), MemoryVideoMaker::default())["is"], "waiting");
    drop(in_hand);
}

#[test]
fn a_huddle_waits_for_its_video_and_its_words_from_the_moment_it_is_over() {
    let files = Arc::new(Mutex::new(()));
    let in_hand = files.lock().unwrap();
    let b = Found { finisher: Some(Arc::new(Busy(files.clone()))), ..Found::default() }.open();
    let id = b.huddle(0);
    // Its two sides are not one sound yet.
    for what in ["video", "words"] {
        b.heard(what, |told| told["id"] == id && told[what]["is"] == "waiting");
    }
    drop(in_hand);
}

#[test]
fn a_huddle_that_found_no_room_in_the_list_gets_its_video_and_its_words_when_there_is_some() {
    let b = bench(MemoryRecordingStore::default());
    b.slack_stays(T0, T0 + 60_000, &with_bia());
    b.catalog.set_full(true);
    b.slack_stays(T0 + 75_000, T0 + 75_000, &Sighting::default());
    assert_eq!(b.kept(), [""; 0]);
    b.catalog.set_full(false);
    // The app goes over all of them every ten minutes.
    b.desk.complete_all();
    b.heard("video", |told| told["video"]["is"] == "ready");
    b.heard("words", |told| told["words"]["is"] == "none");
    assert_eq!(b.kept(), ["slack-huddle"]);
}

#[test]
fn nobody_hears_of_the_copy_of_a_huddle_that_was_deleted_while_its_sound_was_made() {
    let files = Arc::new(Mutex::new(()));
    let in_hand = files.lock().unwrap();
    let b = Found { finisher: Some(Arc::new(Busy(files.clone()))), ..Found::default() }.open();
    let id = b.huddle(0);
    b.ask("delete", json!({ "id": id })).unwrap();
    drop(in_hand);
    // The next one is looked at after it.
    b.joins(T0 + 24 * 3_600_000);
    b.page_lost(T0 + 24 * 3_600_000 + 60_000);
    let told = b.told.lock().unwrap();
    assert!(!told.iter().any(|told| told["kind"] == "completed" && told["id"] == id));
}

#[test]
fn a_video_is_not_made_beside_a_call() {
    let b = bench(MemoryRecordingStore::default());
    b.joins(T0);
    // They stop the recording, and stay in the call.
    b.clock.set(T0 + 15 * 60_000);
    b.desk.record(false);
    b.clock.set(T0 + 15 * 60_000 + 10_000);
    b.desk.tick();
    b.completed();
    let id = b.ask("recordings", Value::Null).unwrap()[0]["id"].clone();
    std::thread::sleep(Duration::from_millis(100));
    let video = || b.ask("recording", json!({ "id": id })).unwrap()["video"]["is"].clone();
    assert_eq!(video(), "after_the_call");
    b.desk.page_lost(AccountId::FIRST);
    b.heard("video", |told| told["video"]["is"] == "ready");
    assert_eq!(video(), "ready");
}

#[test]
fn the_app_speaks_the_computers_language_until_the_user_chooses() {
    let b = bench(MemoryRecordingStore::default());
    assert_eq!(b.ask("language", Value::Null).unwrap(), "pt-BR");
    let mut settings = b.ask("settings", Value::Null).unwrap();
    assert_eq!([&settings["language"], &settings["caption_language"]], [&Value::Null, &json!("es-MX")]);
    settings["language"] = json!("en");
    b.ask("save-settings", settings).unwrap();
    assert_eq!(b.ask("language", Value::Null).unwrap(), "en");
    assert_eq!(b.desk.language(), Language::English);
    assert_eq!(b.settings.load().unwrap().unwrap().caption_language, "es-MX", "and what the call hears stays");
}

#[test]
fn a_call_that_is_kept_here_stays_here_when_its_page_is_loaded_again() {
    const MINUTE: i64 = 60_000;
    let b = bench(MemoryRecordingStore::default());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": "daily", "transcript": false })).unwrap();
    let goes_to = || b.ask("state", Value::Null).unwrap()["goes_to"]["channel"]["name"].clone();
    b.joins(T0);
    let first = b.ask("state", Value::Null).unwrap()["now"]["id"].clone();
    b.ask("hold", json!({ "id": first, "channel": "daily" })).unwrap();
    b.page_lost(T0 + 5 * MINUTE);
    b.joins(T0 + 5 * MINUTE + 3000);
    assert_ne!(b.ask("state", Value::Null).unwrap()["now"]["id"], first);
    assert_eq!(goes_to(), Value::Null, "the user said so of this call");
    b.page_lost(T0 + 20 * MINUTE);

    // The next day's is another call.
    b.joins(T0 + 24 * 60 * MINUTE);
    assert_eq!(goes_to(), "Daily");
    b.page_lost(T0 + (24 * 60 + 15) * MINUTE);
    b.heard("deliveries", |told| told["deliveries"][0]["state"]["is"] == "sent");
    assert_eq!(b.discord.posted.lock().unwrap().len(), 1);
}

#[test]
fn a_call_is_told_to_the_screens_and_ends_in_the_list() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("save-settings", json!({ "own_name": "", "record_automatically": true, "backup_folder": "/drive" })).unwrap();
    assert_eq!(b.ask("connect-agenda", Value::Null).unwrap()["meetings"][0]["title"], "Weekly");
    b.call();
    assert_eq!(b.ask("state", Value::Null).unwrap()["now"]["kind"], "recording");
    b.desk.page_lost(AccountId::FIRST);
    assert_eq!(b.completed()["backup"], "done");
    let list = b.ask("recordings", Value::Null).unwrap();
    assert_eq!(list[0]["title"], "Weekly");
    let id = list[0]["id"].clone();
    assert_eq!(list[0]["cover"], json!(format!("/recordings/{}/camera-00.mp4", id.as_str().unwrap())));
    let opened = b.ask("recording", json!({ "id": id })).unwrap();
    assert_eq!(opened["transcript"]["lines"][0]["speaker"], "Ana");
    assert_eq!(opened["files"].as_array().unwrap().len(), 1);
    assert_eq!(opened["folder"], json!(format!("/recordings/{}", id.as_str().unwrap())));
    assert_eq!(b.ask("search", json!({ "text": "orcamento" })).unwrap()[0]["id"], id);
    b.ask("rename", json!({ "id": id, "title": "Planning" })).unwrap();
    assert_eq!(b.ask("recordings", Value::Null).unwrap()[0]["title"], "Planning");
    let copied = b.ask("text", json!({ "id": id })).unwrap();
    assert!(copied.as_str().is_some_and(|all| all.starts_with("# Planning\n") && all.contains("**Ana**")), "{copied}");
    assert_eq!(b.settings.load().unwrap().unwrap().own_name, "Ana", "the name the page gave is kept");
    b.ask("delete", json!({ "id": id })).unwrap();
    assert_eq!(b.ask("recordings", Value::Null).unwrap(), json!([]));
    assert_ne!(b.ask("disconnect-agenda", Value::Null).unwrap()["from"], "calendar");
    b.ask("page-for-key", json!({ "service": "slack" })).unwrap();
    assert!(b.told.lock().unwrap().iter().any(|what| what["shown"].is_string()));
}

#[test]
fn what_stands_for_a_recording_is_a_camera_or_a_huddles_window() {
    let cover = |media: &[TrackMedia]| {
        let store = MemoryRecordingStore::default();
        let mut one = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Weekly".into(), T0);
        one.state = RecordingState::Finished;
        let size = Size { width: 1280, height: 720 };
        let track = |media: &TrackMedia| Track {
            media: *media,
            bytes: 1,
            ..Track::of_window(format!("{media:?}").to_lowercase(), size, 0)
        };
        one.tracks = media.iter().map(track).collect();
        store.create(&one).unwrap();
        let list = bench(store).ask("recordings", Value::Null).unwrap();
        list[0]["cover"].as_str().map(|path| path.rsplit('/').next().unwrap().to_string())
    };
    use TrackMedia::{Camera, OwnCamera, Sound};
    assert_eq!(cover(&[Sound]), None);
    assert_eq!(cover(&[Sound, OwnCamera, Camera]).as_deref(), Some("camera.mp4"), "somebody else's, when there is one");
    assert_eq!(cover(&[Sound, OwnCamera]).as_deref(), Some("owncamera.mp4"));
    assert_eq!(cover(&[Sound, TrackMedia::Window]).as_deref(), Some("window.mp4"));
}

#[test]
fn what_is_copied_has_the_name_that_the_user_goes_by_now() {
    let store = MemoryRecordingStore::default();
    let mut old = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Weekly".into(), T0);
    old.state = RecordingState::Finished;
    store.create(&old).unwrap();
    let line = Line { start: 0, end: 900, speaker: "You".into(), is_self: true, text: "Oi.".into() };
    store.save_transcript(&old.id, &Transcript { lines: vec![line] }).unwrap();
    let b = bench(store);
    b.ask("save-settings", json!({ "own_name": "Davi", "record_automatically": true, "backup_folder": "" })).unwrap();
    let copied = b.ask("text", json!({ "id": old.id })).unwrap();
    assert!(copied.as_str().is_some_and(|all| all.contains("**Davi**")), "{copied}");
}

#[test]
fn what_a_crash_left_is_there_when_the_desk_opens() {
    let store = MemoryRecordingStore::default();
    let left = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Cut".into(), T0);
    let mut older = Recording::begin(MeetingCode::parse("bbb-bbbb-bbb").unwrap(), "Whole".into(), T0 - 9000);
    older.state = RecordingState::Finished;
    store.create(&left).unwrap();
    store.create(&older).unwrap();
    let list = bench(store).ask("recordings", Value::Null).unwrap();
    assert_eq!([&list[0]["title"], &list[1]["title"]], ["Cut", "Whole"]);
}

#[test]
fn without_a_calendar_the_agenda_is_what_meets_page_shows() {
    let b = bench(MemoryRecordingStore::default());
    let meeting =
        json!({ "title": "Planning", "start": T0, "end": T0 + 1, "code": null, "card": "abc_20261223T143000Z" });
    let coded = json!({ "title": "Daily", "start": T0, "end": T0 + 1, "code": "aaa-aaaa-aaa", "card": null });
    let seen = json!({ "kind": "agenda", "t": T0, "meetings": [meeting, coded] });
    b.says(seen.clone());
    assert!(b.told.lock().unwrap().contains(&json!({ "kind": "agenda" })));
    let agenda = b.ask("agenda", Value::Null).unwrap();
    assert_eq!([&agenda["state"], &agenda["from"], &agenda["at"]], [&json!("read"), &json!("meet"), &json!(T0)]);
    assert_eq!(agenda["can_connect"], true);
    assert_eq!(agenda["meetings"][0]["ways"], json!([{ "account": 1, "card": "abc_20261223T143000Z" }]));
    b.call();
    assert_eq!(b.ask("state", Value::Null).unwrap()["now"]["title"], "Daily", "it names the recording");

    b.ask("connect-agenda", Value::Null).unwrap();
    b.says(seen);
    let agenda = b.ask("agenda", Value::Null).unwrap();
    assert_eq!([&agenda["from"], &agenda["meetings"][0]["title"]], ["calendar", "Weekly"], "a calendar knows more");
    assert_eq!(agenda["meetings"][0]["ways"], json!([{ "account": 1, "card": null }]), "and not whose meeting it is");
    assert_eq!(agenda["meetings"].as_array().unwrap().len(), 1, "with one account the calendar has it all");
}

#[test]
fn a_calendar_is_of_one_account_and_the_others_meetings_are_beside_it() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("connect-agenda", Value::Null).unwrap();
    b.ask("connect-account", Value::Null).unwrap();
    let is = |name: &str| json!({ "kind": "account", "t": T0, "name": name, "address": format!("{name}@example.com") });
    let work = AccountId(2);
    b.desk.event(Page::SignIn(work), serde_json::from_value(is("work")).unwrap());
    let early = json!({ "title": "Standup", "start": T0 - 9, "end": T0 - 1, "code": null, "card": "s_1" });
    let seen = json!({ "kind": "agenda", "t": T0, "meetings": [early] });
    b.desk.event(Page::Own(work), serde_json::from_value(seen).unwrap());
    let agenda = b.ask("agenda", Value::Null).unwrap();
    let day: Vec<_> = agenda["meetings"].as_array().unwrap().iter().map(|m| (&m["title"], &m["ways"])).collect();
    assert_eq!(day, [(&json!("Standup"), &json!([{ "account": 2, "card": "s_1" }])), (&json!("Weekly"), &json!([]))]);
}

#[test]
fn a_call_keeps_the_name_that_its_account_has_in_meet() {
    let b = bench(MemoryRecordingStore::default());
    let is = |name: &str| json!({ "kind": "account", "t": T0, "name": name, "address": format!("{name}@example.com") });
    b.says(is("Ana"));
    b.ask("connect-account", Value::Null).unwrap();
    let work = AccountId(2);
    b.desk.event(Page::SignIn(work), serde_json::from_value(is("Ana Lima")).unwrap());
    b.ask("open", json!({ "link": "aaa-aaaa-aaa", "account": 2 })).unwrap();
    let call = json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true });
    b.desk.event(Page::Own(work), serde_json::from_value(call).unwrap());
    let id = b.ask("state", Value::Null).unwrap()["now"]["id"].clone();
    assert_eq!(b.ask("recording", json!({ "id": id })).unwrap()["own_names"], json!(["Ana", "Ana Lima"]));
}

#[test]
fn whoever_removes_the_last_account_leaves_no_calendar_behind() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("connect-agenda", Value::Null).unwrap();
    b.call();
    assert!(b.ask("remove-account", json!({ "account": 1 })).is_err(), "a call is on");
    b.page_lost(T0 + 60_000);
    b.clock.set(T0 + 120_000);
    b.desk.tick();
    b.ask("remove-account", json!({ "account": 1 })).unwrap();
    assert_eq!(b.ask("agenda", Value::Null).unwrap(), json!({ "state": "not_connected", "can_connect": true }));
    assert_eq!(b.ask("recordings", Value::Null).unwrap().as_array().unwrap().len(), 1, "its recordings stay");
}

#[test]
fn a_name_that_is_not_a_recording_is_refused() {
    let b = bench(MemoryRecordingStore::default());
    for id in ["../../etc", "", "20261223T143000Z-abc-defg-hij/.."] {
        assert_eq!(b.ask("recording", json!({ "id": id })), Err("that is not a recording".into()));
    }
    assert!(b.desk.ask("tab", &Value::Null).is_none(), "the window's own questions are not the desk's");
}
