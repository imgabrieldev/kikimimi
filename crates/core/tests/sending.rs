//! A recording on its way to a channel, over the in-memory adapters.

use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::Duration;

use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::messenger::memory::{MemoryMessenger, Posted};
use recorder_core::adapters::driven::outbox_store::MemoryOutbox;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::adapters::driven::video_maker::memory::MemoryVideoMaker;
use recorder_core::adapters::driving::sending::{Sending, SendingPorts};
use recorder_core::application::send::{send, Errand, News, SendPorts};
use recorder_core::domain::faces::faces;
use recorder_core::domain::feed::FeedEvent;
use recorder_core::domain::huddle::{Sighting, Tile, Window};
use recorder_core::domain::language::Language::{English, Portuguese};
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::{Channel, ChannelId, Progress, Secret, Service, Trouble};
use recorder_core::domain::recording::{Recording, RecordingState};
use recorder_core::domain::transcript::{Line, Transcript};
use recorder_core::domain::video::Stretch;
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::messenger::MessengerError;
use recorder_core::ports::driven::outbox_store::OutboxStore;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::Content;
use serde_json::{json, Value};

/// 2026-12-23, 11:30 of the user's day.
const T0: i64 = 1_798_036_200_000;
const MINUTE: i64 = 60_000;
const MIB: u64 = 1024 * 1024;
const DAILY: &str = "discord-daily";
const SLACK: &str = "slack-T1-one";

fn channel(id: &str, service: Service, limit: u64) -> Channel {
    Channel {
        id: ChannelId(id.into()),
        service,
        name: id.into(),
        team: String::new(),
        private: false,
        place: id.into(),
        key: Secret::new("the key"),
        limit,
    }
}

type Hook = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

struct Bench {
    sending: Arc<Sending>,
    store: Arc<MemoryRecordingStore>,
    catalog: Arc<MemoryCatalog>,
    clock: Arc<ManualClock>,
    outbox: Arc<MemoryOutbox>,
    maker: Arc<MemoryVideoMaker>,
    discord: Arc<MemoryMessenger>,
    told: Arc<Mutex<Vec<Value>>>,
    /// Done once, while the next video is being made.
    meanwhile: Hook,
}

/// The daily goes to a channel that takes `limit` bytes, whatever the app believes.
fn bench(limit: u64) -> Bench {
    let there = channel(DAILY, Service::Discord, limit);
    with(MemoryVideoMaker::default(), MemoryMessenger::with("a webhook", vec![there]), Arc::default())
}

fn with(maker: MemoryVideoMaker, discord: MemoryMessenger, outbox: Arc<MemoryOutbox>) -> Bench {
    let (told, meanwhile) = (Arc::new(Mutex::new(Vec::new())), Hook::default());
    let (telling, hook) = (told.clone(), meanwhile.clone());
    let (store, catalog) = (Arc::<MemoryRecordingStore>::default(), Arc::<MemoryCatalog>::default());
    let (maker, discord, clock) = (Arc::new(maker), Arc::new(discord), Arc::new(ManualClock::at(T0)));
    let slack = vec![channel(SLACK, Service::Slack, MIB), channel("slack-T1-two", Service::Slack, MIB)];
    let sending = Sending::new(SendingPorts {
        store: store.clone(),
        catalog: catalog.clone(),
        clock: clock.clone(),
        outbox: outbox.clone(),
        maker: maker.clone(),
        discord: discord.clone(),
        slack: Arc::new(MemoryMessenger::with("a token", slack)),
        tell: Arc::new(move |what: Value| {
            let act = if what["deliveries"][0]["doing"]["making"] == 50 { hook.lock().unwrap().take() } else { None };
            telling.lock().unwrap().push(what);
            if let Some(act) = act {
                act();
            }
        }),
    });
    Bench { sending: Arc::new(sending), store, catalog, clock, outbox, maker, discord, told, meanwhile }
}

fn daily(started_at: i64, minutes: i64) -> Recording {
    let mut call = Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Daily".into(), started_at);
    call.state = RecordingState::Finished;
    call.duration = minutes * MINUTE;
    call.seekable = true;
    call
}

impl Bench {
    fn asked(&self, what: &str, data: &Value) -> Result<Value, String> {
        self.sending.ask(what, data, Portuguese).expect("a question it knows")
    }

    fn ask(&self, what: &str, data: Value) -> Value {
        self.asked(what, &data).unwrap()
    }

    fn turn(&self) -> bool {
        self.sending.turn("Davi", Portuguese, &|_| false)
    }

    /// Adds the channel and chooses it for the daily.
    fn chosen(self, transcript: bool) -> Self {
        let opened = self.ask("open-channels", json!({ "service": "discord", "key": "a webhook" }));
        self.ask("add-channel", json!({ "id": opened["channels"][0]["id"] }));
        self.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": DAILY, "transcript": transcript }));
        self
    }

