//! The call being recorded now.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;

use super::finish::Unfinished;
use crate::domain::feed::{is_track_name, FeedEvent};
use crate::domain::meeting::{title_from_page, MeetingCode};
use crate::domain::portrait::portrait;
use crate::domain::presence::{CallPresence, CallSignal, Reading};
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::schedule::{meeting_for, ScheduledMeeting};
use crate::domain::settings::{Scribe, Settings};
use crate::domain::watch::TrackWatch;
use crate::domain::EpochMs;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::meeting_feed::MeetingFeed;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// How long the page gets to hand over its last pieces.
const CLOSING_MS: i64 = 8_000;

pub struct LivePorts {
    pub store: Arc<dyn RecordingStore>,
    pub catalog: Arc<dyn Catalog>,
    pub feed: Arc<dyn MeetingFeed>,
    pub clock: Arc<dyn Clock>,
}

/// What the user is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    Recording {
        id: RecordingId,
        since: EpochMs,
        title: String,
    },
    /// The last pieces are being written.
    Saving {
        id: RecordingId,
    },
    Saved {
        id: RecordingId,
    },
    /// Without an `id` there is nothing of it: it could not even begin, or nobody knew of it yet.
    Failed {
        id: Option<RecordingId>,
        what: String,
    },
    /// Captions could not be turned on: this recording will have no transcript.
    NoCaptions,
    /// The captions stay in another language: this transcript will be wrong.
    OtherLanguage,
    /// Asked to record outside a call.
    NoCall,
    /// The page says whose account this is.
    AccountName {
        name: String,
    },
}

struct Live {
    recording: Recording,
    watch: TrackWatch,
    /// The next piece each track owes.
    expected: BTreeMap<String, u64>,
    open_tracks: Vec<String>,
    /// When the end was asked for, and when the call really ended.
    closing: Option<(EpochMs, EpochMs)>,
}

pub struct LiveRecorder {
    ports: LivePorts,
    settings: Settings,
    presence: CallPresence,
    page_title: String,
    agenda: Vec<ScheduledMeeting>,
    account_name: String,
    live: Option<Live>,
    /// The user stopped the recording of this call: it does not start again by itself.
    stopped_by_user: bool,
    unfinished: Unfinished,
}

impl LiveRecorder {
    pub fn new(ports: LivePorts, settings: Settings) -> Self {
        Self {
            ports,
            settings,
            presence: CallPresence::default(),
            page_title: String::new(),
            agenda: Vec::new(),
            account_name: String::new(),
            live: None,
            stopped_by_user: false,
            unfinished: Unfinished::default(),
        }
    }

    pub fn set_settings(&mut self, settings: Settings) {
        let another = settings.caption_language != self.settings.caption_language;
        self.settings = settings;
        if another && self.live.is_some() {
            self.ports.feed.caption_language(&self.settings.caption_language);
        }
    }

    pub fn agenda(&self) -> &[ScheduledMeeting] {
        &self.agenda
    }

    pub fn set_agenda(&mut self, agenda: Vec<ScheduledMeeting>) {
        self.agenda = agenda;
    }

    /// Whose account the call is taken with.
    pub fn set_account(&mut self, name: String) {
        self.account_name = name;
    }

    pub fn in_call(&self) -> bool {
        self.presence.here().is_some()
    }

    /// The recording under way, for a screen that has just opened.
    pub fn current(&self) -> Option<Notice> {
        let live = self.live.as_ref()?;
        Some(match live.closing {
            Some(_) => Notice::Saving { id: live.recording.id.clone() },
            None => started(&live.recording),
        })
    }

    /// The recording under way, which call it is of, and when the user left that call, if they did.
    pub fn current_call(&self) -> Option<(&RecordingId, &MeetingCode, Option<EpochMs>)> {
        let live = self.live.as_ref()?;
        let left = live.closing.map(|(_, ended_at)| ended_at).or(self.presence.left_at());
        Some((&live.recording.id, &live.recording.code, left))
    }

    pub fn event(&mut self, event: FeedEvent) -> Vec<Notice> {
        let mut notices = Vec::new();
        match &event {
            FeedEvent::Presence { t, code, title, in_call } => {
                self.page_title.clone_from(title);
                let code = code.as_deref().and_then(MeetingCode::parse);
                let signals = self.presence.observe(&Reading { t: *t, code, in_call: *in_call });
                self.follow(signals, &mut notices);
                self.begin_if_wanted(*t, &mut notices);
                return notices;
            }
            FeedEvent::Account { name, .. } => {
                if self.settings.own_name.is_empty() && !name.trim().is_empty() {
                    self.settings.own_name = name.trim().to_string();
                    notices.push(Notice::AccountName { name: self.settings.own_name.clone() });
                }
                return notices;
            }
            // A page tells of its own call, and of nothing else.
            FeedEvent::Huddle { .. } | FeedEvent::Speech { .. } => return notices,
            FeedEvent::CaptionsState { on: false, .. } if self.live.is_some() => notices.push(Notice::NoCaptions),
            FeedEvent::CaptionLanguage { set: false, .. } if self.live.is_some() => notices.push(Notice::OtherLanguage),
            _ => {}
        }
        let Some(live) = self.live.as_mut() else { return notices };
        let written = live.take_event(self.ports.store.as_ref(), &event);
        self.settle(written, &mut notices);
        notices
    }

