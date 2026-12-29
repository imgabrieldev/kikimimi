//! What the app's own screens ask, whatever window shows them: one question by name, one JSON answer.
//! It also gives each finished recording to the slow work, off the thread that records.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use super::accounts::{Reception, ReceptionPorts};
use super::huddles::Huddles;
use super::sending::{Sending, SendingPorts};
use super::updates::{Updating, UpdatingPorts};
use super::videos::{Videos, VideosPorts};
use super::words::{Words, WordsPorts};
use crate::application::complete::{complete, finished, BackupState};
use crate::application::huddles::HuddlePorts;
use crate::application::live::{LivePorts, LiveRecorder, Notice};
use crate::application::{library, recover};
use crate::domain::account::AccountId;
use crate::domain::faces::{shows_screen, Face};
use crate::domain::feed::{FeedEvent, TrackMedia};
use crate::domain::language::Language;
use crate::domain::pages::{Landed, Page};
use crate::domain::recording::{Recording, RecordingId};
use crate::domain::schedule::{is_one_near, ScheduledMeeting};
use crate::domain::settings::{Look, Settings};
use crate::domain::update::{Moment, Scene};
use crate::domain::video::Stretch;
use crate::ports::driven::account_pages::AccountPages;
use crate::ports::driven::account_store::AccountStore;
use crate::ports::driven::backup::Backup;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::downloads::Downloads;
use crate::ports::driven::huddle_feed::HuddleFeed;
use crate::ports::driven::idle_time::IdleTime;
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::meeting_feed::MeetingFeed;
use crate::ports::driven::messenger::Messenger;
use crate::ports::driven::outbox_store::OutboxStore;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::schedule::{Schedule, ScheduleError};
use crate::ports::driven::settings_store::SettingsStore;
use crate::ports::driven::transcriber::Transcriber;
use crate::ports::driven::updates::Updates;
use crate::ports::driven::video_maker::VideoMaker;
use crate::ports::driven::StorageError;

const HOUR_MS: i64 = 3_600_000;
/// How often it is looked at whether something can be made, sent, written down or fetched now.
const MAKING_EVERY: Duration = Duration::from_secs(20);
/// How often it is looked at whether the last pieces of a call have come.
const LAST_PIECES_EVERY: Duration = Duration::from_millis(100);

pub type BackupInto = Box<dyn Fn(&str) -> Box<dyn Backup> + Send + Sync>;

pub struct DeskPorts {
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub feed: Arc<dyn MeetingFeed>,
    pub clock: Arc<dyn Clock>,
    pub finisher: Arc<dyn MediaFinisher>,
    pub schedule: Arc<dyn Schedule>,
    pub accounts: Arc<dyn AccountStore>,
    pub pages: Arc<dyn AccountPages>,
    pub settings: Arc<dyn SettingsStore>,
    pub outbox: Arc<dyn OutboxStore>,
    pub maker: Arc<dyn VideoMaker>,
    pub downloads: Arc<dyn Downloads>,
    pub huddles: Arc<dyn HuddleFeed>,
    /// macOS's own.
    pub apple: Arc<dyn Transcriber>,
    pub parakeet: Arc<dyn Transcriber>,
    pub discord: Arc<dyn Messenger>,
    pub slack: Arc<dyn Messenger>,
    pub updates: Arc<dyn Updates>,
    pub idle: Arc<dyn IdleTime>,
    /// How the app's window is, or will be in a moment.
    pub scene: Arc<dyn Fn() -> Scene + Send + Sync>,
    /// Ends the app, after what is being recorded is whole on the disk.
    pub quit: Arc<dyn Fn() + Send + Sync>,
    /// The computer's own. The user may choose another.
    pub language: Language,
    /// What is spoken in the calls, until the user says it.
    pub spoken: &'static str,
    /// The backup into a folder the user chose.
    pub backup_into: BackupInto,
    /// Shows an address in the user's browser.
    pub show: Box<dyn Fn(&str) + Send + Sync>,
    /// Tells the screens something they did not ask.
    pub tell: Arc<dyn Fn(Value) + Send + Sync>,
    /// Where the recordings are, for the player to open their files.
    pub recordings: PathBuf,
}