    /// A call that was recorded and saved, with Bia talking, and that nobody looked at yet.
    fn saved(&self, call: &Recording) {
        let line = Line { start: 0, end: 900, speaker: "Bia".into(), is_self: false, text: "Bom dia.".into() };
        let transcript = Transcript { lines: vec![line] };
        self.store.create(call).unwrap();
        self.store.save_transcript(&call.id, &transcript).unwrap();
        self.catalog.index(call, &transcript).unwrap();
    }

    fn ended(&self, call: &Recording) {
        self.saved(call);
        self.sending.enlist(&call.id);
    }

    fn posted(&self) -> std::sync::MutexGuard<'_, Vec<Posted>> {
        self.discord.posted.lock().unwrap()
    }

    fn state(&self, call: &Recording) -> Value {
        self.sending.deliveries(&call.id)[0]["state"].clone()
    }

    /// The names of the files of each message.
    fn files(&self) -> Vec<Vec<String>> {
        self.posted().iter().map(|m| m.files.iter().map(|(name, _)| name.clone()).collect()).collect()
    }

    /// Asks this while the next video is being made.
    fn meanwhile(&self, what: &'static str, data: Value) {
        let sending = self.sending.clone();
        let act = move || {
            sending.ask(what, &data, Portuguese).unwrap().unwrap();
        };
        *self.meanwhile.lock().unwrap() = Some(Box::new(act));
    }
}

#[test]
fn a_call_of_a_chosen_meeting_is_in_its_channel_after_it_ends() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    assert!(!b.turn(), "nothing to do yet");
    b.ended(&call);
    assert_eq!(b.state(&call)["is"], "waiting");
    assert!(b.turn());
    let posted = b.posted();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].headline, "Daily");
    assert_eq!(posted[0].details, "quarta, 23 de dezembro, 11:30 · 15 min · Bia");
    let names: Vec<_> = posted[0].files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["daily-2026-12-23.mp4"], "the transcript is the user's to turn on");
    assert_eq!(b.state(&call), json!({ "is": "sent", "at": T0 }));
    assert!(b.maker.made.lock().unwrap().is_empty(), "what was made for it is gone");
    drop(posted);
    assert!(!b.turn(), "and it is not sent twice");
}

#[test]
fn the_screens_hear_of_a_recording_once_however_often_it_comes_by() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    let heard = b.told.lock().unwrap().len();
    assert_eq!(heard, 1);
    // As when the app opens again.
    b.sending.enlist(&call.id);
    assert_eq!(b.told.lock().unwrap().len(), heard);
}

#[test]
fn the_screens_are_told_what_is_being_done_from_the_first_moment_to_the_last() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 90));
    b.ended(&call);
    assert!(b.turn());
    let told = b.told.lock().unwrap();
    let doing: Vec<&Value> = told.iter().map(|told| &told["deliveries"][0]["doing"]).collect();
    let [before, first, .., last, after] = doing[..] else { panic!("{doing:?}") };
    assert_eq!([before, after], [&Value::Null; 2]);
    assert_eq!((&first["making"], &last["posting"]), (&json!(0), &json!(100)));
    let nothing = doing[1..doing.len() - 1].iter().filter(|doing| doing.is_null()).count();
    assert_eq!(nothing, 0, "{doing:?}");
}

#[test]
fn the_transcript_goes_with_the_first_message_when_the_user_wants_it() {
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 61));
    b.ended(&call);
    b.turn();
    let posted = b.posted();
    let names: Vec<Vec<_>> = posted.iter().map(|m| m.files.iter().map(|(name, _)| name.as_str()).collect()).collect();
    assert_eq!(names[0], ["daily-2026-12-23-parte-1-de-4.mp4", "daily-2026-12-23.md"]);
    assert_eq!(
        names[1..],
        [
            ["daily-2026-12-23-parte-2-de-4.mp4"],
            ["daily-2026-12-23-parte-3-de-4.mp4"],
            ["daily-2026-12-23-parte-4-de-4.mp4"]
        ]
    );
    assert!(String::from_utf8_lossy(&posted[0].files[1].1).contains("Bom dia."));
    assert!(posted[3].details.ends_with("Parte 4 de 4, de 45:45 a 1:01:00"), "{}", posted[3].details);
}

