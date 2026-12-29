//! The desk's post office: what the screens ask about channels, and the sending itself, one recording at a time on a
//! thread of its own.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::application::library;
use crate::application::send::{send, Errand, News, SendPorts};
use crate::domain::language::Language;
use crate::domain::meeting::MeetingCode;
use crate::domain::message::trial;
use crate::domain::outbox::{had_company, Channel, ChannelId, Delivery, Outbox, Rule, Service, Trouble};
use crate::domain::recording::{RecordingId, RecordingState};
use crate::domain::EpochMs;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::messenger::{Messenger, MessengerError, Post};
use crate::ports::driven::outbox_store::OutboxStore;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::video_maker::VideoMaker;
use crate::ports::driven::StorageError;

/// Between two pieces of a file, while there is a call: it leaves most of the connection to the call. How often it is
/// looked at whether the call has ended, too, when there is a video to make for the channel.
const PAUSE_IN_A_CALL: Duration = Duration::from_millis(120);

pub struct SendingPorts {
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub clock: Arc<dyn Clock>,
    pub outbox: Arc<dyn OutboxStore>,
    pub maker: Arc<dyn VideoMaker>,
    pub discord: Arc<dyn Messenger>,
    pub slack: Arc<dyn Messenger>,
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
}

pub struct Sending {
    ports: SendingPorts,
    outbox: Mutex<Outbox>,
    /// What is kept on the disk is older than what is here, because there was no room for it.
    unsaved: AtomicBool,
    /// What the last key opened. The user takes channels out of these, and a screen never sees a key.
    offered: Mutex<Vec<Channel>>,
    /// What is on its way at this moment.
    now: Mutex<Option<(RecordingId, ChannelId, News)>>,
    in_a_call: AtomicBool,
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

fn trouble(error: MessengerError) -> Value {
    let why = match error {
        MessengerError::Failed { why, .. } => why,
        MessengerError::Stopped => Trouble::Busy,
    };
    json!({ "trouble": why })
}

/// A channel as a screen may see it.
fn face(channel: &Channel) -> Value {
    json!({
        "id": channel.id,
        "service": channel.service,
        "name": channel.name,
        "team": channel.team,
        "private": channel.private,
        "limit": channel.limit,
    })
}

impl Sending {
    pub fn new(ports: SendingPorts) -> Self {
        let outbox = ports.outbox.load().unwrap_or_default();
        ports.maker.keep_only(&outbox.waiting());
        Self {
            ports,
            outbox: Mutex::new(outbox),
            unsaved: AtomicBool::new(false),
            offered: Mutex::new(Vec::new()),
            now: Mutex::new(None),
            in_a_call: AtomicBool::new(false),
        }
    }

    fn outbox(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().expect("the outbox's lock")
    }

    /// What the user asks for: all of it, or nothing when it cannot be written down.
    fn change<T>(&self, act: impl FnOnce(&mut Outbox) -> T) -> Result<T, String> {
        let mut outbox = self.outbox();
        let mut changed = outbox.clone();
        let done = act(&mut changed);
        self.ports.outbox.save(&changed).map_err(text)?;
        *outbox = changed;
        self.unsaved.store(false, Ordering::Relaxed);
        Ok(done)
    }

    /// What happened. It is so even when the disk has no room for it, and is written down as soon as there is some.
    fn note<T>(&self, act: impl FnOnce(&mut Outbox) -> T) -> Result<T, StorageError> {
        let mut outbox = self.outbox();
        let done = act(&mut outbox);
        let saved = self.ports.outbox.save(&outbox);
        self.unsaved.store(saved.is_err(), Ordering::Relaxed);
        saved.map(|()| done)
    }

    fn messenger(&self, service: Service) -> &dyn Messenger {
        match service {
            Service::Discord => self.ports.discord.as_ref(),
            Service::Slack => self.ports.slack.as_ref(),
        }
    }

    /// Whether there is a call now, which comes first.
    pub fn call_is_on(&self, on: bool) {
        if self.in_a_call.swap(on, Ordering::Relaxed) == on {
            return;
        }
        let now = self.now.lock().expect("the lock of what is on its way").clone();
        if let Some((id, ..)) = now {
            self.told(&id);
        }
    }

    /// Puts a finished recording on its way, when its meeting has a channel. Every recording comes by here again each time
    /// the app opens, so one that is not wanted costs as little as it can.
    pub fn enlist(&self, id: &RecordingId) {
        let store = self.ports.store.as_ref();
        let Ok(recording) = store.load(id) else { return };
        if !self.outbox().wants(&recording) {
            return;
        }
        let (transcript, events) = (store.transcript(id).unwrap_or_default(), store.events(id).unwrap_or_default());
        let company = had_company(&recording, &transcript, &events);
        let now = self.ports.clock.now();
        let _ = self.note(|outbox| outbox.enlist(&recording, company, now));
        self.told(id);
    }

