//! The huddle being recorded now. Nobody says that one begins: Slack is looked at all the time, and what it does starts a
//! recording and ends it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::finish::Unfinished;
use super::live::{started, Notice};
use crate::domain::feed::FeedEvent;
use crate::domain::huddle::{Caught, Heard, Shown, Side, Sighting, Tile, OTHERS_UNHEARD};
use crate::domain::huddle_watch::{HuddleSignal, HuddleWatch};
use crate::domain::meeting::MeetingCode;
use crate::domain::recording::{Recording, Track};
use crate::domain::settings::Settings;
use crate::domain::speaker::{is_self_label, read_speaker};
use crate::domain::tape::{Place, Tape};
use crate::domain::{EpochMs, OffsetMs};
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::huddle_feed::HuddleFeed;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// How long to wait before the next look. In a huddle somebody else speaks every few seconds, and one begins seldom.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
const LOOK_FOR_ONE: Duration = Duration::from_secs(1);
/// How often what came is written down.
const WRITE_EVERY_MS: i64 = 1_000;
/// In a shorter one it is no wonder that somebody said nothing.
const LONG_ENOUGH_MS: OffsetMs = 30_000;

const USER_UNHEARD: &str = "Nothing was heard of the microphone.";
const NOBODY_SEEN: &str = "Slack's window could not be read, so nobody has a name here.";

pub struct HuddlePorts {
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub feed: Arc<dyn HuddleFeed>,
    pub clock: Arc<dyn Clock>,
}

/// One side of a huddle.
#[derive(Default)]
struct Line {
    /// The file it goes to now, and where in there. There is another one after its device was changed.
    file: Option<(String, Tape)>,
    files: usize,
    /// Something came of it that is not silence.
    is_heard: bool,
}

struct Live {
    recording: Recording,
    /// It is a huddle. Until that is clear nobody hears of it, and it can still go away without a trace.
    is_sure: bool,
    /// What its log says of Slack.
    seen: Option<Sighting>,
    somebody_seen: bool,
    lines: BTreeMap<Side, Line>,
    /// The file of each film of its window.
    films: BTreeMap<usize, String>,
    written_at: EpochMs,
}

pub struct HuddleRecorder {
    ports: HuddlePorts,
    settings: Settings,
    watch: HuddleWatch,
    live: Option<Live>,
    unfinished: Unfinished,
}

/// Looks at Slack and records what there is to record. A look can take some tenths of a second, and nobody who wants
/// something of the recorder waits for that.
pub fn look(recorder: &Mutex<HuddleRecorder>) -> Vec<Notice> {
    let feed = {
        let mut recorder = held(recorder);
        if !recorder.looks() {
            return recorder.finish_what_waits();
        }
        recorder.ports.feed.clone()
    };
    let seen = feed.look();
    held(recorder).take(seen)
}

fn held(recorder: &Mutex<HuddleRecorder>) -> MutexGuard<'_, HuddleRecorder> {
    recorder.lock().expect("the huddle recorder's lock")
}

impl HuddleRecorder {
    pub fn new(ports: HuddlePorts, settings: Settings) -> Self {
        Self { ports, settings, watch: HuddleWatch::default(), live: None, unfinished: Unfinished::default() }
    }

    /// One that is being recorded ends when the user wants none of them any more. Whoever wants them again wants that one
    /// too, if it still goes on.
    pub fn set_settings(&mut self, settings: Settings) -> Vec<Notice> {
        self.settings = settings;
        if self.settings.huddles {
            return Vec::new();
        }
        let notices = self.stop();
        self.watch = HuddleWatch::default();
        notices
    }

    fn looks(&self) -> bool {
        self.settings.huddles
    }

    /// Whether the user is in one, or in what may be one. They can want no recording of it.
    pub fn is_on(&self) -> bool {
        self.watch.is_on()
    }

    /// The recording under way, for a screen that has just opened.
    pub fn current(&self) -> Option<Notice> {
        self.live.as_ref().filter(|live| live.is_sure).map(|live| started(&live.recording))
    }

    /// How long until the next look.
    pub fn rest(&self) -> Duration {
        if self.live.is_some() {
            LOOK_AGAIN
        } else {
            LOOK_FOR_ONE
        }
    }

    /// The user wants the huddle recorded that they stopped, or that is not shown yet.
    pub fn start(&mut self) {
        self.watch.take_it_up();
    }

    /// The user wants the rest of it for themselves.
    pub fn stop(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.leave(&mut notices);
        notices
    }

    fn leave(&mut self, notices: &mut Vec<Notice>) {
        self.watch.leave_it();
        self.close(self.ports.clock.now(), notices);
    }