#[test]
fn one_whose_own_video_is_coming_waits_for_that_and_keeps_nobody_waiting() {
    let b = bench(20 * MIB).chosen(false);
    let (one, two) = (daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    b.ended(&one);
    b.ended(&two);
    let turn = |coming: &Recording| b.sending.turn("Davi", Portuguese, &|id| *id == coming.id);
    assert!(turn(&one) && !turn(&one));
    assert_eq!([b.state(&one)["is"].clone(), b.state(&two)["is"].clone()], ["waiting", "sent"]);
    assert!(b.turn());
    assert_eq!(b.state(&one)["is"], "sent");
}

#[test]
fn a_video_for_a_channel_waits_for_the_call_that_is_on() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    let doing = || b.sending.deliveries(&call.id)[0]["doing"].clone();
    let turn = || {
        let sending = b.sending.clone();
        spawn(move || sending.turn("Davi", Portuguese, &|_| false))
    };
    let until = |is: Value| {
        for _ in 0..1000 {
            if doing() == is {
                return;
            }
            sleep(Duration::from_millis(5));
        }
        panic!("it never was {is}: {}", doing());
    };
    // A call begins when half of it is there.
    let sending = b.sending.clone();
    *b.meanwhile.lock().unwrap() = Some(Box::new(move || sending.call_is_on(true)));
    let turning = turn();
    until(json!({ "after_the_call": 50 }));
    sleep(Duration::from_millis(300));
    assert_eq!((doing(), b.posted().len()), (json!({ "after_the_call": 50 }), 0));
    assert_eq!(b.told.lock().unwrap().last().unwrap()["deliveries"][0]["doing"], doing(), "the screens know why");
    let told = b.told.lock().unwrap().len();
    b.sending.call_is_on(true);
    assert_eq!(b.told.lock().unwrap().len(), told, "it is said once");
    b.sending.call_is_on(false);
    assert!(turning.join().unwrap());
    assert_eq!(b.state(&call)["is"], "sent");

    // The user can still say no.
    b.ask("send", json!({ "id": call.id, "channel": DAILY, "transcript": false }));
    b.sending.call_is_on(true);
    let turning = turn();
    until(json!({ "after_the_call": 0 }));
    b.ask("hold", json!({ "id": call.id, "channel": DAILY }));
    sleep(Duration::from_millis(500));
    assert!(turning.is_finished(), "and not when the call ends");
    assert_eq!((b.state(&call)["why"].as_str(), b.posted().len()), (Some("cancelled"), 1));
}

#[test]
fn a_file_the_channel_refuses_is_made_smaller_and_the_size_is_remembered() {
    let b = bench(9 * MIB).chosen(false);
    b.ask("describe-channel", json!({ "id": DAILY, "name": "O time", "limit": 20 * MIB }));
    let (one, two) = (daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    b.ended(&one);
    b.turn();
    assert_eq!(b.state(&one)["is"], "sent");
    assert!(b.posted().iter().all(|m| m.files[0].1.len() as u64 <= 9 * MIB));
    assert_eq!(b.ask("sending", Value::Null)["channels"][0]["limit"], json!(5 * MIB));
    b.ended(&two);
    b.turn();
    assert_eq!(b.state(&two)["is"], "sent");
    let limit_of = |call: &Recording| b.sending.deliveries(&call.id)[0]["progress"]["limit"].clone();
    assert_eq!([limit_of(&one), limit_of(&two)], [json!(5 * MIB), json!(5 * MIB)]);
}

#[test]
fn a_channel_no_video_fits_is_given_up() {
    let (b, call) = (bench(MIB).chosen(false), daily(T0, 15));
    b.ask("describe-channel", json!({ "id": DAILY, "name": "", "limit": 20 * MIB }));
    b.ended(&call);
    b.turn();
    assert_eq!(b.state(&call), json!({ "is": "failed", "why": { "kind": "too_big" } }));
    assert!(b.posted().is_empty());
}

#[test]
fn what_is_in_the_channel_is_not_posted_again() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 61));
    b.ended(&call);
    b.discord.fail_next(MessengerError::Failed { why: Trouble::Busy, after: Some(0) });
    b.turn();
    assert_eq!((b.posted().len(), b.state(&call)["is"].as_str()), (0, Some("waiting")));
    assert!(!b.turn(), "it waits a little");
    b.clock.set(T0 + MINUTE);
    // The first arrives, and the connection goes away in the second.
    b.discord.fail_after(1, Trouble::Offline);
    b.turn();
    assert_eq!((b.posted().len(), b.sending.deliveries(&call.id)[0]["progress"]["posted"].as_u64()), (1, Some(1)));
    // Another run of the app, with what the last one kept.
    let kept = with(
        MemoryVideoMaker::default(),
        MemoryMessenger::with("", vec![channel(DAILY, Service::Discord, 20 * MIB)]),
        b.outbox.clone(),
    );
    kept.store.create(&call).unwrap();
    kept.clock.set(T0 + 10 * MINUTE);
    assert!(kept.turn());
    let parts: Vec<_> = kept.posted().iter().map(|m| m.details.rsplit('\n').next().unwrap().to_string()).collect();
    assert_eq!(
        parts,
        ["Parte 2 de 4, de 15:15 a 30:30", "Parte 3 de 4, de 30:30 a 45:45", "Parte 4 de 4, de 45:45 a 1:01:00"]
    );
    assert_eq!(kept.state(&call)["is"], "sent");
}

