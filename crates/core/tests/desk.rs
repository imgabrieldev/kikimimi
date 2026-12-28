//! The questions of the app's screens, over the in-memory adapters.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::MemoryAccounts;
use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::downloads::MemoryDownloads;
use recorder_core::adapters::driven::huddle_log::MemoryHuddleLog;
use recorder_core::adapters::driven::huddle_recorder::memory::MemoryHuddles;
use recorder_core::adapters::driven::media_finisher::LeaveAsRecorded;
use recorder_core::adapters::driven::meeting_feed::MemoryFeed;
use recorder_core::adapters::driven::messenger::memory::MemoryMessenger;
use recorder_core::adapters::driven::outbox_store::MemoryOutbox;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::MemorySettings;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::adapters::driving::desk::{Desk, DeskPorts};
use recorder_core::domain::account::AccountId;
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::huddle::{Huddle, Said, Voice};
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Outbox, Secret, Service, Trouble};
use recorder_core::domain::pages::Page;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::ports::driven::huddle_recorder::Readiness;
use recorder_core::ports::driven::media_finisher::MediaFinisher;
use recorder_core::ports::driven::outbox_store::OutboxStore;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::settings_store::SettingsStore;
use recorder_core::ports::driven::StorageError;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;

struct Bench {
    desk: Arc<Desk>,
    told: Arc<Mutex<Vec<Value>>>,
    settings: Arc<MemorySettings>,
    clock: Arc<ManualClock>,
    discord: Arc<MemoryMessenger>,
    maker: Arc<MemoryVideoMaker>,
    huddles: Arc<MemoryHuddles>,
    /// The addresses that were opened outside the app.
    shown: Arc<Mutex<Vec<String>>>,
}

fn bench(store: MemoryRecordingStore) -> Bench {
    opened(store, MemoryOutbox::default(), Arc::new(LeaveAsRecorded), MemoryHuddles::default())
}

fn opened(
    store: MemoryRecordingStore,
    outbox: MemoryOutbox,
    finisher: Arc<dyn MediaFinisher>,
    huddles: MemoryHuddles,
) -> Bench {
    opened_with(store, outbox, finisher, huddles, MemoryVideoMaker::default())
}