    pub fn forget(&self, id: &RecordingId) {
        let _ = self.note(|outbox| outbox.forget(id));
    }

    /// A recording has begun. When it is the rest of a call that the user kept out of its channel, it stays out too: the
    /// page was loaded again, or they left and came back.
    pub fn began(&self, id: &RecordingId) {
        let Ok(recording) = self.ports.store.load(id) else { return };
        let Some(before) = self.outbox().kept_before(&recording) else { return };
        let Ok(before) = self.ports.store.load(&before) else { return };
        let now = self.ports.clock.now();
        let _ = self.note(|outbox| outbox.keep_out(&recording, &before, now));
    }

    /// Sends the first recording whose time has come. `false` when there was none. One whose own video `is_coming` waits
    /// for that: most channels take the same file.
    pub fn turn(&self, own_name: &str, language: Language, is_coming: &dyn Fn(&RecordingId) -> bool) -> bool {
        if self.unsaved.load(Ordering::Relaxed) {
            let _ = self.note(|_| ());
        }
        let Some((id, channel, delivery)) = self.due(is_coming) else { return false };
        let ports = SendPorts {
            store: self.ports.store.as_ref(),
            clock: self.ports.clock.as_ref(),
            maker: self.ports.maker.as_ref(),
            messenger: self.messenger(channel.service),
        };
        let errand = Errand {
            id: &id,
            channel: &channel,
            transcript: delivery.transcript,
            own_name,
            language,
            progress: delivery.progress,
        };
        let done = match send(&ports, &errand, &|news| self.hear(&id, &channel.id, &delivery, news)) {
            Err(MessengerError::Stopped) if self.unsaved.load(Ordering::Relaxed) => Err(Trouble::DiskFull.into()),
            done => done,
        };
        *self.now.lock().expect("the lock of what is on its way") = None;
        let now = self.ports.clock.now();
        let _ = self.note(|outbox| match done {
            Ok(()) => outbox.sent(&id, &channel.id, now),
            Err(MessengerError::Failed { why, after }) => outbox.failed(&id, &channel.id, why, after, now),
            // It was cancelled, its recording is gone, or the next turn sends it in another way. The outbox knows.
            Err(MessengerError::Stopped) => {}
        });
        self.tidy();
        self.told(&id);
        true
    }

    /// Erases what was made of every recording that is not on its way.
    pub fn tidy(&self) {
        let waiting = self.outbox().waiting();
        self.ports.maker.keep_only(&waiting);
    }

    /// Whether something is on its way, or its time has come.
    pub fn is_at_work(&self) -> bool {
        let is_sending = self.now.lock().expect("the lock of what is on its way").is_some();
        is_sending || self.due(&|_| false).is_some()
    }

    fn due(&self, is_coming: &dyn Fn(&RecordingId) -> bool) -> Option<(RecordingId, Channel, Delivery)> {
        let outbox = self.outbox();
        let rewritten = |id: &RecordingId| self.ports.store.load(id).map_or(true, |recording| recording.seekable);
        // The files of one that has just ended are being rewritten, and it waits for that. Without the tool that does it
        // there is nothing to wait for, and the sending says what is missing.
        let ready = |id: &RecordingId| if rewritten(id) { !is_coming(id) } else { !self.ports.maker.can_make() };
        // One whose channel is not here any more keeps nobody waiting.
        let known = |(id, delivery): (&RecordingId, &Delivery)| {
            Some((id.clone(), outbox.channel(&delivery.channel)?.clone(), delivery.clone()))
        };
        let mut waiting = outbox.due(self.ports.clock.now()).filter(|(id, _)| ready(id));
        waiting.find_map(known)
    }