#[test]
fn the_user_can_stop_one_before_it_is_sent() {
    let (b, call, other) = (bench(20 * MIB).chosen(false), daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    b.ended(&call);
    b.ask("hold", json!({ "id": call.id, "channel": DAILY }));
    assert!(!b.turn());
    // One that is still being recorded can be kept here too.
    assert_eq!(b.sending.destination(&other.id, &other.code, None)["channel"]["id"], DAILY);
    b.ask("hold", json!({ "id": other.id, "channel": DAILY }));
    assert_eq!(b.sending.destination(&other.id, &other.code, None), Value::Null);
    b.ended(&other);
    assert!(!b.turn());
    assert_eq!(b.state(&other), json!({ "is": "held", "why": "cancelled" }));
    b.ask("send", json!({ "id": other.id, "channel": DAILY, "transcript": true }));
    assert!(b.turn() && b.posted().len() == 1);
}

#[test]
fn a_call_that_was_kept_here_stays_here_when_its_meeting_gets_another_channel() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    b.ask("add-channel", json!({ "id": SLACK }));
    b.ask("hold", json!({ "id": call.id, "channel": DAILY }));
    // Still in the call, and meant for the next ones.
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": SLACK }));
    assert_eq!(b.sending.destination(&call.id, &call.code, None), Value::Null);
    let next = daily(T0 + 24 * 60 * MINUTE, 15);
    assert_eq!(b.sending.destination(&next.id, &next.code, None)["channel"]["id"], SLACK);
    b.ended(&call);
    assert!(!b.turn());
}

#[test]
fn one_sent_by_hand_goes_where_its_meeting_goes_too() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    b.ask("add-channel", json!({ "id": SLACK }));
    // The call has just ended, and the user was faster than the app.
    b.saved(&call);
    b.ask("send", json!({ "id": call.id, "channel": SLACK, "transcript": false }));
    b.sending.enlist(&call.id);
    let deliveries = b.sending.deliveries(&call.id);
    assert_eq!([&deliveries[0]["channel"], &deliveries[1]["channel"]], [DAILY, SLACK]);
}

#[test]
fn one_whose_channel_nobody_knows_keeps_nobody_waiting() {
    let (b, lost, next) = (bench(20 * MIB).chosen(false), daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    b.ended(&lost);
    let mut outbox = b.outbox.load().unwrap();
    outbox.deliveries.get_mut(&lost.id).unwrap()[0].channel = ChannelId("discord-gone".into());
    b.outbox.save(&outbox).unwrap();
    let there = vec![channel(DAILY, Service::Discord, 20 * MIB)];
    let again = with(MemoryVideoMaker::default(), MemoryMessenger::with("", there), b.outbox.clone());
    again.saved(&lost);
    again.ended(&next);
    assert!(again.turn());
    assert_eq!(again.state(&next)["is"], "sent");
}

#[test]
fn a_call_that_is_still_going_on_is_not_sent() {
    let (b, mut call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    call.state = RecordingState::Open;
    b.ended(&call);
    let asked = b.asked("send", &json!({ "id": call.id, "channel": DAILY }));
    assert!(asked.is_err() && !b.turn());
}

#[test]
fn a_recording_that_is_deleted_is_not_sent() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    b.sending.forget(&call.id);
    assert!(!b.turn());
    assert_eq!(b.sending.deliveries(&call.id), json!([]));
}

#[test]
fn a_computer_without_the_tool_says_so_and_the_user_can_ask_again() {
    let there = vec![channel(DAILY, Service::Discord, 20 * MIB)];
    let b = with(MemoryVideoMaker::missing(), MemoryMessenger::with("a webhook", there), Arc::default()).chosen(false);
    let call = daily(T0, 15);
    b.ended(&call);
    b.turn();
    assert_eq!(b.state(&call), json!({ "is": "failed", "why": { "kind": "no_tool" } }));
    assert_eq!(b.ask("sending", Value::Null)["can_make"], false);
}

#[test]
fn the_user_is_silent_in_the_video_while_meet_had_them_muted() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.store.create(&call).unwrap();
    for (t, muted) in [(T0, true), (T0 + 5 * MINUTE, false), (T0 + 6 * MINUTE, true)] {
        b.store.append_event(&call.id, &FeedEvent::Microphone { t, muted: Some(muted) }).unwrap();
    }
    b.ask("send", json!({ "id": call.id, "channel": DAILY, "transcript": false }));
    // It is looked at before what was made goes away.
    b.discord.fail_next(Trouble::Offline);
    b.turn();
    let made = b.maker.made.lock().unwrap();
    assert_eq!(made[&call.id].own_voice, [Stretch { from: 5 * MINUTE - 800, to: 6 * MINUTE - 1500 }]);
}

#[test]
fn a_key_is_never_shown() {
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.ended(&call);
    b.turn();
    let next = daily(T0 + 24 * 60 * MINUTE, 15).id;
    let goes_to = b.sending.destination(&next, &call.code, None);
    let mut shown = vec![b.ask("sending", Value::Null), goes_to, b.sending.deliveries(&call.id)];
    shown.push(b.ask("open-channels", json!({ "service": "discord", "key": "a webhook" })));
    shown.extend(b.told.lock().unwrap().clone());
    let shown = json!(shown).to_string();
    assert!(shown.contains(DAILY) && !shown.contains("the key") && !shown.contains("a webhook"), "{shown}");
}

#[test]
fn a_key_that_opens_nothing_adds_nothing() {
    let b = bench(20 * MIB);
    let opened = b.ask("open-channels", json!({ "service": "discord", "key": "another" }));
    assert_eq!(opened, json!({ "trouble": { "kind": "refused" } }));
    assert!(b.asked("add-channel", &json!({ "id": DAILY })).is_err());
    assert!(b.asked("open-channels", &json!({ "service": "slack" })).is_err(), "there is no key at all");
    assert_eq!(b.ask("sending", Value::Null)["channels"], json!([]));
}