pub struct Desk {
    ports: DeskPorts,
    recorder: Mutex<LiveRecorder>,
    settings: Mutex<Settings>,
    work: Mutex<Option<Sender<RecordingId>>>,
    reception: Reception,
    huddles: Huddles,
    words: Words,
    videos: Videos,
    sending: Sending,
    updating: Updating,
    /// How many things at this moment are between a call and what is made of it: recordings that are being completed or
    /// wait for it, and whatever is just being told.
    in_hand: AtomicUsize,
    /// Somebody listens to a recording. They need not touch anything for that.
    is_playing: AtomicBool,
    /// A field of the screens has something in it that is not saved.
    is_typing: AtomicBool,
    /// Wakes the threads that make, send, fetch and update.
    bells: Mutex<Vec<Sender<()>>>,
}

/// One more thing in hand, until this is gone.
struct InHand<'a>(&'a AtomicUsize);

impl<'a> InHand<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for InHand<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

impl Desk {
    /// Opens the desk: what a crash left open is finished first, and what was left undone is done.
    pub fn open(ports: DeskPorts) -> Result<Arc<Self>, String> {
        let kept = ports.settings.load().unwrap_or_default();
        let settings = kept.unwrap_or_else(|| Settings::first(ports.spoken));
        let live = LivePorts {
            store: ports.store.clone(),
            catalog: ports.catalog.clone(),
            feed: ports.feed.clone(),
            clock: ports.clock.clone(),
        };
        recover::recover_interrupted(ports.store.as_ref(), ports.catalog.as_ref(), &settings.own_name).map_err(text)?;
        let mut kept = finished(ports.store.as_ref()).map_err(text)?;
        kept.reverse();
        let indexed: Vec<_> = ports.catalog.list().map_err(text)?.into_iter().map(|summary| summary.id).collect();
        if kept != indexed {
            match recover::rebuild_catalog(ports.store.as_ref(), ports.catalog.as_ref()) {
                // Without room the list lacks some until the next start. Here the user can delete something.
                Ok(()) | Err(StorageError::Full) => {}
                Err(error) => return Err(text(error)),
            }
        }
        let reception = ReceptionPorts {
            pages: ports.pages.clone(),
            store: ports.accounts.clone(),
            clock: ports.clock.clone(),
            tell: ports.tell.clone(),
        };
        let of_huddles = HuddlePorts {
            store: ports.store.clone(),
            catalog: ports.catalog.clone(),
            feed: ports.huddles.clone(),
            clock: ports.clock.clone(),
        };
        let of_words = WordsPorts {
            store: ports.store.clone(),
            catalog: ports.catalog.clone(),
            clock: ports.clock.clone(),
            apple: ports.apple.clone(),
            parakeet: ports.parakeet.clone(),
            tell: ports.tell.clone(),
        };
        let words = Words::new(of_words, &settings, ports.spoken);
        let videos = Videos::new(VideosPorts {
            store: ports.store.clone(),
            clock: ports.clock.clone(),
            maker: ports.maker.clone(),
            downloads: ports.downloads.clone(),
            tell: ports.tell.clone(),
        });
        let sending = Sending::new(SendingPorts {
            store: ports.store.clone(),
            catalog: ports.catalog.clone(),
            clock: ports.clock.clone(),
            outbox: ports.outbox.clone(),
            maker: ports.maker.clone(),
            discord: ports.discord.clone(),
            slack: ports.slack.clone(),
            tell: ports.tell.clone(),
        });
        let updating = UpdatingPorts {
            updates: ports.updates.clone(),
            tell: ports.tell.clone(),
            scene: ports.scene.clone(),
            quit: ports.quit.clone(),
        };
        let quiet = Moment {
            now: ports.clock.now(),
            in_a_call: false,
            at_work: false,
            is_typing: false,
            is_meeting_near: None,
            untouched: None,
        };
        let desk = Arc::new(Self {
            updating: Updating::new(updating, settings.update_by_itself, quiet),
            in_hand: AtomicUsize::new(0),
            is_playing: AtomicBool::new(false),
            is_typing: AtomicBool::new(false),
            recorder: Mutex::new(LiveRecorder::new(live, settings.clone())),
            reception: Reception::new(reception, &settings.own_name),
            huddles: Huddles::new(of_huddles, settings.clone()),
            settings: Mutex::new(settings),
            work: Mutex::new(None),
            words,
            videos,
            sending,
            bells: Mutex::default(),
            ports,
        });
        // Oldest first, and all of them before anything is made: the call that ended last is the next.
        for id in kept.iter().rev() {
            desk.videos.enlist(id);
            desk.words.enlist(id);
        }
        desk.start_worker();
        desk.at_every_ring(Self::make_one);
        desk.at_every_ring(Self::fetch);
        desk.at_every_ring(|desk| desk.updating.turn(&|| desk.moment()));
        desk.start_looking();
        desk.complete_all();
        Ok(desk)
    }