    /// Notes how the work goes. `false` when it should end: nobody wants it any more, it is wanted in another way, or how
    /// far it is cannot be written down, and it would be posted twice.
    fn hear(&self, id: &RecordingId, to: &ChannelId, asked: &Delivery, news: News) -> bool {
        let noted = match news {
            News::Moved(progress) => self.note(|outbox| outbox.progress(id, to, progress)).is_ok(),
            News::Posting(_) if self.in_a_call.load(Ordering::Relaxed) => {
                thread::sleep(PAUSE_IN_A_CALL);
                true
            }
            _ => true,
        };
        let changed = {
            let mut now = self.now.lock().expect("the lock of what is on its way");
            let doing = match (news, now.take()) {
                // How much is there already says nothing of what is being done.
                (News::Moved(_), Some((_, _, doing))) => doing,
                (News::Moved(_), None) => News::Making(0),
                (news, before) => {
                    *now = before;
                    news
                }
            };
            let new = Some((id.clone(), to.clone(), doing));
            std::mem::replace(&mut *now, new.clone()) != new
        };
        if changed {
            self.told(id);
        }
        let as_asked = |now: &Delivery| now.is_waiting() && now.transcript == asked.transcript;
        let is_wanted = || self.outbox().delivery(id, to).is_some_and(as_asked);
        // The recording of the call has the disk and the computer to itself. A video goes on when this is answered.
        while matches!(news, News::Making(_)) && self.in_a_call.load(Ordering::Relaxed) && is_wanted() {
            thread::sleep(PAUSE_IN_A_CALL);
        }
        noted && is_wanted()
    }

    fn told(&self, id: &RecordingId) {
        (self.ports.tell)(json!({ "kind": "deliveries", "id": id, "deliveries": self.deliveries(id) }));
    }

    /// How each sending of a recording went, or goes.
    pub fn deliveries(&self, id: &RecordingId) -> Value {
        let now = self.now.lock().expect("the lock of what is on its way").clone();
        let deliveries = self.outbox().deliveries.get(id).cloned().unwrap_or_default();
        let making = if self.in_a_call.load(Ordering::Relaxed) { "after_the_call" } else { "making" };
        let shown = deliveries.iter().map(|delivery| {
            let mut shown = json!(delivery);
            shown["doing"] = match &now {
                Some((of, to, News::Making(share))) if of == id && *to == delivery.channel => {
                    json!({ making: share })
                }
                Some((of, to, News::Posting(share))) if of == id && *to == delivery.channel => {
                    json!({ "posting": share })
                }
                _ => Value::Null,
            };
            shown
        });
        shown.collect()
    }

    /// Where the recording of a call goes when it ends. Nowhere, when the user said so during the call, or chose the
    /// channel after they had `left` it.
    pub fn destination(&self, id: &RecordingId, code: &MeetingCode, left: Option<EpochMs>) -> Value {
        let outbox = self.outbox();
        let in_time = |rule: &&Rule| left.is_none_or(|left| left >= rule.since);
        let rule = outbox.rules.get(code).filter(in_time);
        let rule = rule.filter(|_| !outbox.is_settled(id));
        let to = rule.and_then(|rule| Some((outbox.channel(&rule.channel)?, rule.transcript)));
        to.map_or(Value::Null, |(channel, transcript)| json!({ "channel": face(channel), "transcript": transcript }))
    }

    /// Answers a screen. `None` for a question that is not of this place.
    pub fn ask(&self, what: &str, data: &Value, language: Language) -> Option<Result<Value, String>> {
        Some(match what {
            "sending" => self.state(),
            "open-channels" => self.open_channels(data),
            "add-channel" => self.add_channel(data),
            "describe-channel" => self.describe_channel(data),
            "remove-channel" => self.remove_channel(data),
            "test-channel" => self.test_channel(data, language),
            "choose-channel" => self.choose_channel(data),
            "send" => self.send_by_hand(data),
            "hold" => self.hold(data),
            _ => return None,
        })
    }

    fn state(&self) -> Result<Value, String> {
        let outbox = self.outbox().clone();
        let channels: Vec<Value> = outbox.channels.iter().map(face).collect();
        let chosen: Vec<MeetingCode> = outbox.rules.keys().cloned().collect();
        let meetings = library::repeated(self.ports.catalog.as_ref(), self.ports.clock.as_ref(), &chosen);
        let meetings = meetings.map_err(text)?.into_iter().map(|series| {
            let mut shown = json!(series);
            let rule = outbox.rules.get(&series.code);
            shown["channel"] = json!(rule.map(|rule| &rule.channel));
            shown["transcript"] = json!(rule.is_some_and(|rule| rule.transcript));
            // How the last one went, so that a channel that stopped taking them does not go unseen.
            let last = outbox.last_of(&series.code);
            shown["last_sent"] = json!(last.map(|(id, deliveries)| json!({ "id": id, "deliveries": deliveries })));
            shown
        });
        let meetings: Vec<Value> = meetings.collect();
        Ok(json!({ "can_make": self.ports.maker.can_make(), "channels": channels, "meetings": meetings }))
    }

    pub fn page_for_key(&self, data: &Value, language: Language) -> Result<String, String> {
        Ok(self.messenger(service(data)?).page_for_key(language))
    }