#[test]
fn a_second_channel_of_a_workspace_needs_no_key() {
    let b = bench(20 * MIB);
    b.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    b.ask("add-channel", json!({ "id": SLACK }));
    // The kept key is the channel's own, and this one opens the same workspace.
    let mut outbox = b.outbox.load().unwrap();
    outbox.channels[0].key = Secret::new("a token");
    b.outbox.save(&outbox).unwrap();
    let again = with(MemoryVideoMaker::default(), MemoryMessenger::default(), b.outbox.clone());
    let opened = again.ask("open-channels", json!({ "service": "slack" }));
    assert_eq!(opened["channels"].as_array().unwrap().len(), 2);
}

#[test]
fn a_video_that_is_there_already_goes_as_it_is() {
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 61));
    b.ended(&call);
    b.store.save_video(&call.id, Content::Here(vec![7; MIB as usize])).unwrap();
    assert!(b.turn() && !b.turn());
    assert_eq!(b.files(), [["daily-2026-12-23.mp4", "daily-2026-12-23.md"]], "in one file, where a new one takes four");
    assert_eq!(b.posted()[0].files[0].1, vec![7; MIB as usize]);
    let told = b.told.lock().unwrap();
    assert!(
        told.iter().all(|told| told["deliveries"][0]["doing"]["making"].as_u64().unwrap_or(0) == 0),
        "none was made"
    );
}

#[test]
fn one_that_comes_in_the_middle_of_a_sending_does_not_start_it_again() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 61));
    b.ended(&call);
    b.discord.fail_after(1, Trouble::Offline);
    b.turn();
    b.store.save_video(&call.id, Content::Here(vec![7; MIB as usize])).unwrap();
    b.clock.set(T0 + 10 * MINUTE);
    b.turn();
    assert_eq!((b.state(&call)["is"].as_str(), b.posted().len()), (Some("sent"), 4));
    assert!(b.posted().iter().all(|m| m.files[0].1[0] == 0), "the rest, and not everything once more");
}

#[test]
fn one_that_is_too_large_for_the_channel_is_made_again_for_it() {
    // The app knows what the channel takes.
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    b.store.save_video(&call.id, Content::Here(vec![7; 20 * MIB as usize + 1])).unwrap();
    b.turn();
    assert_eq!(b.posted()[0].files[0].1.len() as u64, 20 * MIB);

    // And here it finds out.
    let (b, call) = (bench(9 * MIB).chosen(false), daily(T0, 15));
    b.ask("describe-channel", json!({ "id": DAILY, "name": "", "limit": 20 * MIB }));
    b.ended(&call);
    b.store.save_video(&call.id, Content::Here(vec![7; 15 * MIB as usize])).unwrap();
    b.turn();
    assert_eq!((b.state(&call)["is"].as_str(), b.posted()[0].files[0].1[0]), (Some("sent"), 0));
    assert!(b.posted().iter().all(|m| m.files[0].1.len() as u64 <= 9 * MIB));
}

