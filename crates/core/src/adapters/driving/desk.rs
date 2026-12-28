//! What the app's own screens ask, whatever window shows them: one question by name, one JSON answer.
//! It also gives each finished recording to the slow work, off the thread that records.

use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::accounts::{Reception, ReceptionPorts};
use super::huddles::{Huddles, HuddlesPorts};
use super::sending::{Sending, SendingPorts};
use super::videos::{Videos, VideosPorts};
use crate::application::complete::{complete, finished, BackupState};
use crate::application::live::{LivePorts, LiveRecorder, Notice};
use crate::application::{library, recover};
use crate::domain::account::AccountId;
use crate::domain::feed::{FeedEvent, TrackMedia};
use crate::domain::language::Language;
use crate::domain::pages::{Landed, Page};
use crate::domain::recording::{Recording, RecordingId};
use crate::domain::schedule::ScheduledMeeting;
use crate::domain::settings::{Look, Settings};
use crate::ports::driven::account_pages::AccountPages;
use crate::ports::driven::account_store::AccountStore;
use crate::ports::driven::backup::Backup;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::downloads::Downloads;
use crate::ports::driven::huddle_log::HuddleLog;
use crate::ports::driven::huddle_recorder::HuddleRecorder;
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::meeting_feed::MeetingFeed;
use crate::ports::driven::messenger::Messenger;
use crate::ports::driven::outbox_store::OutboxStore;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::schedule::{Schedule, ScheduleError};
use crate::ports::driven::settings_store::SettingsStore;
use crate::ports::driven::video_maker::VideoMaker;

