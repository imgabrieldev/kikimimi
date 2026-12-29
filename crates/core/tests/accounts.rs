//! Several accounts at the desk: their pages are the ones in memory, and what they say is said here.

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
use recorder_core::domain::account::{AccountId, Accounts, Service};
use recorder_core::domain::language::Language;
use recorder_core::domain::pages::{Landed, Page};
use recorder_core::domain::update::Scene;
use recorder_core::ports::driven::account_store::AccountStore;
use serde_json::{json, Value};

const T0: i64 = 1_798_036_200_000;
const S: i64 = 1000;
const ANA: AccountId = AccountId(1);
const WORK: AccountId = AccountId(2);
const NEW: AccountId = AccountId(3);
const CODE: &str = "abc-defg-hij";

struct Bench {
    desk: Arc<Desk>,
    pages: Arc<MemoryPages>,
    store: Arc<MemoryAccounts>,
    clock: Arc<ManualClock>,
    told: Arc<Mutex<Vec<Value>>>,
}

fn bench(accounts: Option<Accounts>) -> Bench {
    let store = Arc::new(MemoryAccounts::default());
    if let Some(accounts) = accounts {
        store.save(&accounts).unwrap();
    }
    let (pages, clock) = (Arc::new(MemoryPages::default()), Arc::new(ManualClock::at(T0)));
    let recordings = Arc::new(MemoryRecordingStore::default());
    let told = Arc::new(Mutex::new(Vec::new()));
    let telling = told.clone();
    let desk = Desk::open(DeskPorts {
        store: recordings.clone(),
        catalog: Arc::new(MemoryCatalog::default()),
        feed: Arc::new(MemoryFeed::default()),
        clock: clock.clone(),
        finisher: Arc::new(MemoryFinisher(recordings)),
        schedule: Arc::new(MemorySchedule::default()),
        accounts: store.clone(),
        pages: pages.clone(),
        settings: Arc::new(MemorySettings::default()),
        outbox: Arc::new(MemoryOutbox::default()),
        maker: Arc::new(MemoryVideoMaker::default()),
        downloads: Arc::new(MemoryDownloads::default()),
        huddles: Arc::new(MemoryHuddles::default()),
        apple: Arc::new(MemoryTranscriber::default()),
        parakeet: Arc::new(MemoryTranscriber::default()),
        language: Language::English,
        spoken: "en-US",
        discord: Arc::new(MemoryMessenger::default()),
        slack: Arc::new(MemoryMessenger::default()),
        updates: Arc::new(MemoryUpdates::default()),
        idle: Arc::new(MemoryIdle::default()),
        scene: Arc::new(Scene::default),
        quit: Arc::new(|| {}),
        backup_into: Box::new(|_| Box::new(MemoryBackup::default())),
        show: Box::new(|_| {}),
        tell: Arc::new(move |what| telling.lock().unwrap().push(what)),
        recordings: "/recordings".into(),
    });
    Bench { desk: desk.unwrap(), pages, store, clock, told }
}

/// Ana at home and at work, both with a session.
fn both() -> Accounts {
    let mut accounts = Accounts::first("Ana");
    accounts.signed_in(ANA, Service::Google, "Ana", "ana@example.com", None);
    accounts.signed_in(WORK, Service::Google, "Ana Lima", "ana@work.example", None);
    accounts
}

fn meeting(title: &str, minutes: i64, code: Option<&str>, card: Option<&str>) -> Value {
    let start = T0 + minutes * 60 * S;
    json!({ "title": title, "start": start, "end": start + 1800 * S, "code": code, "card": card })
}

impl Bench {
    fn try_ask(&self, what: &str, data: Value) -> Result<Value, String> {
        self.desk.ask(what, &data).expect("a question the desk knows")
    }

    fn ask(&self, what: &str, data: Value) -> Value {
        self.try_ask(what, data).unwrap()
    }

    fn says(&self, from: Page, event: Value) {
        self.desk.event(from, serde_json::from_value(event).unwrap());
    }

    fn is(&self, from: Page, name: &str, address: &str) {
        self.says(from, json!({ "kind": "account", "t": self.now(), "name": name, "address": address }));
    }

    fn shows(&self, id: AccountId, meetings: &[Value]) {
        self.says(Page::Own(id), json!({ "kind": "agenda", "t": self.now(), "meetings": meetings }));
    }

