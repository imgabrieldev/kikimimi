//! The questions of the app's screens, over the in-memory adapters.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::account_pages::MemoryPages;
use recorder_core::adapters::driven::account_store::MemoryAccounts;
use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::downloads::MemoryDownloads;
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
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Outbox, Secret, Service, Trouble};
use recorder_core::domain::pages::Page;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::schedule::ScheduledMeeting;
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
}

fn bench(store: MemoryRecordingStore) -> Bench {
    opened(store, MemoryOutbox::default(), Arc::new(LeaveAsRecorded))
}

fn opened(store: MemoryRecordingStore, outbox: MemoryOutbox, finisher: Arc<dyn MediaFinisher>) -> Bench {
    let told = Arc::new(Mutex::new(Vec::new()));
    let (telling, settings) = (told.clone(), Arc::new(MemorySettings::default()));
    let clock = Arc::new(ManualClock::at(T0));
    let discord = Arc::new(MemoryMessenger::with("a webhook", vec![daily()]));
    let maker = Arc::new(MemoryVideoMaker::default());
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
        language: Language::Portuguese,
        spoken: "es-MX",
        discord: discord.clone(),
        slack: Arc::new(MemoryMessenger::default()),
        backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
        show: Box::new(|_| {}),
        tell: Arc::new(move |what| telling.lock().unwrap().push(what)),
        recordings: "/recordings".into(),
    });
    let desk = desk.unwrap();
    // The first account's page has come.
    desk.page_lost(AccountId::FIRST);
    Bench { desk, told, settings, clock, discord, maker }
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
fn what_was_left_undone_is_made_from_the_last_call_on_and_each_is_sent_as_it_is() {
    let (store, outbox, there) = (MemoryRecordingStore::default(), MemoryOutbox::default(), "daily");
    let mut left = Outbox::default();
    left.add(daily());
    let calls = [1, 2, 3].map(|hours| {
        let code = MeetingCode::parse("aaa-aaaa-aaa").unwrap();
        let mut call = Recording::begin(code, "Daily".into(), T0 - 24 * 3_600_000 + hours * 3_600_000);
        (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * 60_000, true);
        store.create(&call).unwrap();
        assert!(left.ask(&call.id, &ChannelId(there.into()), false, T0));
        json!(call.id)
    });
    outbox.save(&left).unwrap();
    let b = opened(store, outbox, Arc::new(LeaveAsRecorded));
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
    let b = opened(store, MemoryOutbox::default(), Arc::new(Busy(files.clone())));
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