fn opened_with(
    store: MemoryRecordingStore,
    outbox: MemoryOutbox,
    finisher: Arc<dyn MediaFinisher>,
    huddles: MemoryHuddles,
    maker: MemoryVideoMaker,
) -> Bench {
    let told = Arc::new(Mutex::new(Vec::new()));
    let (telling, settings) = (told.clone(), Arc::new(MemorySettings::default()));
    let shown = Arc::new(Mutex::new(Vec::new()));
    let showing = shown.clone();
    let clock = Arc::new(ManualClock::at(T0));
    let discord = Arc::new(MemoryMessenger::with("a webhook", vec![daily()]));
    let (maker, huddles) = (Arc::new(maker), Arc::new(huddles));
    let meeting = ScheduledMeeting {
        title: "Weekly".into(),
        start: T0,
        end: T0 + 1,
        code: MeetingCode::parse("aaa-aaaa-aaa"),
        people: vec![],
        card: None,
    };
    let desk = Desk::open(DeskPorts {
        store: Arc::new(store),
        catalog: Arc::new(MemoryCatalog::default()),
        feed: Arc::new(MemoryFeed::default()),
        clock: clock.clone(),
        finisher,
        schedule: Arc::new(MemorySchedule::with(vec![meeting])),
        accounts: Arc::new(MemoryAccounts::default()),
        pages: Arc::new(MemoryPages::default()),
        settings: settings.clone(),
        outbox: Arc::new(outbox),
        maker: maker.clone(),
        downloads: Arc::new(MemoryDownloads::default()),
        huddles: huddles.clone(),
        huddle_log: Arc::new(MemoryHuddleLog::default()),
        language: Language::Portuguese,
        spoken: "es-MX",
        discord: discord.clone(),
        slack: Arc::new(MemoryMessenger::default()),
        backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
        show: Box::new(move |address| showing.lock().unwrap().push(address.to_string())),
        tell: Arc::new(move |what| telling.lock().unwrap().push(what)),
        recordings: "/recordings".into(),
    });
    let desk = desk.unwrap();
    // The first account's page has come.
    desk.page_lost(AccountId::FIRST);
    Bench { desk, told, settings, clock, discord, maker, huddles, shown }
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

/// What another program recorded in the daily's hour, some days later, and what it goes by here.
fn heard_on(day: i64) -> (Huddle, String) {
    let bia = Said { start: 0, end: 900, by: Voice::Other(Some("Bia".into())), text: "Bom dia.".into() };
    let started_at = T0 + day * 24 * 3_600_000;
    let huddle = Huddle { started_at, length: 15 * 60_000, said: vec![bia], ..Huddle::default() };
    (huddle, format!("202612{}T143000Z-slack-huddle", 23 + day))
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

    /// Another program has finished recording a huddle.
    fn huddle_ended(&self, day: i64) -> String {
        let (huddle, id) = heard_on(day);
        self.huddles.finish(&id, huddle);
        self.ask("bring-huddles", Value::Null).unwrap();
        id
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

    fn heard_times(&self, kind: &str, times: usize) {
        let start = Instant::now();
        while self.told.lock().unwrap().iter().filter(|told| told["kind"] == kind).count() < times {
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
        let id = b.huddle_ended(day);
        b.heard("huddle", |told| told["id"] == id);
        b.heard("video", |told| told["id"] == id && told["video"]["is"] == "ready");
        b.heard("completed", |told| told["id"] == id);
        id
    });
    let at = |kind: &str| b.told.lock().unwrap().iter().position(|told| told["kind"] == kind && told["id"] == ids[0]);
    assert!(at("huddle") < at("video") && at("video") < at("completed"), "its video does not wait for its copy");
    let list = b.ask("recordings", Value::Null).unwrap();
    let shown = |of: &Value| [of["id"].clone(), of["code"].clone(), of["title"].clone(), of["video"]["is"].clone()];
    assert_eq!(shown(&list[3]), [json!(ids[0]), json!("slack-huddle"), json!(""), json!("ready")]);
    let sending = b.ask("sending", Value::Null).unwrap();
    assert_eq!(sending["meetings"], json!([]), "at the same hour every day, and still no meeting that repeats");
    let choose = b.ask("choose-channel", json!({ "code": "slack-huddle", "channel": "daily", "transcript": true }));
    assert!(choose.is_err(), "no channel can be chosen for them all");
    assert_eq!(b.discord.posted.lock().unwrap().len(), 0);

    b.ask("send", json!({ "id": ids[0], "channel": "daily", "transcript": true })).unwrap();
    b.heard("deliveries", |told| told["id"] == ids[0] && told["deliveries"][0]["state"]["is"] == "sent");
    let posted = b.discord.posted.lock().unwrap();
    assert_eq!((posted.len(), posted[0].headline.as_str()), (1, "Slack huddle"));
    assert_eq!(posted[0].files[0].0, "slack-huddle-2026-12-23.mp4");
}

#[test]
fn a_huddle_waits_for_the_call_that_is_on() {
    let b = bench(MemoryRecordingStore::default());
    b.joins(T0);
    let id = b.huddle_ended(1);
    std::thread::sleep(Duration::from_millis(100));
    let came = || b.told.lock().unwrap().iter().any(|told| told["kind"] == "huddle");
    assert!(!came());
    // They stop the recording, and stay in the call.
    b.desk.record(false);
    b.ask("bring-huddles", Value::Null).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(!came(), "the call goes on");
    b.desk.page_lost(AccountId::FIRST);
    b.heard("huddle", |told| told["id"] == id);
}

#[test]
fn huddles_stay_out_while_the_user_wants_none() {
    let b = bench(MemoryRecordingStore::default());
    let mut settings = b.ask("settings", Value::Null).unwrap();
    assert_eq!(settings["huddles"], true);
    settings["huddles"] = json!(false);
    b.ask("save-settings", settings.clone()).unwrap();
    let id = b.huddle_ended(0);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(b.ask("recordings", Value::Null).unwrap(), json!([]));
    settings["huddles"] = json!(true);
    b.ask("save-settings", settings).unwrap();
    b.heard("huddle", |told| told["id"] == id);
}

#[test]
fn a_huddle_that_was_cut_while_it_came_in_comes_in_again() {
    let store = MemoryRecordingStore::default();
    store.create(&Recording::begin(MeetingCode::huddle(), String::new(), T0)).unwrap();
    let b = bench(store);
    assert_eq!(b.ask("recordings", Value::Null).unwrap(), json!([]), "half of one is none");
    let id = b.huddle_ended(0);
    b.heard("huddle", |told| told["id"] == id);
    assert_eq!(b.ask("recordings", Value::Null).unwrap()[0]["people"], json!(["Bia"]));
}

#[test]
fn the_screens_learn_how_far_huddles_are_and_where_their_recorder_is() {
    let b = bench(MemoryRecordingStore::default());
    b.huddles.set(Readiness { there: true, open: true, records: true, stuck: 2, ..Readiness::default() });
    b.huddles.fail_next(Trouble::NoTool);
    b.huddle_ended(0);
    until("it fails", || b.ask("huddles", Value::Null).unwrap()["failed"] == 1);
    b.heard("huddles", |_| true);
    let state = b.ask("huddles", Value::Null).unwrap();
    assert_eq!([&state["records"], &state["ends"], &state["stuck"]], [&json!(true), &json!(false), &json!(2)]);
    assert_eq!([&state["failed"], &state["why"]["kind"]], [&json!(1), &json!("no_tool")]);
    b.ask("get-hex", Value::Null).unwrap();
    assert_eq!(*b.shown.lock().unwrap(), ["https://github.com/anomalyco/hex/releases/latest"]);
    b.ask("bring-huddles", Value::Null).unwrap();
    b.heard("huddle", |_| true);
}

#[test]
fn what_was_left_undone_is_made_from_the_last_call_on_and_each_is_sent_as_it_is() {
    let (store, outbox, mut left) = (MemoryRecordingStore::default(), MemoryOutbox::default(), Outbox::default());
    left.add(daily());
    let calls = [1, 2, 3].map(|hours| left_undone(&store, &mut left, hours));
    outbox.save(&left).unwrap();
    let b = opened(store, outbox, Arc::new(LeaveAsRecorded), MemoryHuddles::default());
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
fn no_call_waits_for_the_huddles() {
    let (store, outbox, mut left) = (MemoryRecordingStore::default(), MemoryOutbox::default(), Outbox::default());
    left.add(daily());
    let [older, newer] = [1, 2].map(|hours| left_undone(&store, &mut left, hours));
    outbox.save(&left).unwrap();
    let huddles = MemoryHuddles::default();
    let [first, second] = [1, 2].map(|day| {
        let (huddle, id) = heard_on(day);
        huddles.finish(&id, huddle);
        json!(id)
    });
    let b = opened(store, outbox, Arc::new(LeaveAsRecorded), huddles);
    b.heard("video", |told| told["id"] == second && told["video"]["is"] == "ready");
    let told = b.told.lock().unwrap();
    let made: Vec<_> = told.iter().filter(|told| told["video"]["share"] == 50).map(|told| &told["id"]).collect();
    assert_eq!(made, [&newer, &older, &first, &second], "the calls, and then the huddles as they came in");
    let sent = told.iter().position(|told| told["id"] == newer && told["deliveries"][0]["state"]["is"] == "sent");
    let came = told.iter().position(|told| told["kind"] == "huddle");
    assert!(sent.unwrap() < came.unwrap(), "somebody waits for the call");
}

#[test]
fn a_huddle_that_is_sent_has_its_video_before_the_calls() {
    let store = MemoryRecordingStore::default();
    let ended = |code: MeetingCode, hours: i64| {
        let mut call = Recording::begin(code, String::new(), T0 + hours * 3_600_000);
        (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * 60_000, true);
        store.create(&call).unwrap();
        json!(call.id)
    };
    let huddle = ended(MeetingCode::huddle(), 0);
    let [older, newer] = [1, 2].map(|hours| ended(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), hours));
    let (nothing, none) = (MemoryOutbox::default(), MemoryHuddles::default());
    // Nothing is made before the huddle is sent, because the tool is missing.
    let b = opened_with(store, nothing, Arc::new(LeaveAsRecorded), none, MemoryVideoMaker::missing());
    b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })).unwrap();
    b.ask("add-channel", json!({ "id": "daily" })).unwrap();
    let send = |id: &Value, to: &str| b.ask("send", json!({ "id": id, "channel": to, "transcript": false }));
    assert!(send(&huddle, "daily").is_ok() && send(&newer, "nowhere").is_err());
    b.maker.install();
    b.ask("bring-huddles", Value::Null).unwrap();
    b.heard("video", |told| told["id"] == older && told["video"]["is"] == "ready");
    let told = b.told.lock().unwrap();
    let made: Vec<_> = told.iter().filter(|told| told["video"]["share"] == 50).map(|told| &told["id"]).collect();
    assert_eq!(made, [&huddle, &newer, &older]);
}

