//! The questions of the app's screens, over the in-memory adapters.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::media_finisher::LeaveAsRecorded;
use recorder_core::adapters::driven::meeting_feed::MemoryFeed;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::schedule::memory::MemorySchedule;
use recorder_core::adapters::driven::settings_store::MemorySettings;
use recorder_core::adapters::driving::desk::{meet_address, Desk, DeskPorts};
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, RecordingState};
use recorder_core::domain::schedule::ScheduledMeeting;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::settings_store::SettingsStore;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;

struct Bench {
    desk: Arc<Desk>,
    told: Arc<Mutex<Vec<Value>>>,
    settings: Arc<MemorySettings>,
}

fn bench(store: MemoryRecordingStore) -> Bench {
    let told = Arc::new(Mutex::new(Vec::new()));
    let (telling, settings) = (told.clone(), Arc::new(MemorySettings::default()));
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
        clock: Arc::new(ManualClock::at(T0)),
        finisher: Arc::new(LeaveAsRecorded),
        schedule: Arc::new(MemorySchedule::with(vec![meeting])),
        settings: settings.clone(),
        backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
        show: Box::new(|_| {}),
        tell: Box::new(move |what| telling.lock().unwrap().push(what)),
        recordings: "/recordings".into(),
    });
    Bench { desk: desk.unwrap(), told, settings }
}

impl Bench {
    fn ask(&self, what: &str, data: Value) -> Result<Value, String> {
        self.desk.ask(what, &data).expect("a question the desk knows")
    }

    fn call(&self) {
        for event in [
            json!({ "kind": "account", "t": T0, "name": "Ana" }),
            json!({ "kind": "presence", "t": T0, "code": "aaa-aaaa-aaa", "title": "Meet", "in_call": true }),
            json!({ "kind": "track_started", "t": T0, "track": "camera-00", "media": "camera", "mime": "video/mp4" }),
            json!({ "kind": "captions", "t": T0, "rows": [{ "row": 1, "speaker": "You", "text": "Olá, orçamento" }] }),
        ] {
            self.desk.event(serde_json::from_value(event).unwrap());
        }
        self.desk.piece("camera-00", 0, b"x");
    }

    /// Waits for the thread that completes recordings.
    fn completed(&self) -> Value {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Some(told) = self.told.lock().unwrap().iter().find(|t| t["kind"] == "completed") {
                return told.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nothing was completed");
    }
}

#[test]
fn a_call_is_told_to_the_screens_and_ends_in_the_list() {
    let b = bench(MemoryRecordingStore::default());
    b.ask("save-settings", json!({ "own_name": "", "record_automatically": true, "backup_folder": "/drive" })).unwrap();
    assert_eq!(b.ask("connect-agenda", Value::Null).unwrap()["meetings"][0]["title"], "Weekly");
    b.call();
    assert_eq!(b.ask("state", Value::Null).unwrap()["now"]["kind"], "recording");
    b.desk.page_lost();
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
    assert_eq!(b.settings.load().unwrap().own_name, "Ana", "the name the page gave is kept");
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
fn an_agenda_nobody_connected_is_not_an_empty_day() {
    let b = bench(MemoryRecordingStore::default());
    assert_eq!(b.ask("agenda", Value::Null).unwrap(), json!({ "state": "not_connected", "can_connect": true }));
}

#[test]
fn without_a_calendar_the_agenda_is_what_meets_page_shows() {
    let b = bench(MemoryRecordingStore::default());
    let meeting =
        json!({ "title": "Planning", "start": T0, "end": T0 + 1, "code": null, "card": "abc_20261223T143000Z" });
    let coded = json!({ "title": "Daily", "start": T0, "end": T0 + 1, "code": "aaa-aaaa-aaa", "card": null });
    let seen = json!({ "kind": "agenda", "t": T0, "meetings": [meeting, coded] });
    b.desk.event(serde_json::from_value(seen.clone()).unwrap());
    assert_eq!(*b.told.lock().unwrap(), [json!({ "kind": "agenda" })]);
    let agenda = b.ask("agenda", Value::Null).unwrap();
    assert_eq!([&agenda["state"], &agenda["from"], &agenda["at"]], [&json!("read"), &json!("meet"), &json!(T0)]);
    assert_eq!(agenda["meetings"][0]["card"], "abc_20261223T143000Z");
    b.call();
    assert_eq!(b.ask("state", Value::Null).unwrap()["now"]["title"], "Daily", "it names the recording");

    b.ask("connect-agenda", Value::Null).unwrap();
    b.desk.event(serde_json::from_value(seen).unwrap());
    let agenda = b.ask("agenda", Value::Null).unwrap();
    assert_eq!([&agenda["from"], &agenda["meetings"][0]["title"]], ["calendar", "Weekly"], "a calendar knows more");
    b.desk.signed_out().unwrap();
    assert_eq!(b.ask("agenda", Value::Null).unwrap()["state"], "not_connected", "it was of the account that left");
}

#[test]
fn a_name_that_is_not_a_recording_is_refused() {
    let b = bench(MemoryRecordingStore::default());
    for id in ["../../etc", "", "20261223T143000Z-abc-defg-hij/.."] {
        assert_eq!(b.ask("recording", json!({ "id": id })), Err("that is not a recording".into()));
    }
    assert!(b.desk.ask("tab", &Value::Null).is_none(), "the window's own questions are not the desk's");
}

#[test]
fn only_a_meet_call_is_opened() {
    assert_eq!(meet_address("ABC-defg-hij").unwrap(), "https://meet.google.com/abc-defg-hij");
    assert_eq!(meet_address("https://example.com/abc-defg-hij"), None);
    assert_eq!(meet_address("javascript:alert(1)"), None);
}