    /// One piece of a track, in the order the page numbered them.
    pub fn piece(&mut self, track: &str, seq: u64, bytes: &[u8]) -> Vec<Notice> {
        let mut notices = Vec::new();
        let now = self.ports.clock.now();
        let Some(live) = self.live.as_mut() else { return notices };
        let written = live.take_piece(self.ports.store.as_ref(), track, seq, bytes, now);
        self.settle(written, &mut notices);
        notices
    }

    /// The picture of somebody who has no camera on. One that cannot be kept is not missed: there are initials for
    /// that.
    pub fn portrait(&mut self, name: &str, picture: &[u8]) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(portrait) = portrait(&live.recording.portraits, name, picture) else { return };
        let store = self.ports.store.as_ref();
        if store.save_portrait(&live.recording.id, &portrait, picture).is_ok() {
            live.recording.portraits.push(portrait);
            let _ = store.save(&live.recording);
        }
    }

    /// Once a second, whatever the page is doing.
    pub fn tick(&mut self) -> Vec<Notice> {
        let now = self.ports.clock.now();
        let mut notices = Vec::new();
        let signals = self.presence.tick(now);
        self.follow(signals, &mut notices);
        if let Some(live) = self.live.as_mut() {
            match live.closing {
                None => {
                    for track in live.watch.silent(now) {
                        self.ports.feed.check(&track);
                    }
                }
                Some((asked, _)) if now - asked >= CLOSING_MS => self.close(&mut notices),
                Some(_) => {}
            }
        }
        let ports = (self.ports.store.as_ref(), self.ports.catalog.as_ref());
        notices.extend(self.unfinished.again(ports, now, &self.settings.own_name));
        notices
    }

    /// The user asks for a recording of the call that is open.
    pub fn start(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.stopped_by_user = false;
        match self.presence.here().cloned() {
            Some(code) if self.live.is_none() => {
                let now = self.ports.clock.now();
                self.begin(code, now, &mut notices);
            }
            Some(_) => {}
            None => notices.push(Notice::NoCall),
        }
        notices
    }

    /// The user stops the recording. The call goes on without it.
    pub fn stop(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.stopped_by_user = true;
        let now = self.ports.clock.now();
        self.wind_down(now, &mut notices);
        notices
    }

    /// The page was closed or loaded again: its recorders are gone, and what they gave is a whole
    /// recording. A call that goes on after a reload gets another one, unless the user had stopped it.
    pub fn page_lost(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        let now = self.ports.clock.now();
        self.wind_down(now, &mut notices);
        if self.live.is_some() {
            self.close(&mut notices);
        }
        self.presence.lost(now);
        notices
    }

    /// The user left the call, and its page is gone for good. The same call is another one when they come back to it.
    pub fn hung_up(&mut self) -> Vec<Notice> {
        let notices = self.page_lost();
        self.presence = CallPresence::default();
        notices
    }

    fn follow(&mut self, signals: Vec<CallSignal>, notices: &mut Vec<Notice>) {
        for signal in signals {
            match signal {
                CallSignal::Started { .. } => {
                    self.stopped_by_user = false;
                    // One call right after another: the first is closed with what it already gave.
                    if self.live.is_some() {
                        self.close(notices);
                    }
                }
                CallSignal::Ended { at } => self.wind_down(at, notices),
            }
        }
    }

    fn begin_if_wanted(&mut self, at: EpochMs, notices: &mut Vec<Notice>) {
        let wanted = self.settings.record_automatically && !self.stopped_by_user && self.live.is_none();
        if let Some(code) = self.presence.here().filter(|_| wanted).cloned() {
            self.begin(code, at, notices);
        }
    }

    fn begin(&mut self, code: MeetingCode, at: EpochMs, notices: &mut Vec<Notice>) {
        let scheduled = meeting_for(&self.agenda, &code, at).map(|m| m.title.clone());
        let title = scheduled.unwrap_or_else(|| title_from_page(&self.page_title, &code));
        let account_name = self.account_name.clone();
        let recording = Recording { account_name, words_due: self.wants_words(), ..Recording::begin(code, title, at) };
        if let Err(error) = self.ports.store.create(&recording) {
            notices.push(Notice::Failed { id: None, what: error.to_string() });
            return;
        }
        notices.push(started(&recording));
        self.live = Some(Live {
            recording,
            watch: TrackWatch::default(),
            expected: BTreeMap::new(),
            open_tracks: Vec::new(),
            closing: None,
        });
        self.ports.feed.caption_language(&self.settings.caption_language);
        self.ports.feed.begin();
    }

    /// Whether something is to listen to the call when it is over. Whether anything can is found out then.
    fn wants_words(&self) -> bool {
        self.settings.transcription != Scribe::Captions
    }

    fn wind_down(&mut self, ended_at: EpochMs, notices: &mut Vec<Notice>) {
        let now = self.ports.clock.now();
        let Some(live) = self.live.as_mut().filter(|live| live.closing.is_none()) else { return };
        live.closing = Some((now, ended_at));
        notices.push(Notice::Saving { id: live.recording.id.clone() });
        self.ports.feed.end();
    }

    /// After something was written: a full disk ends the recording, and the last track to end closes it.
    fn settle(&mut self, written: Result<(), StorageError>, notices: &mut Vec<Notice>) {
        if let Err(error) = written {
            let id = self.live.as_ref().map(|live| live.recording.id.clone());
            notices.push(Notice::Failed { id, what: error.to_string() });
            if let Some(live) = self.live.as_mut() {
                live.recording.note_problem(&format!("Recording stopped: {error}."));
            }
            let now = self.ports.clock.now();
            self.wind_down(now, notices);
            self.stopped_by_user = true;
            self.close(notices);
            return;
        }
        if self.live.as_ref().is_some_and(|l| l.closing.is_some() && l.open_tracks.is_empty() && !l.expected.is_empty())
        {
            self.close(notices);
        }
    }

    fn close(&mut self, notices: &mut Vec<Notice>) {
        let Some(mut live) = self.live.take() else { return };
        let ended_at = live.closing.map_or_else(|| self.ports.clock.now(), |(_, ended_at)| ended_at);
        live.recording.duration = (ended_at - live.recording.started_at).max(0);
        live.recording.words_due = self.wants_words();
        live.recording.tracks.retain(|track| track.bytes > 0);
        let ports = (self.ports.store.as_ref(), self.ports.catalog.as_ref());
        self.unfinished.finish(ports, live.recording, &self.settings.own_name, notices);
    }
}