    fn take(&mut self, seen: Sighting) -> Vec<Notice> {
        let mut notices = Vec::new();
        // It can have been switched off during the look.
        if !self.looks() {
            return notices;
        }
        let now = self.ports.clock.now();
        for signal in self.watch.observe(now, &seen) {
            match signal {
                HuddleSignal::Began => self.begin(now, &seen, &mut notices),
                HuddleSignal::Sure => {
                    if let Some(live) = self.live.as_mut() {
                        live.is_sure = true;
                        notices.push(started(&live.recording));
                    }
                }
                HuddleSignal::WasNothing => self.forget(),
                HuddleSignal::Over { at } => self.close(at, &mut notices),
            }
        }
        if let Some(live) = self.live.as_mut() {
            self.settings.own_name = own_name(&self.settings.own_name, &seen, &mut notices);
            let is_due = now - live.written_at >= WRITE_EVERY_MS;
            let caught = if is_due { self.ports.feed.caught() } else { Caught::default() };
            let written = live.write(self.ports.store.as_ref(), now, seen, &caught, &mut notices);
            self.settle(written, &mut notices);
        }
        notices.extend(self.finish_what_waits());
        notices
    }

    /// Of those that are over: what found no room on the disk.
    fn finish_what_waits(&mut self) -> Vec<Notice> {
        let ports = (self.ports.store.as_ref(), self.ports.catalog.as_ref());
        self.unfinished.again(ports, self.ports.clock.now(), &self.settings.own_name)
    }

    fn begin(&mut self, at: EpochMs, seen: &Sighting, notices: &mut Vec<Notice>) {
        let recording = Recording::begin(MeetingCode::huddle(), subject(seen).to_string(), at);
        if let Err(error) = self.ports.store.create(&recording) {
            notices.push(Notice::Failed { id: None, what: error.to_string() });
            self.watch.leave_it();
            return;
        }
        self.ports.feed.listen();
        self.live = Some(Live {
            recording,
            is_sure: false,
            seen: None,
            somebody_seen: false,
            lines: BTreeMap::new(),
            films: BTreeMap::new(),
            written_at: at,
        });
    }

    /// It was no huddle.
    fn forget(&mut self) {
        if let Some(live) = self.live.take() {
            self.ports.feed.stop();
            let _ = self.ports.store.delete(&live.recording.id);
        }
    }

    /// After something was written: a full disk ends the recording, and the rest of the huddle has none.
    fn settle(&mut self, written: Result<(), StorageError>, notices: &mut Vec<Notice>) {
        let Err(error) = written else { return };
        let id = self.live.as_ref().filter(|live| live.is_sure).map(|live| live.recording.id.clone());
        if let Some(live) = self.live.as_mut() {
            live.recording.note_problem(&format!("Recording stopped: {error}."));
        }
        // Whoever has a huddle that nobody can see hears of it too.
        notices.push(Notice::Failed { id, what: error.to_string() });
        self.leave(notices);
    }

    fn close(&mut self, at: EpochMs, notices: &mut Vec<Notice>) {
        if !self.live.as_ref().is_some_and(|live| live.is_sure) {
            return self.forget();
        }
        let Some(mut live) = self.live.take() else { return };
        let ports = (self.ports.store.as_ref(), self.ports.catalog.as_ref());
        // On a full disk these are the ones that find no room.
        let _ = live.write_down(ports.0, &self.ports.feed.stop());
        live.recording.duration = (at - live.recording.started_at).max(0);
        live.recording.tracks.retain(|track| track.bytes > 0);
        live.note_what_is_missing();
        self.unfinished.finish(ports, live.recording, &self.settings.own_name, notices);
    }
}

fn tiles(seen: &Sighting) -> impl Iterator<Item = &Tile> {
    seen.window.iter().flat_map(|window| &window.tiles)
}

/// Whom it is with, once Slack's window says so.
fn subject(seen: &Sighting) -> &str {
    seen.window.as_ref().map(|window| window.subject()).unwrap_or_default()
}

/// The user's name: the one that is known, or else what Slack calls them, which is news then.
fn own_name(known: &str, seen: &Sighting, notices: &mut Vec<Notice>) -> String {
    let shown = tiles(seen).find(|tile| tile.is_user).map(|tile| read_speaker(&tile.name).name);
    match shown.filter(|shown| known.is_empty() && !shown.is_empty() && !is_self_label(shown)) {
        Some(name) => {
            notices.push(Notice::AccountName { name: name.clone() });
            name
        }
        None => known.to_string(),
    }
}

impl Live {
    fn write(
        &mut self,
        store: &dyn RecordingStore,
        now: EpochMs,
        seen: Sighting,
        caught: &Caught,
        notices: &mut Vec<Notice>,
    ) -> Result<(), StorageError> {
        if self.recording.title.is_empty() && !subject(&seen).is_empty() {
            self.recording.title = subject(&seen).to_string();
            store.save(&self.recording)?;
            if self.is_sure {
                notices.push(started(&self.recording));
            }
        }
        self.somebody_seen |= tiles(&seen).next().is_some();
        if self.seen.as_ref() != Some(&seen) {
            store.append_event(&self.recording.id, &FeedEvent::Huddle { t: now, seen: seen.clone() })?;
            self.seen = Some(seen);
        }
        if *caught != Caught::default() {
            self.written_at = now;
        }
        self.write_down(store, caught)
    }