#[test]
fn one_whose_files_are_being_rewritten_lets_the_next_one_pass() {
    let (b, mut call, other) = (bench(20 * MIB).chosen(false), daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    call.seekable = false;
    b.ended(&call);
    assert!(!b.turn());
    b.ended(&other);
    assert!(b.turn() && !b.turn());
    assert_eq!([b.state(&call)["is"].clone(), b.state(&other)["is"].clone()], ["waiting", "sent"]);
    call.seekable = true;
    b.store.save(&call).unwrap();
    assert!(b.turn() && b.posted().len() == 2);
}

#[test]
fn the_channel_reads_the_language_of_the_app() {
    let (b, call) = (bench(5 * MIB).chosen(false), daily(T0, 15));
    b.sending.ask("test-channel", &json!({ "id": DAILY }), English).unwrap().unwrap();
    b.ended(&call);
    b.sending.turn("", English, &|_| false);
    let posted = b.posted();
    assert_eq!(posted[0].headline, "Kikimimi reaches this channel");
    let last = posted.last().unwrap();
    assert!(last.details.starts_with("Wednesday, December 23, 11:30 · 15 min · Bia\nPart "), "{}", last.details);
    assert!(last.files[0].0.starts_with("daily-2026-12-23-part-"), "{}", last.files[0].0);
}

#[test]
fn trying_a_channel_posts_words_and_says_what_went_wrong() {
    let b = bench(20 * MIB).chosen(false);
    assert_eq!(b.ask("test-channel", json!({ "id": DAILY })), Value::Null);
    assert!(b.posted()[0].headline.contains("Kikimimi") && b.posted()[0].files.is_empty());
    b.discord.fail_next(Trouble::Gone);
    assert_eq!(b.ask("test-channel", json!({ "id": DAILY })), json!({ "trouble": { "kind": "gone" } }));
}

#[test]
fn the_screen_lists_what_repeats_and_what_was_chosen() {
    let b = bench(20 * MIB);
    b.ended(&daily(T0, 15));
    assert_eq!(b.ask("sending", Value::Null)["meetings"], json!([]), "one day is not a series");
    let b = b.chosen(true);
    let once = b.ask("sending", Value::Null)["meetings"][0].clone();
    assert_eq!([&once["days"], &once["channel"], &once["transcript"]], [&json!(1), &json!(DAILY), &json!(true)]);
    let second = daily(T0 + 24 * 60 * MINUTE, 15);
    b.ended(&second);
    let last = b.ask("sending", Value::Null)["meetings"][0]["last_sent"].clone();
    assert_eq!([&last["id"], &last["deliveries"][0]["state"]["is"]], [&json!(second.id), &json!("waiting")]);
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": null }));
    let daily = b.ask("sending", Value::Null)["meetings"][0].clone();
    assert_eq!([&daily["title"], &daily["every"]], [&json!("Daily"), &Value::Null]);
    assert_eq!(
        [&daily["rhythm"]["every"], &daily["minute"], &daily["channel"]],
        [&json!("day"), &json!(690), &Value::Null]
    );
}

#[test]
fn a_channel_that_was_removed_gets_nothing() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    let next = daily(T0 + 24 * 60 * MINUTE, 15);
    assert_eq!(b.sending.destination(&next.id, &next.code, None)["channel"]["id"], DAILY);
    b.ask("remove-channel", json!({ "id": DAILY }));
    let last = b.told.lock().unwrap().last().cloned().unwrap();
    assert_eq!([&last["id"], &last["deliveries"][0]["state"]["why"]], [&json!(call.id), &json!("cancelled")]);
    assert!(!b.turn());
    assert_eq!(b.state(&call)["why"], "cancelled");
    assert_eq!(b.sending.destination(&next.id, &next.code, None), Value::Null);
}

#[test]
fn a_meeting_that_goes_elsewhere_takes_what_waits_along() {
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.ended(&call);
    b.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    b.ask("add-channel", json!({ "id": SLACK }));
    b.ask("choose-channel", json!({ "code": call.code, "channel": SLACK, "transcript": true }));
    let last = b.told.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last["id"], json!(call.id), "whoever is looking at it is told");
    let states: Vec<_> = last["deliveries"].as_array().unwrap().iter().map(|d| d["state"]["is"].clone()).collect();
    assert_eq!(states, ["held", "waiting"]);
    b.ask("choose-channel", json!({ "code": call.code, "channel": null }));
    assert!(!b.turn() && b.posted().is_empty());
}

#[test]
fn what_is_said_while_the_video_is_made_still_counts() {
    // The transcript is turned off, and it goes without it.
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.ended(&call);
    b.meanwhile("send", json!({ "id": call.id, "channel": DAILY, "transcript": false }));
    assert!(b.turn() && b.posted().is_empty(), "it stops, to go in another way");
    assert!(b.turn() && !b.turn());
    assert_eq!(b.files(), [["daily-2026-12-23.mp4"]]);

    // For the meeting too.
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.ended(&call);
    b.meanwhile("choose-channel", json!({ "code": call.code, "channel": DAILY, "transcript": false }));
    while b.turn() {}
    assert_eq!(b.files(), [["daily-2026-12-23.mp4"]]);

    // And that it is not to go at all.
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.ended(&call);
    b.meanwhile("hold", json!({ "id": call.id, "channel": DAILY }));
    while b.turn() {}
    assert_eq!((b.files().len(), b.state(&call)["is"].as_str()), (0, Some("held")));
}

#[test]
fn a_no_that_comes_after_the_last_file_is_too_late() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 61));
    b.ended(&call);
    let there = channel(DAILY, Service::Discord, 20 * MIB);
    let with_a_no_after = |files: u32| {
        let ports = SendPorts { store: &*b.store, clock: &*b.clock, maker: &*b.maker, messenger: &*b.discord };
        let (id, progress) = (&call.id, Progress::default());
        let errand = Errand { id, channel: &there, transcript: false, own_name: "", language: Portuguese, progress };
        send(&ports, &errand, &|news| !matches!(news, News::Moved(now) if now.posted == files))
    };
    assert_eq!(with_a_no_after(3), Err(MessengerError::Stopped));
    assert_eq!(with_a_no_after(4), Ok(()), "all of it is in the channel");
}

#[test]
fn a_transcript_asked_for_in_the_middle_goes_with_the_next_file_and_once() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 61));
    b.ended(&call);
    b.discord.fail_after(1, Trouble::Offline);
    b.turn();
    b.ask("send", json!({ "id": call.id, "channel": DAILY, "transcript": true }));
    b.turn();
    let how_many: Vec<usize> = b.files().iter().map(Vec::len).collect();
    assert_eq!(how_many, [1, 2, 1, 1]);
    assert_eq!(b.files()[1][1], "daily-2026-12-23.md");
}