/// What the screens are told of a recording under way.
pub(super) fn started(recording: &Recording) -> Notice {
    Notice::Recording { id: recording.id.clone(), since: recording.started_at, title: recording.title.clone() }
}

impl Live {
    fn take_event(&mut self, store: &dyn RecordingStore, event: &FeedEvent) -> Result<(), StorageError> {
        let offset = event.t() - self.recording.started_at;
        let changed = match event {
            FeedEvent::TrackStarted { t, track, media, mime, width, height } => {
                if !is_track_name(track) || self.expected.contains_key(track) {
                    return Ok(());
                }
                self.expected.insert(track.clone(), 0);
                self.open_tracks.push(track.clone());
                self.watch.started(track, *t);
                self.recording.tracks.push(Track {
                    name: track.clone(),
                    media: *media,
                    mime: mime.clone(),
                    offset,
                    width: *width,
                    height: *height,
                    bytes: 0,
                    end: offset,
                });
                true
            }
            FeedEvent::TrackEnded { track, .. } => {
                self.open_tracks.retain(|t| t != track);
                self.watch.ended(track);
                false
            }
            FeedEvent::Tile { track: Some(track), name, .. } => {
                let tile = track.split('.').next().unwrap_or(track);
                self.recording.name_tile(offset.max(0), tile, name)
            }
            FeedEvent::Problem { what, .. } => {
                self.recording.note_problem(what);
                true
            }
            _ => false,
        };
        store.append_event(&self.recording.id, event)?;
        if changed {
            store.save(&self.recording)?;
        }
        Ok(())
    }

    fn take_piece(
        &mut self,
        store: &dyn RecordingStore,
        track: &str,
        seq: u64,
        bytes: &[u8],
        now: EpochMs,
    ) -> Result<(), StorageError> {
        let Some(expected) = self.expected.get_mut(track) else { return Ok(()) };
        // Handed over twice: it is already in the file.
        if seq < *expected {
            return Ok(());
        }
        if seq > *expected {
            self.recording.note_problem(&format!("{track} lost pieces {expected} to {}.", seq - 1));
        }
        *expected = seq + 1;
        self.watch.piece(track, now);
        let started_at = self.recording.started_at;
        let id = self.recording.id.clone();
        let Some(known) = self.recording.track_mut(track) else { return Ok(()) };
        store.append_piece(&id, known, now, bytes)?;
        known.bytes += bytes.len() as u64;
        known.end = now - started_at;
        Ok(())
    }
}