    fn write_down(&mut self, store: &dyn RecordingStore, caught: &Caught) -> Result<(), StorageError> {
        caught.heard.iter().try_for_each(|heard| self.write_sound(store, heard))?;
        caught.shown.iter().try_for_each(|shown| self.write_picture(store, shown))?;
        if caught.sights.is_empty() {
            return Ok(());
        }
        for (at, is_there) in &caught.sights {
            self.recording.sees_window((at - self.recording.started_at).max(0), *is_there);
        }
        store.save(&self.recording)
    }

    fn write_picture(&mut self, store: &dyn RecordingStore, shown: &Shown) -> Result<(), StorageError> {
        // The end of one can come after the next one began.
        let name = match (self.films.get(&shown.film), self.films.len()) {
            (Some(name), _) => name.clone(),
            (None, before) => {
                let name = if before == 0 { "window".to_string() } else { format!("window.{}", before + 1) };
                let offset = (shown.from - self.recording.started_at).max(0);
                self.films.insert(shown.film, name.clone());
                self.begin_track(store, shown.from, Track::of_window(name.clone(), shown.size, offset))?;
                name
            }
        };
        self.append(store, &name, shown.to, &shown.bytes)
    }

    fn write_sound(&mut self, store: &dyn RecordingStore, heard: &Heard) -> Result<(), StorageError> {
        let count = heard.samples.len();
        let line = self.lines.entry(heard.side).or_default();
        line.is_heard |= heard.samples.iter().any(|sample| *sample != 0);
        let place = line.file.as_mut().map_or(Place::Apart, |(_, tape)| tape.place(heard.at, heard.rate, count));
        let (silence, without) = match place {
            Place::Here { silence, without } => (silence, without),
            Place::Apart => {
                self.begin_file(store, heard)?;
                (0, 0)
            }
        };
        let name = self.lines.get(&heard.side).and_then(|line| Some(line.file.as_ref()?.0.clone()));
        let Some(name) = name else { return Ok(()) };
        let mut bytes = vec![0; silence * 2];
        bytes.extend(heard.samples[without..].iter().flat_map(|sample| sample.to_le_bytes()));
        self.append(store, &name, heard.at + count as i64 * 1000 / i64::from(heard.rate.max(1)), &bytes)
    }

    /// Puts what comes next at the end of a track.
    fn append(
        &mut self,
        store: &dyn RecordingStore,
        name: &str,
        ends_at: EpochMs,
        bytes: &[u8],
    ) -> Result<(), StorageError> {
        let (id, started_at) = (self.recording.id.clone(), self.recording.started_at);
        let Some(track) = self.recording.track_mut(name) else { return Ok(()) };
        store.append_piece(&id, track, ends_at, bytes)?;
        track.bytes += bytes.len() as u64;
        track.end = track.end.max(ends_at - started_at);
        Ok(())
    }

    fn begin_track(&mut self, store: &dyn RecordingStore, at: EpochMs, track: Track) -> Result<(), StorageError> {
        let event = FeedEvent::TrackStarted {
            t: at,
            track: track.name.clone(),
            media: track.media,
            mime: track.mime.clone(),
            width: track.width,
            height: track.height,
        };
        self.recording.tracks.push(track);
        store.append_event(&self.recording.id, &event)?;
        store.save(&self.recording)
    }

    /// Another file for a side: its first one, or one from where it could not go on in the last.
    fn begin_file(&mut self, store: &dyn RecordingStore, heard: &Heard) -> Result<(), StorageError> {
        let line = self.lines.entry(heard.side).or_default();
        line.files += 1;
        let side = match heard.side {
            Side::Others => "others",
            Side::User => "own",
        };
        let name = if line.files == 1 { side.to_string() } else { format!("{side}.{}", line.files) };
        let mut tape = Tape::new(heard.at, heard.rate);
        tape.place(heard.at, heard.rate, heard.samples.len());
        line.file = Some((name.clone(), tape));
        let offset = (heard.at - self.recording.started_at).max(0);
        self.begin_track(store, heard.at, Track::of_side(heard.side, name, heard.rate, offset))
    }

    fn note_what_is_missing(&mut self) {
        if self.recording.duration < LONG_ENOUGH_MS {
            return;
        }
        let is_heard = |side| self.lines.get(&side).is_some_and(|line| line.is_heard);
        let missing = [
            (is_heard(Side::Others), OTHERS_UNHEARD),
            (is_heard(Side::User), USER_UNHEARD),
            (self.somebody_seen, NOBODY_SEEN),
        ];
        for (_, problem) in missing.into_iter().filter(|(is_there, _)| !is_there) {
            self.recording.note_problem(problem);
        }
    }
}