    /// The channels that a key opens. With no key, the ones of a workspace that is already here.
    fn open_channels(&self, data: &Value) -> Result<Value, String> {
        let service = service(data)?;
        let known = self.outbox().channels.iter().find(|c| c.service == service).map(|c| c.key.reveal().to_string());
        let key = data["key"].as_str().map(str::to_string).or(known).ok_or("there is no key")?;
        Ok(match self.messenger(service).open(&key) {
            Ok(channels) => {
                if data["key"].is_string() {
                    self.change(|outbox| outbox.renew(&channels))?;
                }
                let shown: Vec<Value> = channels.iter().map(face).collect();
                *self.offered.lock().expect("the offered channels' lock") = channels;
                json!({ "channels": shown })
            }
            Err(error) => trouble(error),
        })
    }

    fn add_channel(&self, data: &Value) -> Result<Value, String> {
        let id = channel_id(data, "id")?;
        let offered = self.offered.lock().expect("the offered channels' lock").iter().find(|c| c.id == id).cloned();
        let channel = offered.ok_or("that channel was not opened")?;
        self.change(|outbox| outbox.add(channel)).map(|()| Value::Null)
    }

    fn describe_channel(&self, data: &Value) -> Result<Value, String> {
        let id = channel_id(data, "id")?;
        let limit = data["limit"].as_u64().filter(|limit| *limit > 0).ok_or("that is not a size")?;
        self.known(self.change(|outbox| outbox.describe(&id, data["name"].as_str().unwrap_or(""), limit))?)
    }

    fn known(&self, there: bool) -> Result<Value, String> {
        there.then_some(Value::Null).ok_or_else(|| "there is no such channel".to_string())
    }

    /// Whatever the disk says: nothing more goes to a channel that the user took away.
    fn remove_channel(&self, data: &Value) -> Result<Value, String> {
        let id = channel_id(data, "id")?;
        let going = self.outbox().waiting();
        let _ = self.note(|outbox| outbox.remove(&id));
        going.iter().for_each(|id| self.told(id));
        Ok(Value::Null)
    }

    fn test_channel(&self, data: &Value, language: Language) -> Result<Value, String> {
        let id = channel_id(data, "id")?;
        let channel = self.outbox().channel(&id).cloned().ok_or("there is no such channel")?;
        let [headline, details] = trial(language).map(String::from);
        let post = Post { headline, details, files: vec![] };
        Ok(match self.messenger(channel.service).post(&channel, &post, &|_| true) {
            Ok(()) => Value::Null,
            Err(error) => trouble(error),
        })
    }

    fn choose_channel(&self, data: &Value) -> Result<Value, String> {
        let code = data["code"].as_str().and_then(MeetingCode::parse).ok_or("that is not a meeting")?;
        let to = data["channel"].as_str().map(|id| (ChannelId(id.into()), data["transcript"] == true));
        let (now, going) = (self.ports.clock.now(), self.outbox().waiting());
        let there = self.change(|outbox| outbox.choose(code, to, now))?;
        // What was on its way because of the last choice may go elsewhere now.
        going.iter().for_each(|id| self.told(id));
        self.known(there)
    }

    fn send_by_hand(&self, data: &Value) -> Result<Value, String> {
        let (id, to) = (recording_id(data)?, channel_id(data, "channel")?);
        if self.ports.store.load(&id).map_err(text)?.state != RecordingState::Finished {
            return Err("it is still being recorded".into());
        }
        // What its meeting has for it comes first, so that this one is beside that and not in its place.
        self.enlist(&id);
        let now = self.ports.clock.now();
        self.known(self.change(|outbox| outbox.ask(&id, &to, data["transcript"] == true, now))?)?;
        self.told(&id);
        Ok(Value::Null)
    }

    fn hold(&self, data: &Value) -> Result<Value, String> {
        let (id, to) = (recording_id(data)?, channel_id(data, "channel")?);
        let now = self.ports.clock.now();
        // Whatever the disk says: the one thing that must not happen is that it goes.
        let _ = self.note(|outbox| outbox.cancel(&id, &to, now));
        self.told(&id);
        Ok(Value::Null)
    }
}

fn service(data: &Value) -> Result<Service, String> {
    serde_json::from_value(data["service"].clone()).map_err(text)
}

fn channel_id(data: &Value, name: &str) -> Result<ChannelId, String> {
    data[name].as_str().map(|id| ChannelId(id.into())).ok_or_else(|| "that is not a channel".to_string())
}

fn recording_id(data: &Value) -> Result<RecordingId, String> {
    data["id"].as_str().and_then(RecordingId::parse).ok_or_else(|| "that is not a recording".to_string())
}