    fn stands(&self, id: AccountId, code: Option<&str>, in_call: bool) {
        let t = self.now();
        self.says(
            Page::Own(id),
            json!({ "kind": "presence", "t": t, "code": code, "title": "Meet", "in_call": in_call }),
        );
    }

    fn now(&self) -> i64 {
        recorder_core::ports::driven::clock::Clock::now(&*self.clock)
    }

    /// So many seconds, one by one, and what was asked of the pages meanwhile.
    fn pass(&self, seconds: i64) -> Vec<String> {
        for _ in 0..seconds {
            self.clock.set(self.now() + S);
            self.desk.tick();
        }
        self.pages.asked()
    }

    /// Both accounts are read, and show these.
    fn read(&self, home: &[Value], work: &[Value]) {
        self.pass(1);
        for (id, name, address, meetings) in
            [(ANA, "Ana", "ana@example.com", home), (WORK, "Ana Lima", "ana@work.example", work)]
        {
            self.is(Page::Own(id), name, address);
            self.shows(id, meetings);
            self.pass(3);
        }
    }

    fn accounts(&self) -> Vec<(u64, String)> {
        let view = self.ask("accounts", Value::Null);
        let of = |a: &Value| (a["id"].as_u64().unwrap(), a["is"].as_str().unwrap().to_string());
        view["accounts"].as_array().unwrap().iter().map(of).collect()
    }

    fn titles(&self) -> Vec<String> {
        let agenda = self.ask("agenda", Value::Null);
        let titles = agenda["meetings"].as_array().unwrap_or_else(|| panic!("{agenda}")).iter();
        titles.map(|meeting| meeting["title"].as_str().unwrap().to_string()).collect()
    }

    /// Opens a call with this account, whose page comes there.
    fn goes_to(&self, id: AccountId, code: &str) {
        self.ask("open", json!({ "link": code, "account": id }));
        self.desk.page_lost(id);
    }

    /// Waits for what is done on a thread of its own.
    fn asked_later(&self, what: &str) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if self.pages.asked().iter().any(|asked| asked == what) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nobody asked the pages to {what}");
    }
}

fn is(id: u64, how: &str) -> (u64, String) {
    (id, how.into())
}

#[test]
fn the_first_account_is_read_when_the_app_opens() {
    let b = bench(None);
    assert_eq!(b.accounts(), [is(1, "reading")]);
    assert_eq!(b.ask("agenda", Value::Null)["state"], "reading");
    assert_eq!(b.pass(1), ["open 1 home"]);
    b.is(Page::Own(ANA), "Ana", "ana@example.com");
    b.shows(ANA, &[meeting("Daily", 30, Some(CODE), None)]);
    assert_eq!(b.pass(3), ["close 1"]);
    assert_eq!((b.accounts(), b.titles()), (vec![is(1, "connected")], vec!["Daily".to_string()]));
    let kept = b.store.load().unwrap().unwrap();
    assert_eq!(kept.get(ANA).unwrap().address, "ana@example.com");
    assert_eq!(b.ask("settings", Value::Null)["own_name"], "Ana");
    let told = b.told.lock().unwrap();
    assert!(told.contains(&json!({ "kind": "accounts" })) && told.contains(&json!({ "kind": "agenda" })));
}

#[test]
fn whoever_opens_the_app_for_the_first_time_has_no_account_and_connects_one() {
    let b = bench(None);
    b.pass(1);
    b.desk.landed(Page::Own(ANA), Landed::Outside);
    assert_eq!(b.pass(4), ["close 1"]);
    assert_eq!((b.accounts(), b.ask("agenda", Value::Null)["state"].clone()), (vec![], json!("not_connected")));
    assert_eq!(b.pass(700), [""; 0], "there is nobody to read");

    b.ask("connect-account", Value::Null);
    assert_eq!(b.pages.asked(), ["sign in 1"]);
    b.desk.landed(Page::SignIn(ANA), Landed::Outside);
    b.pass(60);
    b.desk.landed(Page::SignIn(ANA), Landed::AtService);
    b.is(Page::SignIn(ANA), "Ana", "ana@example.com");
    assert_eq!(b.pages.asked(), ["end sign in 1"]);
    assert_eq!(b.pass(1), ["open 1 home"], "its meetings are what the user came for");
}