    fn start_worker(self: &Arc<Self>) {
        let (sender, receiver) = channel::<RecordingId>();
        *self.work.lock().expect("the work's lock") = Some(sender);
        let desk = Arc::downgrade(self);
        std::thread::spawn(move || {
            for id in receiver {
                let Some(desk) = desk.upgrade() else { return };
                desk.complete(&id);
                desk.in_hand.fetch_sub(1, Ordering::SeqCst);
                desk.ring();
            }
        });
    }

    /// Does something on a thread of its own whenever the bell rings, and now and then without it. `true` is for one that
    /// did something, and may have more to do.
    fn at_every_ring(self: &Arc<Self>, act: fn(&Self) -> bool) {
        let (sender, receiver) = channel::<()>();
        self.bells.lock().expect("the bells' lock").push(sender);
        let desk = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            let Some(desk) = desk.upgrade() else { return };
            let did_something = act(&desk);
            drop(desk);
            if did_something {
                continue;
            }
            if receiver.recv_timeout(MAKING_EVERY) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            // Whatever it rang for is in its line already, so many rings are one.
            while receiver.try_recv().is_ok() {}
        });
    }

    fn ring(&self) {
        for bell in self.bells.lock().expect("the bells' lock").iter() {
            let _ = bell.send(());
        }
    }

    /// One video, one sending, and the words of one recording. They take minutes, and the copy of the next one does not
    /// wait for them. All that needs most of a computer comes by here, so that there is never more than one at a time.
    fn make_one(&self) -> bool {
        let own_name = self.settings().own_name;
        let language = self.language();
        let made_one = self.videos.turn(&own_name, language, &|id| self.words.is_coming(id));
        // Here, where nothing is being made: what is left of a video, and of a recording that was deleted.
        self.sending.tidy();
        let is_coming = |id: &RecordingId| self.videos.is_coming(id) || self.words.is_coming(id);
        let sent_one = self.sending.turn(&own_name, language, &is_coming);
        // The last of the three: somebody may wait for the call that has just ended.
        let wrote_one = self.words.turn(&own_name, language, &|id| {
            // Its copy lacks them.
            self.queue(id.clone());
        });
        made_one || sent_one || wrote_one
    }

    /// Whether the user has Slack here and wants its huddles. They come whenever they come, so the app has something to
    /// do then without its window too.
    pub fn waits_for_huddles(&self) -> bool {
        self.settings().huddles && self.huddles.has_slack()
    }

    /// What the words of calls and huddles need.
    fn fetch(&self) -> bool {
        self.words.fetch(&|huddles| {
            if huddles {
                self.waits_for_huddles()
            } else {
                self.settings().record_automatically
            }
        });
        false
    }

    /// Looks at Slack for as long as the app is open, on a computer that can hear its huddles.
    fn start_looking(self: &Arc<Self>) {
        if !self.huddles.can_hear() {
            return;
        }
        let desk = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            let Some(desk) = desk.upgrade() else { return };
            desk.look_at_slack();
            let rest = desk.huddles.rest();
            drop(desk);
            std::thread::sleep(rest);
        });
    }

    pub fn look_at_slack(&self) {
        self.hear_of_a_huddle(Huddles::look);
    }

    fn hear_of_a_huddle(&self, act: impl FnOnce(&Huddles) -> Vec<Notice>) {
        let _until_it_is_told = InHand::new(&self.in_hand);
        let notices = act(&self.huddles);
        self.hold_the_work();
        for notice in notices {
            match &notice {
                // Nothing of it is sent by itself.
                Notice::Saved { id } => {
                    self.videos.enlist(id);
                    self.words.enlist(id);
                    self.queue(id.clone());
                }
                Notice::AccountName { name } => self.known_as(name),
                _ => {}
            }
            (self.ports.tell)(json!(notice));
        }
    }

    fn known_as(&self, name: &str) {
        let settings = {
            let mut settings = self.settings.lock().expect("the settings' lock");
            settings.own_name = name.to_string();
            let _ = self.ports.settings.save(&settings);
            settings.clone()
        };
        self.recorder.lock().expect("the recorder's lock").set_settings(settings.clone());
        self.huddles.set_settings(settings);
    }

    /// Whatever can wait does so while a call is on, or a huddle.
    fn hold_the_work(&self) {
        let in_call = self.recorder.lock().expect("the recorder's lock").in_call();
        let on = match self.huddles.is_on_at_once() {
            _ if in_call => true,
            Some(is_on) => is_on,
            // Whoever has it in hand comes by here afterwards, and what a page says of a call does not wait for that.
            None => return,
        };
        self.sending.call_is_on(on);
        self.words.call_is_on(on);
        if self.videos.call_is_on(on) {
            self.ring();
        }
    }

    fn complete(&self, id: &RecordingId) {
        let folder = self.settings().backup_folder;
        let backup = (!folder.is_empty()).then(|| (self.ports.backup_into)(&folder));
        let ports = &self.ports;
        let (store, catalog) = (ports.store.as_ref(), ports.catalog.as_ref());
        let done = complete(store, catalog, ports.finisher.as_ref(), backup.as_deref(), id);
        let (state, why) = match done {
            Ok(BackupState::Done) => ("done", String::new()),
            Ok(BackupState::Off) => ("off", String::new()),
            Ok(BackupState::Waiting) => ("waiting", String::new()),
            Ok(BackupState::Later) => ("later", String::new()),
            // It was deleted in the meantime.
            Err(StorageError::Missing) => return,
            Err(error) => ("failed", error.to_string()),
        };
        (ports.tell)(json!({ "kind": "completed", "id": id, "backup": state, "why": why }));
        // Whatever came of the copy.
        self.videos.enlist(id);
        self.words.enlist(id);
        self.sending.enlist(id);
    }

    /// Finishes whatever is left of every recording: files to rewrite, copies to make.
    pub fn complete_all(&self) {
        for id in finished(self.ports.store.as_ref()).unwrap_or_default() {
            self.queue(id);
        }
    }

    fn queue(&self, id: RecordingId) {
        if let Some(work) = self.work.lock().expect("the work's lock").as_ref() {
            self.in_hand.fetch_add(1, Ordering::SeqCst);
            if work.send(id).is_err() {
                self.in_hand.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    /// A copy: a lock would be held to the end of the line that asks, and one line may ask for two of them.
    fn settings(&self) -> Settings {
        self.settings.lock().expect("the settings' lock").clone()
    }

    pub fn look(&self) -> Look {
        self.settings().look
    }

    /// What everything a person reads is in.
    pub fn language(&self) -> Language {
        self.settings().language.unwrap_or(self.ports.language)
    }

    fn with_recorder(&self, act: impl FnOnce(&mut LiveRecorder) -> Vec<Notice>) {
        let _until_it_is_told = InHand::new(&self.in_hand);
        let notices = act(&mut self.recorder.lock().expect("the recorder's lock"));
        self.hold_the_work();
        for notice in notices {
            match &notice {
                Notice::Recording { id, .. } => self.sending.began(id),
                Notice::Saved { id } => {
                    // Now, and not after the copy: the meeting may have another channel by then. And before the rest: when
                    // there is nothing to write down, the copy is made before this goes on.
                    self.sending.enlist(id);
                    self.videos.enlist(id);
                    self.words.enlist(id);
                    self.queue(id.clone());
                }
                Notice::AccountName { name } => self.known_as(name),
                _ => {}
            }
            (self.ports.tell)(json!(notice));
        }
    }

    pub fn event(&self, from: Page, event: FeedEvent) {
        let of_the_call = self.reception.hears(from, &event);
        if matches!(event, FeedEvent::Agenda { .. }) {
            self.new_agenda();
        } else if of_the_call {
            let account = self.reception.name_of_calling();
            self.with_recorder(|recorder| {
                recorder.set_account(account);
                recorder.event(event)
            });
        }
    }

    pub fn piece(&self, from: AccountId, track: &str, seq: u64, bytes: &[u8]) {
        if self.reception.is_calling(from) {
            self.with_recorder(|recorder| recorder.piece(track, seq, bytes));
        }
    }

    pub fn portrait(&self, from: AccountId, name: &str, picture: &[u8]) {
        if self.reception.is_calling(from) {
            self.with_recorder(|recorder| {
                recorder.portrait(name, picture);
                Vec::new()
            });
        }
    }

    /// The page of an account went away, or another one came in its place.
    pub fn page_lost(&self, from: AccountId) {
        if self.reception.is_calling(from) {
            self.with_recorder(LiveRecorder::page_lost);
        }
        self.page_came(from);
    }

    /// What the page of an account says is of the place it was sent to.
    pub fn page_came(&self, from: AccountId) {
        self.reception.came(from);
    }

    pub fn landed(&self, page: Page, landed: Landed) {
        self.reception.landed(page, landed);
    }

    pub fn sign_in_closed(&self, id: AccountId) {
        self.reception.sign_in_closed(id);
    }

    /// Whether the user looks at the call's tab.
    pub fn look_at_call(&self, at_call: bool) {
        self.reception.look(at_call);
    }

    /// Once a second.
    pub fn tick(&self) {
        self.with_recorder(LiveRecorder::tick);
        self.reception.tick(self.is_busy());
    }

    /// A call is on, or its recording still gets its last pieces.
    fn is_busy(&self) -> bool {
        let recorder = self.recorder.lock().expect("the recorder's lock");
        recorder.in_call() || recorder.current().is_some()
    }

    /// What is in the way of an update. ⚠️ The call first, and then what is made of it: the other way round, one that ends
    /// meanwhile would be in neither.
    fn moment(&self) -> Moment {
        let in_a_call = self.is_busy() || self.huddles.is_on() || self.reception.has_a_call_coming();
        let is_playing = self.is_playing.load(Ordering::Relaxed);
        Moment {
            now: self.ports.clock.now(),
            in_a_call,
            at_work: self.in_hand.load(Ordering::SeqCst) > 0
                || self.videos.is_at_work()
                || self.words.is_at_work()
                || self.sending.is_at_work(),
            is_typing: self.is_typing.load(Ordering::Relaxed),
            is_meeting_near: self.is_meeting_near(),
            untouched: if is_playing { Some(0) } else { self.ports.idle.untouched() },
        }
    }

    /// `None` while the day is being read for the first time.
    fn is_meeting_near(&self) -> Option<bool> {
        let is_near = is_one_near(self.recorder.lock().expect("the recorder's lock").agenda(), self.ports.clock.now());
        let is_known = is_near || self.ports.schedule.connected() || self.reception.has_read_the_day();
        is_known.then_some(is_near)
    }

    /// The app went on without its window, and somebody brought that back.
    pub fn opens_again(&self) {
        self.updating.opens_again(&self.moment());
        self.ring();
    }

    /// How the app was when it closed for this version, once.
    pub fn last_scene(&self) -> Option<Scene> {
        self.ports.updates.take_scene()
    }

    /// The user starts or stops a recording: the one of the call, or the huddle's where there is none of a call.
    pub fn record(&self, on: bool) {
        let is_of_the_call = if on { self.is_busy() } else { self.is_call_recorded() };
        if is_of_the_call || !self.huddles.is_on() {
            self.with_recorder(|recorder| if on { recorder.start() } else { recorder.stop() });
        } else if on {
            self.huddles.start();
        } else {
            self.hear_of_a_huddle(Huddles::stop);
        }
    }

    fn is_call_recorded(&self) -> bool {
        self.recorder.lock().expect("the recorder's lock").current().is_some()
    }

    /// Leaves the call, for a window that closes. Its page goes once it has given its last pieces, or after `patience`.
    pub fn leave_call(&self, patience: Duration) {
        self.with_recorder(LiveRecorder::stop);
        let until = Instant::now() + patience;
        while self.is_call_recorded() && Instant::now() < until {
            std::thread::sleep(LAST_PIECES_EVERY);
        }
        self.reception.hang_up();
        self.with_recorder(LiveRecorder::hung_up);
    }

    /// Ends everything that is being recorded, for an app that closes.
    pub fn close(&self, patience: Duration) {
        self.hear_of_a_huddle(Huddles::stop);
        self.leave_call(patience);
    }

    /// The accounts' pages showed other meetings than before.
    fn new_agenda(&self) {
        if !self.ports.schedule.connected() {
            let meetings = self.reception.meetings().into_iter().map(|shared| shared.meeting).collect();
            self.recorder.lock().expect("the recorder's lock").set_agenda(meetings);
        }
        (self.ports.tell)(json!({ "kind": "agenda" }));
    }

    /// Nothing of an account that leaves stays but its recordings. Nobody here knows whose a calendar is, so it goes with
    /// the last one.
    fn remove_account(&self, data: &Value) -> Result<Value, String> {
        if self.is_busy() {
            return Err("the call has to end first".into());
        }
        let nobody_left = self.reception.remove(data)?;
        let left = if nobody_left { self.ports.schedule.disconnect().map_err(text) } else { Ok(()) };
        self.new_agenda();
        left.map(|()| Value::Null)
    }

    /// The accounts' questions, and what opens in the call's tab.
    fn at_reception(&self, what: &str, data: &Value) -> Option<Result<Value, String>> {
        // Whoever asks for another meeting leaves the call they are in for it. These two do not say so clearly enough.
        if matches!(what, "new-call" | "meet-page") && self.reception.is_in_call() {
            return Some(Ok(Value::Null));
        }
        let caller = self.reception.calling();
        let answer = self.reception.ask(what, data)?;
        // The page of the call there was is gone, and it says nothing of that.
        if caller.is_some() && caller != self.reception.calling() {
            self.with_recorder(LiveRecorder::page_lost);
        }
        Some(answer)
    }

    /// Reads the day's meetings, for the screens and for the name of the next recording.
    pub fn read_agenda(&self) -> Result<Vec<ScheduledMeeting>, ScheduleError> {
        let now = self.ports.clock.now();
        let meetings = self.ports.schedule.between(now - 12 * HOUR_MS, now + 36 * HOUR_MS)?;
        self.recorder.lock().expect("the recorder's lock").set_agenda(meetings.clone());
        Ok(meetings)
    }

    /// Answers a screen. `None` for a question that is not the desk's.
    pub fn ask(&self, what: &str, data: &Value) -> Option<Result<Value, String>> {
        self.updating.is_open();
        Some(match what {
            "state" => self.state(),
            "record" => {
                self.record(data["on"] == true);
                Ok(Value::Null)
            }
            "recordings" => self.recordings(),
            "recording" => id(data).and_then(|id| self.recording(&id)),
            "search" => self.ports.catalog.search(data["text"].as_str().unwrap_or("")).map(|h| json!(h)).map_err(text),
            "text" => id(data).and_then(|id| {
                let (store, clock) = (self.ports.store.as_ref(), self.ports.clock.as_ref());
                let copied = library::copied(store, clock, &id, &self.settings().own_name, self.language());
                copied.map(Value::String).map_err(text)
            }),
            "rename" => id(data).and_then(|id| {
                let title = data["title"].as_str().unwrap_or("");
                self.done(library::rename(self.ports.store.as_ref(), self.ports.catalog.as_ref(), &id, title))
            }),
            "delete" => id(data).and_then(|id| {
                library::delete(self.ports.store.as_ref(), self.ports.catalog.as_ref(), &id).map_err(text)?;
                self.videos.forget(&id);
                self.words.forget(&id);
                self.sending.forget(&id);
                self.ring();
                Ok(Value::Null)
            }),
            "settings" => Ok(json!(self.settings())),
            "save-settings" => self.save_settings(data),
            "language" => Ok(json!(self.language())),
            "agenda" => Ok(self.agenda()),
            "connect-agenda" => {
                let connected = self.ports.schedule.connect(&*self.ports.show, self.language());
                connected.map(|()| self.agenda()).map_err(text)
            }
            "disconnect-agenda" => self.ports.schedule.disconnect().map(|()| self.agenda()).map_err(text),
            "page-for-key" => self.sending.page_for_key(data, self.language()).map(|page| {
                (self.ports.show)(&page);
                Value::Null
            }),
            "remove-account" => self.remove_account(data),
            "playing" => {
                self.is_playing.store(data["on"] == true, Ordering::Relaxed);
                Ok(Value::Null)
            }
            "typing" => {
                self.is_typing.store(data["on"] == true, Ordering::Relaxed);
                Ok(Value::Null)
            }
            "huddles" => {
                let mut state = self.huddles.state();
                state["words"] = self.words.state_for_huddles();
                Ok(state)
            }
            "transcription" => Ok(self.words.state()),
            "allow-huddles" => self.huddles.ask_for(data),
            "fetch-again" => {
                self.words.try_again();
                self.ring();
                Ok(Value::Null)
            }
            "write-down" => {
                let ordered = id(data).and_then(|id| self.done(self.words.again(&id)));
                self.ring();
                ordered
            }
            _ => {
                if let Some(answer) = self.at_reception(what, data) {
                    return Some(answer);
                }
                if let Some(answer) = self.updating.ask(what, data, self.ports.clock.now(), &*self.ports.show) {
                    self.ring();
                    return Some(Ok(answer));
                }
                let of_a_video = self.videos.ask(what, data);
                let answer = of_a_video.or_else(|| self.sending.ask(what, data, self.language()))?;
                if let ("send", Ok(_), Ok(id)) = (what, &answer, id(data)) {
                    self.videos.hurry(&id);
                }
                self.ring();
                answer
            }
        })
    }

    fn done<E: ToString>(&self, result: Result<(), E>) -> Result<Value, String> {
        result.map(|()| Value::Null).map_err(text)
    }

    fn state(&self) -> Result<Value, String> {
        let (goes_to, now, in_call) = {
            let recorder = self.recorder.lock().expect("the recorder's lock");
            let goes_to = |(id, code, left)| self.sending.destination(id, code, left);
            (recorder.current_call().map_or(Value::Null, goes_to), recorder.current(), recorder.in_call())
        };
        // Without that lock: a huddle that ends has its own until its devices are closed, and a call does not wait for them.
        let now = now.or_else(|| self.huddles.current());
        Ok(json!({ "now": now, "in_call": in_call, "goes_to": goes_to }))
    }

    fn file(&self, id: &RecordingId, name: &str) -> PathBuf {
        self.ports.recordings.join(id.as_str()).join(name)
    }

    fn recordings(&self) -> Result<Value, String> {
        let list = self.ports.catalog.list().map_err(text)?;
        let items = list.into_iter().map(|summary| {
            let cover = self.ports.store.load(&summary.id).ok().and_then(|recording| self.cover(&recording));
            let mut item = json!(summary);
            item["cover"] = json!(cover);
            item["video"] = self.videos.of(&summary.id);
            item["words"] = self.words.of(&summary.id);
            item
        });
        Ok(items.collect())
    }

    /// The file whose picture stands for a recording in the list: somebody else's camera, when there is one.
    fn cover(&self, recording: &Recording) -> Option<PathBuf> {
        let of = |media| recording.tracks.iter().find(|track| track.media == media && track.bytes > 0);
        let track = [TrackMedia::Camera, TrackMedia::OwnCamera, TrackMedia::Window].into_iter().find_map(of)?;
        Some(self.file(&recording.id, &track.file_name()))
    }

    fn recording(&self, id: &RecordingId) -> Result<Value, String> {
        let mut opened = library::open(self.ports.store.as_ref(), id).map_err(text)?;
        // Nobody can play one side alone. It becomes part of the sound soon after the huddle.
        opened.recording.tracks.retain(|track| track.side().is_none());
        let files: Vec<_> = opened.recording.tracks.iter().map(|track| self.file(id, &track.file_name())).collect();
        for i in 0..opened.recording.tiles.len() {
            opened.recording.tiles[i].at = opened.recording.named_from(&opened.recording.tiles[i]);
        }
        let own_name = self.settings().own_name;
        let (faces, scribe) = library::who(self.ports.store.as_ref(), &opened, &own_name).map_err(text)?;
        let screens = opened.recording.tracks.iter().filter(|track| shows_screen(track)).map(|track| &track.name);
        let screens = json!(screens.collect::<Vec<_>>());
        let own_names = json!(opened.recording.own_names(&own_name));
        let mut answer = json!(opened);
        answer["own_names"] = own_names;
        answer["faces"] = faces.iter().map(|face| self.face(id, face)).collect();
        answer["screens"] = screens;
        answer["by"] = json!(scribe);
        // The app's window opens it in the Finder.
        answer["folder"] = json!(self.ports.recordings.join(id.as_str()));
        answer["files"] = json!(files);
        answer["video"] = self.videos.of(id);
        answer["words"] = self.words.of(id);
        answer["deliveries"] = self.sending.deliveries(id);
        Ok(answer)
    }

    /// With pairs of milliseconds, of which a long call has thousands.
    fn face(&self, id: &RecordingId, face: &Face) -> Value {
        let pairs = |stretches: &[Stretch]| stretches.iter().map(|one| json!([one.from, one.to])).collect::<Value>();
        json!({
            "name": face.name,
            "is_user": face.is_user,
            "here": pairs(&face.here),
            "speaks": pairs(&face.speaks),
            "picture": face.picture.as_ref().map(|picture| self.file(id, picture)),
        })
    }

    fn save_settings(&self, data: &Value) -> Result<Value, String> {
        let new = Settings::deserialize(data).map_err(text)?;
        self.ports.settings.save(&new).map_err(text)?;
        let (another_backup, huddles, by_itself) = {
            let mut settings = self.settings.lock().expect("the settings' lock");
            let changed = (
                settings.backup_folder != new.backup_folder,
                new.huddles && !settings.huddles,
                new.update_by_itself && !settings.update_by_itself,
            );
            *settings = new.clone();
            changed
        };
        self.recorder.lock().expect("the recorder's lock").set_settings(new.clone());
        self.updating.leave_it_to_the_app(new.update_by_itself);
        let another_scribe = self.words.set_settings(&new);
        self.hear_of_a_huddle(|huddles| huddles.set_settings(new));
        if another_backup {
            self.complete_all();
        }
        if huddles || by_itself || another_scribe {
            self.ring();
        }
        Ok(Value::Null)
    }

    /// Never an empty day in place of a calendar that did not answer.
    fn agenda(&self) -> Value {
        match self.read_agenda() {
            Ok(meetings) => {
                json!({ "state": "read", "from": "calendar", "meetings": self.reception.whose(meetings) })
            }
            Err(ScheduleError::NotConnected) => {
                let mut of_the_accounts = self.reception.agenda();
                of_the_accounts["can_connect"] = json!(self.ports.schedule.can_connect());
                of_the_accounts
            }
            Err(ScheduleError::Refused) => json!({ "state": "refused" }),
            Err(ScheduleError::Unreachable(why)) => json!({ "state": "unreachable", "why": why }),
        }
    }
}

fn id(data: &Value) -> Result<RecordingId, String> {
    data["id"].as_str().and_then(RecordingId::parse).ok_or_else(|| "that is not a recording".to_string())
}