const HOUR_MS: i64 = 3_600_000;
/// How often it is looked at whether something can be brought in, made or sent now.
const MAKING_EVERY: Duration = Duration::from_secs(20);
/// Where the program that records huddles comes from.
const HEX_PAGE: &str = "https://github.com/anomalyco/hex/releases/latest";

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
    pub huddles: Arc<dyn HuddleRecorder>,
    pub huddle_log: Arc<dyn HuddleLog>,
    pub discord: Arc<dyn Messenger>,
    pub slack: Arc<dyn Messenger>,
    /// The computer's own. The user may choose another.
    pub language: Language,
    /// What the captions listen for until the user chooses.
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
    videos: Videos,
    sending: Sending,
    /// Wakes the thread that brings huddles in, makes videos and sends them.
    bell: Mutex<Option<Sender<()>>>,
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
            recover::rebuild_catalog(ports.store.as_ref(), ports.catalog.as_ref()).map_err(text)?;
        }
        let reception = ReceptionPorts {
            pages: ports.pages.clone(),
            store: ports.accounts.clone(),
            clock: ports.clock.clone(),
            tell: ports.tell.clone(),
        };
        let huddles = Huddles::new(HuddlesPorts {
            recorder: ports.huddles.clone(),
            log: ports.huddle_log.clone(),
            store: ports.store.clone(),
            catalog: ports.catalog.clone(),
            clock: ports.clock.clone(),
            tell: ports.tell.clone(),
        });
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
        let desk = Arc::new(Self {
            recorder: Mutex::new(LiveRecorder::new(live, settings.clone())),
            reception: Reception::new(reception, &settings.own_name),
            settings: Mutex::new(settings),
            work: Mutex::new(None),
            huddles,
            videos,
            sending,
            bell: Mutex::new(None),
            ports,
        });
        // Oldest first, and all of them before anything is made: the call that ended last is the next.
        kept.iter().rev().for_each(|id| desk.videos.enlist(id));
        desk.start_worker();
        desk.start_making();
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
            }
        });
    }

    /// A thread of its own: a video takes minutes, and the copy of the next recording does not wait for it. All that needs
    /// `ffmpeg` shares it, so that there is never more than one at a time.
    fn start_making(self: &Arc<Self>) {
        let (sender, receiver) = channel::<()>();
        *self.bell.lock().expect("the bell's lock") = Some(sender);
        let desk = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            let Some(desk) = desk.upgrade() else { return };
            let own_name = desk.settings().own_name.clone();
            let language = desk.language();
            let made_one = desk.videos.turn(&own_name, language);
            // Here, where nothing is being made: what is left of a video, and of a recording that was deleted.
            desk.sending.tidy();
            let sent_one = desk.sending.turn(&own_name, language, &|id| desk.videos.is_coming(id));
            // The last of the three: somebody may wait for the call that has just ended.
            let brought_one = desk.bring_huddle(&own_name, language);
            drop(desk);
            if made_one || sent_one || brought_one {
                continue;
            }
            if receiver.recv_timeout(MAKING_EVERY) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            // Whatever it rang for is in its line already, so many rings are one.
            while receiver.try_recv().is_ok() {}
        });
    }

    /// Brings in one huddle, which is a recording like any other from there on. `false` when there was none.
    fn bring_huddle(&self, own_name: &str, language: Language) -> bool {
        if !self.settings().huddles {
            return false;
        }
        let Some(id) = self.huddles.turn(own_name, language) else { return false };
        (self.ports.tell)(json!({ "kind": "huddle", "id": id }));
        self.videos.enlist(&id);
        self.queue(id);
        true
    }

    fn ring(&self) {
        if let Some(bell) = self.bell.lock().expect("the bell's lock").as_ref() {
            let _ = bell.send(());
        }
    }

    fn complete(&self, id: &RecordingId) {
        let folder = self.settings().backup_folder.clone();
        let backup = (!folder.is_empty()).then(|| (self.ports.backup_into)(&folder));
        let ports = &self.ports;
        let done = complete(ports.store.as_ref(), ports.finisher.as_ref(), backup.as_deref(), id);
        let (state, why) = match done {
            Ok(BackupState::Done) => ("done", String::new()),
            Ok(BackupState::Off) => ("off", String::new()),
            Ok(BackupState::Waiting) => ("waiting", String::new()),
            Err(error) => ("failed", error.to_string()),
        };
        (ports.tell)(json!({ "kind": "completed", "id": id, "backup": state, "why": why }));
        // Whatever came of the copy.
        self.videos.enlist(id);
        self.sending.enlist(id);
        self.ring();
    }

    /// Finishes whatever is left of every recording: files to rewrite, copies to make.
    pub fn complete_all(&self) {
        for id in finished(self.ports.store.as_ref()).unwrap_or_default() {
            self.queue(id);
        }
    }

    fn queue(&self, id: RecordingId) {
        if let Some(work) = self.work.lock().expect("the work's lock").as_ref() {
            let _ = work.send(id);
        }
    }

    fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().expect("the settings' lock")
    }

    pub fn look(&self) -> Look {
        self.settings().look
    }

    /// What everything a person reads is in.
    pub fn language(&self) -> Language {
        self.settings().language.unwrap_or(self.ports.language)
    }

    fn with_recorder(&self, act: impl FnOnce(&mut LiveRecorder) -> Vec<Notice>) {
        let notices = {
            let mut recorder = self.recorder.lock().expect("the recorder's lock");
            let notices = act(&mut recorder);
            self.huddles.call_is_on(recorder.in_call() || recorder.current().is_some());
            self.sending.call_is_on(recorder.in_call());
            if self.videos.call_is_on(recorder.in_call()) {
                self.ring();
            }
            notices
        };
        for notice in notices {
            match &notice {
                Notice::Recording { id, .. } => self.sending.began(id),
                Notice::Saved { id } => {
                    self.videos.enlist(id);
                    // Now, and not after the copy: the meeting may have another channel by then.
                    self.sending.enlist(id);
                    self.queue(id.clone());
                }
                Notice::AccountName { name } => {
                    let mut settings = self.settings();
                    settings.own_name.clone_from(name);
                    let _ = self.ports.settings.save(&settings);
                }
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
            self.with_recorder(|recorder| recorder.event(event));
        }
    }

    pub fn piece(&self, from: AccountId, track: &str, seq: u64, bytes: &[u8]) {
        if self.reception.is_calling(from) {
            self.with_recorder(|recorder| recorder.piece(track, seq, bytes));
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

    pub fn record(&self, on: bool) {
        self.with_recorder(|recorder| if on { recorder.start() } else { recorder.stop() });
    }

    pub fn is_recording(&self) -> bool {
        self.recorder.lock().expect("the recorder's lock").current().is_some()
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
        Some(match what {
            "state" => self.state(),
            "record" => {
                self.record(data["on"] == true);
                Ok(Value::Null)
            }
            "recordings" => self.recordings(),
            "recording" => id(data).and_then(|id| self.recording(&id)),
            "search" => self.ports.catalog.search(data["text"].as_str().unwrap_or("")).map(|h| json!(h)).map_err(text),
            "text" => id(data)
                .and_then(|id| library::export_text(self.ports.store.as_ref(), &id).map(Value::String).map_err(text)),
            "rename" => id(data).and_then(|id| {
                let title = data["title"].as_str().unwrap_or("");
                self.done(library::rename(self.ports.store.as_ref(), self.ports.catalog.as_ref(), &id, title))
            }),
            "delete" => id(data).and_then(|id| {
                library::delete(self.ports.store.as_ref(), self.ports.catalog.as_ref(), &id).map_err(text)?;
                self.videos.forget(&id);
                self.sending.forget(&id);
                self.ring();
                Ok(Value::Null)
            }),
            "settings" => Ok(json!(*self.settings())),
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
            "huddles" => Ok(self.huddles.state()),
            "get-hex" => {
                (self.ports.show)(HEX_PAGE);
                Ok(Value::Null)
            }
            "bring-huddles" => {
                self.huddles.try_again();
                self.ring();
                Ok(Value::Null)
            }
            _ => {
                if let Some(answer) = self.at_reception(what, data) {
                    return Some(answer);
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
        let recorder = self.recorder.lock().expect("the recorder's lock");
        let goes_to = |(id, code, left)| self.sending.destination(id, code, left);
        let goes_to = recorder.current_call().map_or(Value::Null, goes_to);
        Ok(json!({ "now": recorder.current(), "in_call": recorder.in_call(), "goes_to": goes_to }))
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
            item
        });
        Ok(items.collect())
    }

    /// The camera that stands for a recording in the list: somebody else's, when there is one.
    fn cover(&self, recording: &Recording) -> Option<PathBuf> {
        let of = |media| recording.tracks.iter().find(|track| track.media == media && track.bytes > 0);
        let track = of(TrackMedia::Camera).or_else(|| of(TrackMedia::OwnCamera))?;
        Some(self.file(&recording.id, &track.file_name()))
    }

    fn recording(&self, id: &RecordingId) -> Result<Value, String> {
        let opened = library::open(self.ports.store.as_ref(), id).map_err(text)?;
        let files: Vec<_> = opened.recording.tracks.iter().map(|track| self.file(id, &track.file_name())).collect();
        let mut answer = json!(opened);
        // The app's window opens it in the Finder.
        answer["folder"] = json!(self.ports.recordings.join(id.as_str()));
        answer["files"] = json!(files);
        answer["video"] = self.videos.of(id);
        answer["deliveries"] = self.sending.deliveries(id);
        Ok(answer)
    }

    fn save_settings(&self, data: &Value) -> Result<Value, String> {
        let new = Settings::deserialize(data).map_err(text)?;
        self.ports.settings.save(&new).map_err(text)?;
        let (another_backup, huddles) = {
            let mut settings = self.settings();
            let changed = (settings.backup_folder != new.backup_folder, new.huddles && !settings.huddles);
            *settings = new.clone();
            changed
        };
        self.recorder.lock().expect("the recorder's lock").set_settings(new);
        if another_backup {
            self.complete_all();
        }
        if huddles {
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