#[test]
fn a_free_day_is_one_that_an_account_showed() {
    let b = bench(Some(both()));
    b.pass(1);
    b.shows(ANA, &[]);
    assert_eq!(b.ask("agenda", Value::Null)["state"], "reading", "nobody's name was on that page");
    b.is(Page::Own(ANA), "Ana", "ana@example.com");
    b.shows(ANA, &[]);
    let agenda = b.ask("agenda", Value::Null);
    assert_eq!([&agenda["state"], &agenda["meetings"]], [&json!("read"), &json!([])]);
}

#[test]
fn an_account_that_does_not_answer_is_said_to_and_its_last_meetings_stay() {
    let b = bench(Some(both()));
    b.read(&[meeting("Dentist", 60, None, Some("d_1"))], &[meeting("Weekly", 30, Some(CODE), None)]);
    assert_eq!(b.titles(), ["Weekly", "Dentist"]);
    let read_at = b.ask("accounts", Value::Null)["accounts"][1]["read_at"].clone();
    b.pass(600);
    b.shows(ANA, &[]);
    assert_eq!(b.titles(), ["Weekly", "Dentist"], "nobody's name was on that page yet");
    b.pass(45);
    assert_eq!(b.accounts(), [is(1, "silent"), is(2, "reading")]);
    b.is(Page::Own(WORK), "Ana Lima", "ana@work.example");
    b.pass(45);
    let reads = || {
        let view = b.ask("accounts", Value::Null);
        [0, 1].map(|n: usize| view["accounts"][n]["reading"].as_bool().unwrap())
    };
    assert_eq!((b.accounts(), reads()), (vec![is(1, "silent"), is(2, "silent")], [true, false]), "and is asked again");
    assert_eq!(b.titles(), ["Weekly", "Dentist"]);
    assert_eq!(b.ask("accounts", Value::Null)["accounts"][1]["read_at"], read_at);
    b.ask("read-accounts", Value::Null);
    assert_eq!(reads(), [true, true], "at once when somebody wants it");
    // Tomorrow, what was read today is not the day's.
    b.clock.set(T0 + 86_400 * S);
    assert_ne!(b.ask("agenda", Value::Null)["state"], "read");
}

#[test]
fn a_day_that_nobody_read_yet_is_not_one_that_nobody_answered_for() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    // Midnight has passed, and it is nobody's turn yet.
    b.clock.set(T0 + 86_400 * S);
    assert_eq!(
        (b.accounts()[0].clone(), &b.ask("agenda", Value::Null)["state"]),
        (is(1, "connected"), &json!("reading"))
    );
    b.pass(100);
    assert_eq!(b.accounts(), [is(1, "silent"), is(2, "silent")]);
    // Between one question and the next.
    let mut said = (0..300).map(|_| (b.pass(1), b.ask("agenda", Value::Null)["state"].clone()).1);
    assert!(said.any(|state| state == "no_answer"));
}

#[test]
fn a_session_that_ended_waits_for_the_user() {
    let b = bench(Some(both()));
    b.pass(1);
    b.desk.landed(Page::Own(ANA), Landed::Outside);
    assert_eq!(b.pass(4), ["close 1", "open 2 home"]);
    assert_eq!(b.accounts()[0], is(1, "signed_out"));
    assert!(b.store.load().unwrap().unwrap().get(ANA).unwrap().signed_out);
    assert!(!b.pass(1300).contains(&"open 1 home".to_string()));
    b.ask("read-accounts", Value::Null);
    assert_eq!(b.accounts()[0], is(1, "signed_out"), "which it is until somebody signs in, also while it is looked at");
    b.ask("sign-in", json!({ "account": 1 }));
    assert_eq!((b.accounts()[0].clone(), b.pages.asked()), (is(1, "signing_in"), vec!["sign in 1".to_string()]));
    b.desk.sign_in_closed(ANA);
    assert_eq!(b.accounts()[0], is(1, "signed_out"));
}

#[test]
fn a_day_that_no_session_can_read_says_so() {
    let b = bench(Some(both()));
    b.pass(1);
    b.desk.landed(Page::Own(ANA), Landed::Outside);
    b.pass(4);
    b.desk.landed(Page::Own(WORK), Landed::Outside);
    assert_eq!(b.pass(4), ["close 2"]);
    assert_eq!(b.ask("agenda", Value::Null)["state"], "signed_out");
    b.ask("read-accounts", Value::Null);
    assert_eq!(b.ask("agenda", Value::Null)["state"], "reading", "somebody may have signed in since");
}