#[test]
fn many_recordings_that_are_done_are_one_look_at_the_huddles() {
    let store = MemoryRecordingStore::default();
    for hours in 0..30 {
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        let mut call = Recording::begin(code, String::new(), T0 + hours * 3_600_000);
        (call.state, call.seekable, call.video_due) = (RecordingState::Finished, true, false);
        store.create(&call).unwrap();
    }
    let b = bench(store);
    b.heard_times("completed", 30);
    // Whoever makes the videos has to wait, while all of them are gone over once more.
    let in_hand = b.maker.made.lock().unwrap();
    b.desk.complete_all();
    b.heard_times("completed", 60);
    let before = b.huddles.looks.load(Ordering::Relaxed);
    let looks = || b.huddles.looks.load(Ordering::Relaxed) - before;
    drop(in_hand);
    until("somebody looks", || looks() > 0);
    std::thread::sleep(Duration::from_millis(100));
    assert!(looks() < 5, "{}", looks());
}

/// Has the files of a recording in hand until it is let go.
struct Busy(Arc<Mutex<()>>);

impl MediaFinisher for Busy {
    fn finish(&self, _: &RecordingId, _: &Track) -> Result<(), StorageError> {
        drop(self.0.lock().unwrap());
        Ok(())
    }
}

#[test]
fn the_files_of_an_older_recording_keep_no_video_waiting() {
    let store = MemoryRecordingStore::default();
    let call = |hours: i64, seekable| {
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        let mut call = Recording::begin(code, "Daily".into(), T0 + hours * 3_600_000);
        (call.state, call.seekable) = (RecordingState::Finished, seekable);
        (call.duration, call.video_due) = (15 * 60_000, true);
        let (name, media, mime) = ("sound".into(), TrackMedia::Sound, "audio/mp4".into());
        call.tracks.push(Track { name, media, mime, offset: 0, width: 0, height: 0, bytes: 1, end: 1 });
        store.create(&call).unwrap();
        json!(call.id)
    };
    let (older, newer) = (call(0, false), call(1, true));
    let files = Arc::new(Mutex::new(()));
    let in_hand = files.lock().unwrap();
    let b = opened(store, MemoryOutbox::default(), Arc::new(Busy(files.clone())), MemoryHuddles::default());
    let ready = |id: &Value| b.heard("video", |told| told["id"] == *id && told["video"]["is"] == "ready");
    ready(&newer);
    assert!(!b.told.lock().unwrap().iter().any(|told| told["kind"] == "completed"));
    drop(in_hand);
    ready(&older);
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
    assert_eq!(b.settings.load().unwrap().unwrap().own_name, "Ana", "the name the page gave is kept");
    b.ask("delete", json!({ "id": id })).unwrap();
    assert_eq!(b.ask("recordings", Value::Null).unwrap(), json!([]));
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