#[test]
fn nothing_that_is_posted_has_the_meetings_code() {
    // Whoever reads the channel could knock at the next one with it.
    let (b, mut call) = (bench(20 * MIB).chosen(true), daily(T0, 61));
    call.title = String::new();
    b.ended(&call);
    b.turn();
    let (posted, code) = (b.posted(), call.code.as_str());
    let words = |post: &Posted| format!("{}\n{}", post.headline, post.details);
    assert_eq!((posted.len(), posted[0].headline.as_str()), (4, "Google Meet"));
    assert!(posted.iter().all(|post| !words(post).contains(code)));
    let files: Vec<_> = posted.iter().flat_map(|post| &post.files).collect();
    assert!(files.iter().all(|(name, _)| name.starts_with("google-meet-2026-12-23") && !name.contains(code)));
    let (_, transcript) = files.iter().find(|(name, _)| name.ends_with(".md")).unwrap();
    let transcript = String::from_utf8(transcript.clone()).unwrap();
    assert!(
        transcript.starts_with("# Google Meet\n\nquarta, 23 de dezembro, 11:30 · 1 h 01 min · Bia\n"),
        "{transcript}"
    );
    assert!(transcript.contains("Bom dia.") && !transcript.contains(code));
}

#[test]
fn a_user_whose_name_nobody_knew_is_not_you_in_the_channel() {
    let posted_by = |own_name: &str| {
        let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
        let line =
            |speaker: &str, is_self| Line { start: 0, end: 900, speaker: speaker.into(), is_self, text: "Oi.".into() };
        let transcript = Transcript { lines: vec![line("Você", true), line("Bia", false)] };
        b.store.create(&call).unwrap();
        b.store.save_transcript(&call.id, &transcript).unwrap();
        b.catalog.index(&call, &transcript).unwrap();
        b.sending.enlist(&call.id);
        b.sending.turn(own_name, Portuguese, &|_| false);
        let posted = b.posted();
        assert!(!String::from_utf8_lossy(&posted[0].files[1].1).contains("Você"));
        posted[0].details.rsplit(" · ").next().unwrap().to_string()
    };
    assert_eq!(posted_by(""), "Quem gravou e Bia");
    assert_eq!(posted_by("Davi"), "Davi e Bia", "it may be known by now");
}

#[test]
fn what_the_user_said_while_muted_in_a_huddle_stays_here() {
    let b = bench(20 * MIB).chosen(false);
    let mut call = Recording::begin(MeetingCode::huddle(), String::new(), T0);
    (call.state, call.duration, call.seekable) = (RecordingState::Finished, 15 * MINUTE, true);
    b.store.create(&call).unwrap();
    for (at, speaks) in [(0, false), (10_500, true), (13_500, false)] {
        let tile = |name: &str, is_user, speaks| Tile { name: name.into(), is_user, speaks };
        let window =
            Some(Window { title: String::new(), tiles: vec![tile("Davi", true, speaks), tile("Bia", false, false)] });
        let seen = Sighting { microphone: true, playing: true, window };
        b.store.append_event(&call.id, &FeedEvent::Huddle { t: T0 + at, seen }).unwrap();
    }
    let line = |start: i64, speaker: &str, text: &str| {
        let is_self = speaker == "Davi";
        Line { start, end: start + 2000, speaker: speaker.into(), is_self, text: text.into() }
    };
    let lines = vec![
        line(0, "Bia", "Bom dia."),
        line(10_000, "Davi", "O deploy saiu."),
        line(60_000, "Davi", "Fecha a porta?"),
    ];
    b.store.save_transcript(&call.id, &Transcript { lines }).unwrap();
    b.ask("send", json!({ "id": call.id, "channel": DAILY, "transcript": true }));
    // It is looked at before what was made goes away.
    b.discord.fail_next(Trouble::Offline);
    b.turn();
    let own_voice = b.maker.made.lock().unwrap()[&call.id].own_voice.clone();
    assert_eq!(own_voice, [Stretch { from: 9500, to: 12_000 }], "nor is it in the video");
    let heard = Transcript { lines: b.store.transcript(&call.id).unwrap().lines[..2].to_vec() };
    let seen = faces(&b.store.load(&call.id).unwrap(), &b.store.events(&call.id).unwrap(), &heard, "Davi");
    assert_eq!(b.maker.made.lock().unwrap()[&call.id].faces, seen, "nor is it shown that they spoke");
    b.clock.set(T0 + 60 * MINUTE);
    assert!(b.turn());
    let files = &b.posted()[0].files;
    let (_, text) = files.iter().find(|(name, _)| name.ends_with(".md")).unwrap();
    let text = String::from_utf8(text.clone()).unwrap();
    assert!(text.contains("O deploy saiu.") && !text.contains("Fecha a porta?"), "{text}");
    assert_eq!(b.store.transcript(&call.id).unwrap().lines.len(), 3, "here it is whole");
}

#[test]
fn a_transcript_with_nothing_in_it_is_not_sent() {
    let (b, call) = (bench(20 * MIB).chosen(true), daily(T0, 15));
    b.store.create(&call).unwrap();
    b.ask("send", json!({ "id": call.id, "channel": DAILY, "transcript": true }));
    b.turn();
    assert_eq!(b.files(), [["daily-2026-12-23.mp4"]]);
}