#[test]
fn a_meeting_opens_with_the_account_that_the_screens_say() {
    let b = bench(Some(both()));
    let shared = || meeting("Weekly", 30, Some("aaa-aaaa-aaa"), None);
    b.read(&[shared()], &[shared(), meeting("1:1", 90, None, Some("c_1"))]);
    b.pages.asked();
    let agenda = b.ask("agenda", Value::Null);
    let ways = json!([{ "account": 1, "card": null }, { "account": 2, "card": null }]);
    assert_eq!(agenda["meetings"][0]["ways"], ways);
    assert_eq!(agenda["meetings"][1]["ways"], json!([{ "account": 2, "card": "c_1" }]));
    b.ask("open", json!({ "link": format!("https://meet.google.com/{CODE}?authuser=1"), "account": 2 }));
    assert_eq!(b.pages.asked(), [format!("open 2 {CODE}"), "show 2".into()]);
    b.ask("open", json!({ "link": "aaa-aaaa-aaa" }));
    assert_eq!(b.pages.asked(), ["show none", "close 2", "open 1 aaa-aaaa-aaa", "show 1"], "nobody said which");
    b.ask("join", json!({ "card": "c_1", "account": 2 }));
    assert_eq!(b.pages.asked(), ["show none", "close 1", "open 2 card c_1", "show none"]);
    b.desk.page_lost(WORK);
    b.stands(WORK, Some("ccc-cccc-ccc"), false);
    assert_eq!(b.pages.asked(), ["show 2"]);
    b.ask("new-call", Value::Null);
    assert_eq!(b.pages.asked(), ["show none", "close 2", "open 1 new", "show 1"]);
    b.ask("meet-page", json!({ "account": 1 }));
    assert_eq!(b.pages.asked(), ["open 1 home", "show 1"]);
}

#[test]
fn only_what_is_a_call_is_opened_and_only_with_an_account_there_is() {
    let b = bench(Some(both()));
    for link in ["", "https://example.com/abc-defg-hij", "javascript:alert(1)"] {
        assert!(b.try_ask("open", json!({ "link": link })).is_err(), "{link}");
    }
    assert!(b.try_ask("open", json!({ "link": CODE, "account": 9 })).is_err());
    assert!(b.try_ask("join", json!({})).is_err());
    assert!(b.try_ask("sign-in", json!({ "account": "2" })).is_err());
    assert!(b.try_ask("remove-account", json!({ "account": -1 })).is_err());
    assert_eq!(b.pages.asked(), [""; 0]);
}

#[test]
fn a_guest_enters_with_the_session_the_next_account_will_have() {
    let mut nobody = both();
    nobody.remove(ANA);
    nobody.remove(WORK);
    let b = bench(Some(nobody));
    b.ask("open", json!({ "link": CODE }));
    assert_eq!(b.pages.asked(), [format!("open 3 {CODE}"), "show 3".into()]);
    b.desk.page_lost(NEW);
    b.stands(NEW, Some(CODE), true);
    assert_eq!(b.ask("state", Value::Null)["in_call"], true);
}

#[test]
fn a_call_is_recorded_from_its_own_accounts_page_and_nobody_is_read_during_it() {
    let b = bench(Some(both()));
    b.read(&[], &[meeting("Weekly", 0, Some(CODE), None)]);
    b.goes_to(WORK, CODE);
    b.stands(WORK, Some(CODE), true);
    let track = json!({ "kind": "track_started", "t": T0, "track": "sound", "media": "sound", "mime": "audio/mp4" });
    b.says(Page::Own(WORK), track);
    b.desk.piece(WORK, "sound", 0, b"xx");
    let now = b.ask("state", Value::Null)["now"].clone();
    assert_eq!([&now["kind"], &now["title"]], ["recording", "Weekly"]);
    b.pages.asked();
    // Another page says that it is in no call, and that it went away.
    b.stands(ANA, None, false);
    b.desk.piece(ANA, "sound", 1, b"yyyy");
    b.desk.page_lost(ANA);
    assert_eq!(b.pass(900), [""; 0]);
    assert_eq!(b.ask("state", Value::Null)["now"], now);
    b.stands(WORK, None, false);
    b.desk.page_lost(WORK);
    let list = b.ask("recordings", Value::Null);
    assert_eq!([&list[0]["title"], &list[0]["bytes"]], [&json!("Weekly"), &json!(2)]);
    b.pages.asked();
    // The page the user left the call for has the day's meetings, and is read before it goes.
    b.is(Page::Own(WORK), "Ana Lima", "ana@work.example");
    b.shows(WORK, &[meeting("Retro", 60, None, Some("c_2"))]);
    assert_eq!(b.pass(25), ["close 2", "open 1 home"], "and then the one that waited for the call to end");
    assert_eq!(b.titles(), ["Retro"]);
}

#[test]
fn another_accounts_call_ends_the_one_that_was_on() {
    let b = bench(Some(both()));
    b.goes_to(ANA, CODE);
    b.stands(ANA, Some(CODE), true);
    assert_eq!(b.ask("state", Value::Null)["now"]["kind"], "recording");
    b.ask("open", json!({ "link": "aaa-aaaa-aaa", "account": 2 }));
    assert_eq!(b.ask("state", Value::Null)["now"], Value::Null);
    b.desk.page_lost(WORK);
    b.stands(WORK, Some("aaa-aaaa-aaa"), true);
    let now = &b.ask("state", Value::Null)["now"];
    assert!(now["id"].as_str().unwrap().ends_with("aaa-aaaa-aaa"), "{now}");
}

#[test]
fn a_call_is_not_left_for_the_services_own_page() {
    let b = bench(Some(both()));
    b.goes_to(ANA, CODE);
    b.stands(ANA, Some(CODE), true);
    b.pages.asked();
    b.ask("meet-page", Value::Null);
    b.ask("new-call", Value::Null);
    assert_eq!(b.pages.asked(), [""; 0]);
    assert_eq!(b.ask("state", Value::Null)["in_call"], true);
    // Whoever left it does not wait until its recording is closed.
    b.stands(ANA, Some(CODE), false);
    b.ask("new-call", Value::Null);
    assert_eq!(b.pages.asked(), ["open 1 new", "show 1"]);
}

#[test]
fn a_call_that_asks_for_a_sign_in_opens_when_somebody_did() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.pages.asked();
    b.ask("open", json!({ "link": CODE, "account": 2 }));
    b.desk.landed(Page::Own(WORK), Landed::Outside);
    b.pages.asked();
    assert_eq!(b.pass(2), ["show none", "close 2", "sign in 2"]);
    let view = b.ask("accounts", Value::Null);
    assert_eq!([&view["waits_for"], &view["signing_in"], &view["call"]], [&json!(2), &json!(2), &Value::Null]);
    b.desk.look_at_call(false);
    b.is(Page::SignIn(WORK), "Ana Lima", "ana@work.example");
    assert_eq!(b.pages.asked(), ["end sign in 2".to_string(), format!("open 2 {CODE}"), "show 2".into()]);
    assert_eq!(b.accounts()[1], is(2, "waiting"), "nobody asked it for its day yet");
}

#[test]
fn a_call_that_was_given_up_goes_when_the_user_looks_elsewhere() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.ask("meet-page", json!({ "account": 1 }));
    b.pages.asked();
    b.desk.look_at_call(false);
    assert_eq!(b.pass(1), ["show none", "close 1"]);
}

#[test]
fn whoever_signs_in_twice_is_one_account_with_the_new_session() {
    let b = bench(Some(both()));
    b.read(&[meeting("Dentist", 60, None, Some("d_1"))], &[]);
    b.ask("connect-account", Value::Null);
    b.is(Page::SignIn(NEW), "Ana", "ana@example.com");
    b.asked_later("forget 1");
    assert_eq!(b.accounts().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(b.titles(), [""; 0], "what the old session read went with it");

    // The one with a call open keeps it, and the new session is the one that goes.
    b.goes_to(WORK, CODE);
    b.stands(WORK, Some(CODE), true);
    b.ask("connect-account", Value::Null);
    b.is(Page::SignIn(AccountId(4)), "Ana Lima", "ana@work.example");
    b.asked_later("forget 4");
    assert_eq!(b.accounts().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(b.ask("state", Value::Null)["in_call"], true);
}

#[test]
fn a_page_that_does_not_say_who_signed_in_still_connects() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.ask("connect-account", Value::Null);
    b.desk.landed(Page::SignIn(NEW), Landed::AtService);
    b.pages.asked();
    assert_eq!(b.pass(9), ["end sign in 3", "open 3 home"]);
    assert_eq!(b.ask("accounts", Value::Null)["accounts"][2]["address"], "");
}

#[test]
fn a_call_waits_for_the_next_account_when_its_own_turned_out_to_be_nobody() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.ask("connect-account", Value::Null);
    b.desk.landed(Page::SignIn(NEW), Landed::AtService);
    b.pass(9);
    // The page took it for somebody without a name. Nobody had signed in there.
    b.ask("open", json!({ "link": CODE, "account": 3 }));
    b.desk.landed(Page::Own(NEW), Landed::Outside);
    b.pass(2);
    assert_eq!(b.accounts().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [1, 2]);
    b.desk.sign_in_closed(NEW);
    b.pages.asked();
    b.ask("connect-account", Value::Null);
    assert_eq!(b.pages.asked(), ["sign in 3"], "the number that the call waits for");
    b.is(Page::SignIn(NEW), "Ana", "ana@club.example");
    let asked = b.pages.asked();
    assert!(asked.contains(&format!("open 3 {CODE}")), "{asked:?}");
}