#[test]
fn a_size_the_user_lowers_counts_for_what_is_on_its_way() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    b.discord.fail_next(Trouble::Busy);
    b.turn();
    b.ask("describe-channel", json!({ "id": DAILY, "name": "", "limit": 6 * MIB }));
    b.clock.set(T0 + 10 * MINUTE);
    b.turn();
    assert_eq!(b.state(&call)["is"], "sent");
    assert!(b.posted().iter().all(|m| m.files[0].1.len() as u64 <= 6 * MIB));
}

#[test]
fn a_call_with_no_captions_and_no_camera_had_company_when_the_page_showed_somebody() {
    let (b, alone, with_bia) = (bench(20 * MIB).chosen(false), daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    let tile = |t: i64, participant: &str, name: &str| FeedEvent::Tile {
        t,
        participant: participant.into(),
        name: name.into(),
        track: None,
    };
    for call in [&alone, &with_bia] {
        b.store.create(call).unwrap();
        b.store.append_event(&call.id, &tile(call.started_at, "1", "You")).unwrap();
    }
    b.store.append_event(&with_bia.id, &tile(T0 + 61 * MINUTE, "2", "Bia")).unwrap();
    b.sending.enlist(&alone.id);
    b.sending.enlist(&with_bia.id);
    assert_eq!(b.state(&alone), json!({ "is": "held", "why": "alone" }));
    assert_eq!(b.state(&with_bia)["is"], "waiting");
}

#[test]
fn a_channel_chosen_after_the_user_left_is_for_the_next_call() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0 - 15 * MINUTE, 15));
    let goes_to = |left| b.sending.destination(&call.id, &call.code, left)["channel"]["id"].clone();
    assert_eq!([goes_to(None), goes_to(Some(T0))], [json!(DAILY), json!(DAILY)]);
    assert_eq!(goes_to(Some(T0 - 1)), Value::Null, "it was chosen a moment too late");
}

#[test]
fn a_full_disk_posts_nothing_it_would_post_again() {
    let (b, call) = (bench(20 * MIB).chosen(false), daily(T0, 15));
    b.ended(&call);
    b.outbox.is_full(true);
    b.turn();
    assert!(b.posted().is_empty());
    assert_eq!(b.state(&call), json!({ "is": "failed", "why": { "kind": "disk_full" } }));
    // An order that cannot be written down is refused, and is not done behind the user's back.
    let order = json!({ "id": call.id, "channel": DAILY, "transcript": false });
    assert!(b.asked("send", &order).is_err() && !b.turn());
    let choice = json!({ "code": call.code, "channel": null });
    assert!(b.asked("choose-channel", &choice).is_err());
    let next = daily(T0 + 24 * 60 * MINUTE, 15);
    assert_eq!(b.sending.destination(&next.id, &next.code, None)["channel"]["id"], DAILY);
    b.outbox.is_full(false);
    b.ask("send", order);
    assert!(b.turn() && b.posted().len() == 1);
}

#[test]
fn what_the_user_stops_is_stopped_even_with_a_full_disk_and_is_written_down_later() {
    let (b, call, other) = (bench(20 * MIB).chosen(false), daily(T0, 15), daily(T0 + 60 * MINUTE, 15));
    b.ended(&call);
    b.ended(&other);
    b.outbox.is_full(true);
    b.ask("hold", json!({ "id": call.id, "channel": DAILY }));
    b.ask("remove-channel", json!({ "id": DAILY }));
    assert!(!b.turn() && b.posted().is_empty());
    assert_eq!(b.outbox.load().unwrap().waiting().len(), 2, "the disk does not know yet");
    b.outbox.is_full(false);
    b.turn();
    let kept = b.outbox.load().unwrap();
    assert!(kept.waiting().is_empty() && kept.channels.is_empty());
}

#[test]
fn a_new_key_of_a_workspace_is_for_the_channels_that_are_here() {
    let b = bench(20 * MIB);
    b.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    b.ask("add-channel", json!({ "id": SLACK }));
    b.ask("choose-channel", json!({ "code": "aaa-aaaa-aaa", "channel": SLACK, "transcript": true }));
    let mut outbox = b.outbox.load().unwrap();
    outbox.channels[0].key = Secret::new("a token");
    b.outbox.save(&outbox).unwrap();
    let again = with(MemoryVideoMaker::default(), MemoryMessenger::default(), b.outbox.clone());
    let key = || b.outbox.load().unwrap().channels[0].key.reveal().to_string();
    again.ask("open-channels", json!({ "service": "slack" }));
    assert_eq!(key(), "a token", "the one that is here opened them, and there is nothing to change");
    again.ask("open-channels", json!({ "service": "slack", "key": "a token" }));
    assert_eq!(key(), "the key", "what the channels came with");
    assert_eq!(again.ask("sending", Value::Null)["meetings"][0]["channel"], SLACK, "and the meeting stays");
}