#[test]
fn a_removed_account_leaves_nothing_but_its_recordings() {
    let b = bench(Some(both()));
    b.read(&[meeting("Dentist", 60, None, Some("d_1"))], &[meeting("Weekly", 30, Some(CODE), None)]);
    b.pages.asked();
    b.ask("remove-account", json!({ "account": 2 }));
    assert_eq!(b.pages.asked(), ["forget 2"]);
    assert_eq!((b.accounts(), b.titles()), (vec![is(1, "connected")], vec!["Dentist".to_string()]));
    assert_eq!(b.store.load().unwrap().unwrap().next(), NEW);
}

#[test]
fn an_account_on_its_way_out_is_not_read_and_no_call_opens_with_it() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.pages.asked();
    let (desk, clock) = (b.desk.clone(), b.clock.clone());
    b.pages.while_it_forgets(move || {
        let ask = |what, data| desk.ask(what, &data).unwrap();
        assert_eq!(ask("accounts", Value::Null).unwrap()["accounts"][0]["is"], "leaving");
        assert!(ask("open", json!({ "link": CODE, "account": 1 })).is_err());
        // By now it is time to read both again, and then somebody asks for it.
        clock.set(T0 + 3600 * S);
        desk.tick();
        ask("read-accounts", Value::Null).unwrap();
        clock.set(T0 + 3645 * S);
        desk.tick();
        ask("new-call", Value::Null).unwrap();
    });
    b.ask("remove-account", json!({ "account": 1 }));
    let asked = ["forget 1", "open 2 home", "close 2", "open 2 home", "open 2 new", "show 2"];
    assert_eq!(b.pages.asked(), asked);
    assert_eq!(b.accounts(), [is(2, "waiting")]);
}

#[test]
fn during_a_call_nobody_is_said_to_look_for_meetings() {
    let b = bench(Some(both()));
    b.goes_to(WORK, CODE);
    b.stands(WORK, Some(CODE), true);
    b.pass(1);
    assert_eq!(b.accounts(), [is(1, "waiting"), is(2, "waiting")]);
    assert_eq!(b.ask("agenda", Value::Null)["state"], "waiting");
    // Neither do the screens hear of it every second.
    b.told.lock().unwrap().clear();
    b.pass(20);
    assert!(!b.told.lock().unwrap().contains(&json!({ "kind": "accounts" })));
}

#[test]
fn a_call_nobody_records_is_not_hung_up_by_one_word_of_its_page() {
    let b = bench(Some(both()));
    b.goes_to(ANA, CODE);
    b.stands(ANA, Some(CODE), true);
    b.desk.record(false);
    b.desk.look_at_call(false);
    b.pages.asked();
    b.stands(ANA, Some(CODE), false);
    let hung_up = |asked: Vec<String>| asked.contains(&"close 1".to_string());
    assert!(!hung_up(b.pass(60)));
    b.stands(ANA, Some(CODE), true);
    assert!(!hung_up(b.pass(600)));
    b.stands(ANA, Some(CODE), false);
    assert!(hung_up(b.pass(301)), "whoever left it for good is not there any more");
}

#[test]
fn an_account_that_could_not_be_erased_is_still_there() {
    let b = bench(Some(both()));
    b.read(&[], &[]);
    b.pages.is_broken(true);
    assert_eq!(b.try_ask("remove-account", json!({ "account": 2 })), Err("no page opens here".into()));
    assert_eq!(b.accounts()[1], is(2, "connected"));
    assert!(b.try_ask("connect-account", Value::Null).is_err(), "and the user hears of a window that did not open");
    assert_eq!(b.ask("accounts", Value::Null)["signing_in"], Value::Null);
}
