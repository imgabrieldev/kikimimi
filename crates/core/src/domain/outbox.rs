//! Where recordings are sent: the channels the user added, which meeting goes to which, and how each sending went.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::feed::{FeedEvent, TrackMedia};
use super::meeting::MeetingCode;
use super::recording::{Recording, RecordingId, RecordingState};
use super::transcript::Transcript;
use super::{EpochMs, OffsetMs};

/// A call shorter than this was somebody checking the camera.
const LEAST_CALL_MS: OffsetMs = 60_000;
/// How often a sending is tried before it is given up: about a day with the app open. A computer that slept over the
/// weekend has used up none of them.
const MOST_TRIES: u32 = 28;
/// The first wait after a sending that failed. Each one after it is twice as long, up to an hour.
const FIRST_WAIT_MS: i64 = 60_000;
const LONGEST_WAIT_MS: i64 = 3_600_000;
/// A recording that begins this soon after another of the same meeting is the same call: its page was loaded again, or
/// the user left and came back.
const SAME_CALL_MS: i64 = 15 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Discord,
    Slack,
}

/// What opens a channel to whoever has it. It cannot be written into an answer, and does not show in one.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// For the service it is of, and the file it is kept in.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "(secret)")
    }
}

/// `discord-<webhook>` or `slack-<team>-<channel>`: derived, so a channel added again is the same one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelId(pub String);

impl ChannelId {
    /// What one key opens as a whole. A webhook opens one channel, and has none.
    fn workspace(&self) -> Option<&str> {
        self.0.strip_prefix("slack-")?.split_once('-').map(|(team, _)| team)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: ChannelId,
    pub service: Service,
    pub name: String,
    /// The workspace it is in, when the service says it.
    pub team: String,
    /// Not everybody in the workspace sees it.
    pub private: bool,
    /// The service's own name for it.
    pub place: String,
    pub key: Secret,
    /// The most bytes one file may have there.
    pub limit: u64,
}

/// Where a meeting goes, every time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub channel: ChannelId,
    #[serde(default)]
    pub transcript: bool,
    /// When the channel was chosen. A recording that ended before is not sent by itself.
    pub since: EpochMs,
}

/// Why a recording did not arrive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trouble {
    /// Nothing answered.
    Offline,
    /// The service asked to wait, or was not well.
    Busy,
    /// The channel or its webhook is not there any more.
    Gone,
    /// The key is not taken any more.
    Refused,
    /// The app was not invited to the channel.
    NotInvited,
    /// The channel takes no file this large, however small it was made.
    TooBig,
    /// There is no `ffmpeg` on this computer.
    NoTool,
    DiskFull,
    /// Anything else, in the words of whoever said it.
    Other {
        said: String,
    },
}

impl Trouble {
    /// Whether waiting may be enough.
    pub fn passes(&self) -> bool {
        matches!(self, Self::Offline | Self::Busy)
    }
}

/// Why the app did not send a recording that has a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hold {
    TooShort,
    /// Nobody else was seen or heard.
    Alone,
    /// The user stopped it.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum DeliveryState {
    Waiting {
        /// Not before this.
        from: EpochMs,
        /// What went wrong the last time.
        why: Option<Trouble>,
    },
    Sent {
        at: EpochMs,
    },
    /// Given up, until the user asks again.
    Failed {
        why: Trouble,
    },
    Held {
        why: Hold,
    },
}

/// How much of a recording is in the channel already. None of it is posted again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// The size the files are made for. Zero until the first is.
    pub limit: u64,
    /// How many files it takes, and how many are there.
    pub parts: u32,
    pub posted: u32,
    /// The moment of the call that what is there goes up to.
    pub until: OffsetMs,
    /// The transcript is there too.
    pub transcript: bool,
}

/// One recording on its way to one channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub channel: ChannelId,
    /// The channel's name then, for when it was taken away.
    pub name: String,
    pub transcript: bool,
    pub asked_at: EpochMs,
    pub state: DeliveryState,
    #[serde(default)]
    pub progress: Progress,
    /// How many times in a row it failed.
    #[serde(default)]
    pub tries: u32,
    /// The user asked for this one. What they choose for the meeting says nothing of it.
    #[serde(default)]
    pub by_hand: bool,
}

impl Delivery {
    fn to(channel: &Channel, transcript: bool, now: EpochMs, state: DeliveryState) -> Self {
        Self {
            channel: channel.id.clone(),
            name: channel.name.clone(),
            transcript,
            asked_at: now,
            state,
            progress: Progress::default(),
            tries: 0,
            by_hand: false,
        }
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.state, DeliveryState::Waiting { .. })
    }

    fn is_cancelled(&self) -> bool {
        self.state == DeliveryState::Held { why: Hold::Cancelled }
    }

    fn cancel(&mut self) {
        self.state = DeliveryState::Held { why: Hold::Cancelled };
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outbox {
    pub channels: Vec<Channel>,
    pub rules: BTreeMap<MeetingCode, Rule>,
    pub deliveries: BTreeMap<RecordingId, Vec<Delivery>>,
}

impl Outbox {
    pub fn channel(&self, id: &ChannelId) -> Option<&Channel> {
        self.channels.iter().find(|channel| channel.id == *id)
    }

    /// Adds a channel. One that was there gets its new key, and keeps its meetings and what the user said of it.
    pub fn add(&mut self, channel: Channel) {
        match self.channels.iter_mut().find(|known| known.id == channel.id) {
            Some(known) => {
                let name = if channel.service == Service::Discord { known.name.clone() } else { channel.name };
                *known = Channel { name, limit: known.limit, ..channel };
            }
            None => self.channels.push(channel),
        }
    }

    /// Gives the key that has just opened these channels to what is here already of the same workspace.
    pub fn renew(&mut self, opened: &[Channel]) {
        for known in &mut self.channels {
            let same = |one: &&Channel| known.id.workspace().is_some_and(|own| one.id.workspace() == Some(own));
            if let Some(one) = opened.iter().find(same) {
                known.key = one.key.clone();
            }
        }
    }

    /// Changes what a channel is called here, and the size of its files. An empty name leaves the one it has.
    pub fn describe(&mut self, id: &ChannelId, name: &str, limit: u64) -> bool {
        let Some(channel) = self.channels.iter_mut().find(|channel| channel.id == *id) else { return false };
        if !name.trim().is_empty() {
            channel.name = name.trim().to_string();
        }
        channel.limit = limit;
        true
    }

    /// Takes a channel away, with the meetings that went there and what was still on its way.
    pub fn remove(&mut self, id: &ChannelId) {
        self.channels.retain(|channel| channel.id != *id);
        self.rules.retain(|_, rule| rule.channel != *id);
        self.deliveries
            .values_mut()
            .flatten()
            .filter(|d| d.channel == *id && d.is_waiting())
            .for_each(Delivery::cancel);
    }

    /// Sends a meeting to a channel from now on, or nowhere. `false` when there is no such channel.
    pub fn choose(&mut self, code: MeetingCode, to: Option<(ChannelId, bool)>, now: EpochMs) -> bool {
        let Some((id, transcript)) = to else {
            self.rules.remove(&code);
            self.redirect(&code, None, now);
            return true;
        };
        let Some(channel) = self.channel(&id).cloned() else { return false };
        self.redirect(&code, Some((&channel, transcript)), now);
        // Another choice about the transcript does not start it over.
        let since = self.rules.get(&code).filter(|rule| rule.channel == id).map_or(now, |rule| rule.since);
        self.rules.insert(code, Rule { channel: id, transcript, since });
        true
    }

    /// What is still on its way because of a meeting's choice goes where the meeting goes now. It loses its transcript
    /// when the user turns that off, and never gains one: it was put on its way without it.
    fn redirect(&mut self, code: &MeetingCode, to: Option<(&Channel, bool)>, now: EpochMs) {
        for (_, all) in self.deliveries.iter_mut().filter(|(id, _)| id.is_of(code)) {
            let Some(going) = all.iter_mut().find(|delivery| delivery.is_waiting() && !delivery.by_hand) else {
                continue;
            };
            let had_transcript = going.transcript;
            if let Some((_, transcript)) = to.filter(|(channel, _)| channel.id == going.channel) {
                going.transcript = had_transcript && transcript;
                continue;
            }
            going.cancel();
            let Some((channel, transcript)) = to else { continue };
            let transcript = had_transcript && transcript;
            let waiting = DeliveryState::Waiting { from: now, why: None };
            match all.iter_mut().find(|known| known.channel == channel.id) {
                // The user went back to the channel it was going to at first.
                Some(known) if known.is_cancelled() => (known.state, known.transcript) = (waiting, transcript),
                Some(_) => {}
                None => all.push(Delivery::to(channel, transcript, now, waiting)),
            }
        }
    }

    /// Whether something was decided about a recording: it was put on its way, or kept here, even before its call ended.
    /// That holds whatever channel its meeting gets after.
    pub fn is_settled(&self, id: &RecordingId) -> bool {
        self.deliveries.contains_key(id)
    }

    /// Whether a recording has a channel to go to by itself, and nothing was decided about it yet.
    pub fn wants(&self, recording: &Recording) -> bool {
        let Some(rule) = self.rules.get(&recording.code) else { return false };
        recording.state == RecordingState::Finished
            && recording.started_at + recording.duration >= rule.since
            && !self.is_settled(&recording.id)
    }

    /// Puts a finished recording on its way when its meeting has a channel. One that was too short, or [without
    /// company](had_company), is held. `true` when that changed something.
    pub fn enlist(&mut self, recording: &Recording, company: bool, now: EpochMs) -> bool {
        let rule = self.rules.get(&recording.code).filter(|_| self.wants(recording));
        let Some((rule, channel)) = rule.and_then(|rule| Some((rule, self.channel(&rule.channel)?))) else {
            return false;
        };
        let state = if recording.duration < LEAST_CALL_MS {
            DeliveryState::Held { why: Hold::TooShort }
        } else if !company {
            DeliveryState::Held { why: Hold::Alone }
        } else {
            DeliveryState::Waiting { from: now, why: None }
        };
        let delivery = Delivery::to(channel, rule.transcript, now, state);
        self.deliveries.entry(recording.id.clone()).or_default().push(delivery);
        true
    }

    /// Sends a recording because the user asked, and now. What is in the channel of a sending that did not end is not
    /// posted again.
    pub fn ask(&mut self, id: &RecordingId, to: &ChannelId, transcript: bool, now: EpochMs) -> bool {
        let Some(channel) = self.channel(to) else { return false };
        let mut fresh = Delivery::to(channel, transcript, now, DeliveryState::Waiting { from: now, why: None });
        fresh.by_hand = true;
        let all = self.deliveries.entry(id.clone()).or_default();
        match all.iter_mut().find(|delivery| delivery.channel == *to) {
            Some(known) => {
                if let DeliveryState::Waiting { from, .. } = &mut known.state {
                    // It may have failed, and be waiting for its next try.
                    *from = now.min(*from);
                    (known.transcript, known.by_hand) = (transcript, true);
                    return true;
                }
                if !matches!(known.state, DeliveryState::Sent { .. }) {
                    fresh.progress = known.progress;
                }
                *known = fresh;
            }
            None => all.push(fresh),
        }
        true
    }

    /// The recording of the same meeting before this one, when the user kept it here. That they sent it somewhere else by
    /// hand after that takes nothing back.
    pub fn kept_before(&self, recording: &Recording) -> Option<RecordingId> {
        let (id, all) = self.deliveries.range(..&recording.id).rev().find(|(id, _)| id.is_of(&recording.code))?;
        let kept = all.iter().any(Delivery::is_cancelled) && all.iter().all(|d| d.is_cancelled() || d.by_hand);
        kept.then(|| id.clone())
    }

    /// Keeps a recording here, as the one `before` it was, when it is the same call that goes on. `true` when it is.
    /// The meeting may have another channel by now, or none: what the user said was about the call.
    pub fn keep_out(&mut self, recording: &Recording, before: &Recording, now: EpochMs) -> bool {
        let goes_on = recording.started_at - (before.started_at + before.duration) <= SAME_CALL_MS;
        let kept = self.deliveries.get(&before.id).and_then(|all| all.iter().rfind(|d| d.is_cancelled()));
        let Some(kept) = kept.filter(|_| goes_on).cloned() else { return false };
        let rest = Delivery { asked_at: now, progress: Progress::default(), tries: 0, by_hand: false, ..kept };
        self.deliveries.insert(recording.id.clone(), vec![rest]);
        true
    }

    pub fn delivery(&self, id: &RecordingId, to: &ChannelId) -> Option<&Delivery> {
        self.deliveries.get(id)?.iter().find(|delivery| delivery.channel == *to)
    }

    fn delivery_mut(&mut self, id: &RecordingId, to: &ChannelId) -> Option<&mut Delivery> {
        self.deliveries.get_mut(id)?.iter_mut().find(|delivery| delivery.channel == *to)
    }

    /// Does not send a recording, not even one that is still being made.
    pub fn cancel(&mut self, id: &RecordingId, to: &ChannelId, now: EpochMs) {
        if let Some(delivery) = self.delivery_mut(id, to) {
            if delivery.is_waiting() {
                delivery.cancel();
            }
        } else if let Some(channel) = self.channel(to) {
            // With what its meeting has, for when the user sends it after all.
            let rule = self.rules.iter().find(|(code, rule)| id.is_of(code) && rule.channel == *to);
            let transcript = rule.is_some_and(|(_, rule)| rule.transcript);
            let delivery = Delivery::to(channel, transcript, now, DeliveryState::Held { why: Hold::Cancelled });
            self.deliveries.entry(id.clone()).or_default().push(delivery);
        }
    }

    /// The recordings whose time has come, and where they go. The first is the next one.
    pub fn due(&self, now: EpochMs) -> impl Iterator<Item = (&RecordingId, &Delivery)> {
        let ready = move |d: &Delivery| matches!(d.state, DeliveryState::Waiting { from, .. } if from <= now);
        self.deliveries
            .iter()
            .flat_map(|(id, all)| all.iter().map(move |delivery| (id, delivery)))
            .filter(move |(_, d)| ready(d))
    }

    /// The recordings that still have somewhere to go.
    pub fn waiting(&self) -> Vec<RecordingId> {
        let some = |all: &Vec<Delivery>| all.iter().any(Delivery::is_waiting);
        self.deliveries.iter().filter(|(_, all)| some(all)).map(|(id, _)| id.clone()).collect()
    }

    /// Notes how far a sending is. One that was cancelled meanwhile stays so. When its files had to be made smaller, the
    /// channel's next ones are made so from the start.
    pub fn progress(&mut self, id: &RecordingId, to: &ChannelId, progress: Progress) {
        let Some(delivery) = self.delivery_mut(id, to) else { return };
        let shrank = progress.limit < delivery.progress.limit;
        if progress.posted > delivery.progress.posted {
            delivery.tries = 0;
        }
        delivery.progress = progress;
        if let Some(channel) = self.channels.iter_mut().find(|channel| channel.id == *to).filter(|_| shrank) {
            channel.limit = channel.limit.min(progress.limit);
        }
    }

    pub fn sent(&mut self, id: &RecordingId, to: &ChannelId, now: EpochMs) {
        if let Some(delivery) = self.delivery_mut(id, to) {
            delivery.state = DeliveryState::Sent { at: now };
        }
    }

    /// Notes what went wrong. What may pass is tried again: after what the service `asked` for, or a wait that grows.
    pub fn failed(&mut self, id: &RecordingId, to: &ChannelId, why: Trouble, asked: Option<i64>, now: EpochMs) {
        let Some(delivery) = self.delivery_mut(id, to).filter(|delivery| delivery.is_waiting()) else { return };
        delivery.tries += 1;
        delivery.state = if why.passes() && delivery.tries < MOST_TRIES {
            let grown = FIRST_WAIT_MS << (delivery.tries - 1).min(16);
            DeliveryState::Waiting { from: now + asked.unwrap_or(0).max(grown.min(LONGEST_WAIT_MS)), why: Some(why) }
        } else {
            DeliveryState::Failed { why }
        };
    }

    pub fn forget(&mut self, id: &RecordingId) -> bool {
        self.deliveries.remove(id).is_some()
    }

    /// How the last recording of a meeting went to its channels.
    pub fn last_of(&self, code: &MeetingCode) -> Option<(&RecordingId, &[Delivery])> {
        let (id, all) = self.deliveries.iter().rev().find(|(id, _)| id.is_of(code))?;
        Some((id, all))
    }
}

/// Whether somebody else was in the call: their camera was on, they said something, or they were only there.
pub fn had_company(recording: &Recording, transcript: &Transcript, events: &[FeedEvent]) -> bool {
    let seen = recording.tracks.iter().any(|track| track.media == TrackMedia::Camera && track.bytes > 0);
    let heard = transcript.lines.iter().any(|line| !line.is_self);
    // Cameras can be off and captions can fail. The page still tells who is in the call, the user among them.
    let there: BTreeSet<&str> = events
        .iter()
        .filter_map(|event| match event {
            FeedEvent::Tile { participant, name, .. } if !name.is_empty() => Some(participant.as_str()),
            _ => None,
        })
        .collect();
    seen || heard || there.len() > 1
}

#[cfg(test)]
mod tests {
    use super::super::transcript::Line;
    use super::*;

    const NOW: EpochMs = 1_798_036_200_000;
    const HOUR: i64 = 3_600_000;

    /// What goes first at a moment.
    fn next(outbox: &Outbox, now: EpochMs) -> Option<(RecordingId, ChannelId)> {
        outbox.due(now).next().map(|(id, delivery)| (id.clone(), delivery.channel.clone()))
    }

    fn channel(name: &str) -> Channel {
        Channel {
            id: ChannelId(format!("discord-{name}")),
            service: Service::Discord,
            name: name.into(),
            team: String::new(),
            private: false,
            place: name.into(),
            key: Secret::new("hush"),
            limit: 1000,
        }
    }

    fn code() -> MeetingCode {
        MeetingCode::parse("aaa-aaaa-aaa").unwrap()
    }

    fn daily() -> ChannelId {
        channel("daily").id
    }

    fn recording(started_at: EpochMs, minutes: i64) -> Recording {
        let mut recording = Recording::begin(code(), "Daily".into(), started_at);
        recording.state = RecordingState::Finished;
        recording.duration = minutes * 60_000;
        recording
    }

    fn said(is_self: bool) -> Transcript {
        Transcript { lines: vec![Line { start: 0, end: 1, speaker: "x".into(), is_self, text: "Oi.".into() }] }
    }

    /// With the meeting's channel chosen now.
    fn outbox() -> Outbox {
        let mut outbox = Outbox::default();
        outbox.add(channel("daily"));
        assert!(outbox.choose(code(), Some((daily(), false)), NOW));
        outbox
    }

    fn state<'a>(outbox: &'a Outbox, recording: &Recording) -> &'a DeliveryState {
        &outbox.delivery(&recording.id, &daily()).unwrap().state
    }

    #[test]
    fn a_recording_goes_where_its_meeting_goes_and_only_once() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        assert!(outbox.enlist(&call, true, NOW + HOUR));
        assert_eq!(next(&outbox, NOW + HOUR), Some((call.id.clone(), daily())));
        assert!(!outbox.enlist(&call, true, NOW + HOUR));
        outbox.sent(&call.id, &daily(), NOW + HOUR);
        assert!(!outbox.enlist(&call, true, NOW + HOUR), "nor after it arrived");
        assert_eq!((next(&outbox, i64::MAX), outbox.waiting()), (None, vec![]));
    }

    #[test]
    fn what_ended_before_the_choice_stays_here() {
        let mut outbox = outbox();
        assert!(!outbox.enlist(&recording(NOW - HOUR, 15), true, NOW));
        assert!(outbox.enlist(&recording(NOW - 5 * 60_000, 15), true, NOW), "one that was still on counts");
        let mut other = recording(NOW, 15);
        other.code = MeetingCode::parse("bbb-bbbb-bbb").unwrap();
        assert!(!outbox.enlist(&other, true, NOW), "a meeting with no channel");
        let mut open = recording(NOW + HOUR, 15);
        open.state = RecordingState::Open;
        assert!(!outbox.enlist(&open, true, NOW));
    }

    #[test]
    fn another_channel_starts_over_and_another_transcript_choice_does_not() {
        let mut outbox = outbox();
        outbox.add(channel("other"));
        outbox.choose(code(), Some((daily(), true)), NOW + HOUR);
        assert_eq!(outbox.rules[&code()], Rule { channel: daily(), transcript: true, since: NOW });
        outbox.choose(code(), Some((channel("other").id, true)), NOW + HOUR);
        assert_eq!(outbox.rules[&code()].since, NOW + HOUR);
        assert!(!outbox.choose(code(), Some((ChannelId("discord-gone".into()), true)), NOW));
        assert!(outbox.choose(code(), None, NOW) && outbox.rules.is_empty());
    }

    #[test]
    fn a_call_nobody_joined_is_not_posted_by_itself() {
        let hold = |call: Recording, company: bool| {
            let mut outbox = outbox();
            assert!(outbox.enlist(&call, company, NOW));
            state(&outbox, &call).clone()
        };
        assert_eq!(hold(recording(NOW, 0), true), DeliveryState::Held { why: Hold::TooShort });
        assert_eq!(hold(recording(NOW, 15), false), DeliveryState::Held { why: Hold::Alone });
        assert_eq!(hold(recording(NOW, 15), true), DeliveryState::Waiting { from: NOW, why: None });
    }

    #[test]
    fn company_is_whoever_was_seen_or_heard_or_only_there() {
        let nothing = Transcript::default();
        let call = recording(NOW, 15);
        assert!(!had_company(&call, &nothing, &[]) && !had_company(&call, &said(true), &[]));
        assert!(had_company(&call, &said(false), &[]));

        let mut seen = recording(NOW, 15);
        let mut camera = super::super::recording::Track {
            name: "camera-00".into(),
            media: TrackMedia::OwnCamera,
            mime: "video/mp4".into(),
            offset: 0,
            width: 0,
            height: 0,
            bytes: 1,
            end: 1,
        };
        seen.tracks.push(camera.clone());
        assert!(!had_company(&seen, &nothing, &[]), "my own camera is not company");
        camera.media = TrackMedia::Camera;
        seen.tracks.push(camera);
        assert!(had_company(&seen, &nothing, &[]));

        // The captions failed and every camera is off.
        let tile = |participant: &str, name: &str| FeedEvent::Tile {
            t: NOW,
            participant: participant.into(),
            name: name.into(),
            track: None,
        };
        let me = [tile("1", "You"), tile("1", "Davi"), tile("2", "")];
        assert!(!had_company(&call, &nothing, &me), "nor is my own tile, or one with nobody in it");
        assert!(had_company(&call, &nothing, &[tile("1", "You"), tile("2", "Bia")]));
    }

    #[test]
    fn the_user_can_send_what_the_app_would_not() {
        let (mut outbox, call) = (outbox(), recording(NOW - HOUR, 0));
        assert!(outbox.ask(&call.id, &daily(), true, NOW));
        assert!(outbox.delivery(&call.id, &daily()).unwrap().transcript);
        assert!(next(&outbox, NOW).is_some());
        assert!(!outbox.ask(&call.id, &ChannelId("discord-gone".into()), true, NOW));
    }

    #[test]
    fn what_may_pass_is_tried_for_a_day_and_the_rest_is_given_up() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        let (mut now, mut waits) = (NOW, Vec::new());
        while let DeliveryState::Waiting { from, .. } = *state(&outbox, &call) {
            waits.push((from - now) / 60_000);
            now = from;
            assert!(next(&outbox, now - 1).is_none() || waits.len() == 1);
            outbox.failed(&call.id, &daily(), Trouble::Offline, None, now);
        }
        assert_eq!(waits[..9], [0, 1, 2, 4, 8, 16, 32, 60, 60]);
        assert!((20 * HOUR..28 * HOUR).contains(&(now - NOW)), "{} h", (now - NOW) / HOUR);
        assert_eq!(*state(&outbox, &call), DeliveryState::Failed { why: Trouble::Offline });
        outbox.ask(&call.id, &daily(), false, now);
        outbox.failed(&call.id, &daily(), Trouble::Gone, None, now);
        assert_eq!(*state(&outbox, &call), DeliveryState::Failed { why: Trouble::Gone });
    }

    #[test]
    fn a_service_that_asks_for_time_gets_it_and_what_arrives_starts_the_count_over() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        outbox.failed(&call.id, &daily(), Trouble::Busy, Some(300_000), NOW);
        assert_eq!((next(&outbox, NOW + 299_999), next(&outbox, NOW + 300_000).is_some()), (None, true));
        outbox.failed(&call.id, &daily(), Trouble::Busy, Some(5), NOW);
        assert_eq!(next(&outbox, NOW + 119_999), None, "and never less than what it would have waited");
        outbox.progress(&call.id, &daily(), Progress { posted: 1, ..Progress::default() });
        outbox.failed(&call.id, &daily(), Trouble::Busy, None, NOW);
        assert!(next(&outbox, NOW + 60_000).is_some());
    }

    #[test]
    fn a_channel_that_takes_less_is_remembered() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        let made_for = |limit| Progress { limit, parts: 1, ..Progress::default() };
        outbox.progress(&call.id, &daily(), made_for(1000));
        assert_eq!(outbox.channels[0].limit, 1000);
        outbox.progress(&call.id, &daily(), made_for(500));
        assert_eq!(outbox.channels[0].limit, 500);
        outbox.describe(&daily(), "", 9000);
        outbox.progress(&call.id, &daily(), made_for(500));
        assert_eq!(outbox.channels[0].limit, 9000, "what the user says after it counts");
    }

    #[test]
    fn asked_again_a_sending_that_did_not_end_goes_on_and_a_done_one_starts_over() {
        let (mut outbox, call) = (outbox(), recording(NOW, 60));
        outbox.enlist(&call, true, NOW);
        let half = Progress { limit: 1000, parts: 4, posted: 2, until: 30 * 60_000, transcript: true };
        outbox.progress(&call.id, &daily(), half);
        outbox.ask(&call.id, &daily(), false, NOW + 1);
        assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().asked_at, NOW, "one on its way is left alone");
        outbox.failed(&call.id, &daily(), Trouble::Gone, None, NOW);
        outbox.ask(&call.id, &daily(), false, NOW);
        assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().progress, half);
        outbox.cancel(&call.id, &daily(), NOW);
        outbox.ask(&call.id, &daily(), false, NOW);
        assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().progress, half, "stopped by the user is not done");
        outbox.sent(&call.id, &daily(), NOW);
        outbox.ask(&call.id, &daily(), false, NOW);
        assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().progress, Progress::default());
    }

    #[test]
    fn one_that_waits_for_its_next_try_goes_at_once_when_the_user_asks() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        outbox.failed(&call.id, &daily(), Trouble::Offline, None, NOW);
        assert_eq!(next(&outbox, NOW + 5), None);
        outbox.ask(&call.id, &daily(), false, NOW + 5);
        assert!(next(&outbox, NOW + 5).is_some());
        assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().tries, 1, "and the count goes on");
    }

    #[test]
    fn cancelled_stays_cancelled_whatever_the_work_says_after() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        outbox.cancel(&call.id, &daily(), NOW);
        outbox.failed(&call.id, &daily(), Trouble::Offline, None, NOW);
        assert_eq!(*state(&outbox, &call), DeliveryState::Held { why: Hold::Cancelled });
        assert!(!outbox.enlist(&call, true, NOW), "and it is not taken up again");
    }

    #[test]
    fn what_waits_because_of_a_meeting_goes_where_the_meeting_goes() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.add(channel("other"));
        let other = channel("other").id;
        outbox.enlist(&call, true, NOW);
        assert!(outbox.choose(code(), Some((other.clone(), false)), NOW));
        assert_eq!(next(&outbox, NOW), Some((call.id.clone(), other.clone())), "and to that one only");
        assert_eq!(*state(&outbox, &call), DeliveryState::Held { why: Hold::Cancelled });
        assert!(outbox.choose(code(), Some((daily(), false)), NOW));
        assert_eq!(next(&outbox, NOW), Some((call.id.clone(), daily())), "and back, when the user goes back");
        assert!(outbox.choose(code(), None, NOW));
        assert_eq!((next(&outbox, i64::MAX), outbox.waiting()), (None, vec![]), "and nowhere");

        // One that is there already is not taken back, nor sent to the next channel.
        let (mut outbox, done) = (self::outbox(), recording(NOW, 15));
        outbox.add(channel("other"));
        outbox.enlist(&done, true, NOW);
        outbox.sent(&done.id, &daily(), NOW);
        assert!(outbox.choose(code(), Some((other, false)), NOW));
        assert_eq!((state(&outbox, &done), next(&outbox, i64::MAX)), (&DeliveryState::Sent { at: NOW }, None));
    }

    #[test]
    fn what_the_user_asked_for_by_hand_does_not_follow_the_meeting() {
        let (mut outbox, call, waits) = (outbox(), recording(NOW, 15), recording(NOW + HOUR, 15));
        outbox.ask(&call.id, &daily(), true, NOW);
        outbox.enlist(&waits, true, NOW);
        // Asked for while it waited, it is by hand from then on.
        outbox.ask(&waits.id, &daily(), true, NOW);
        assert!(outbox.choose(code(), None, NOW));
        assert_eq!(outbox.waiting(), [call.id.clone(), waits.id]);
        assert!(outbox.delivery(&call.id, &daily()).unwrap().transcript);
    }

    #[test]
    fn a_transcript_turned_off_is_off_for_what_waits_and_one_turned_on_is_for_the_next() {
        let with = |chosen: bool, then: bool, to: &str| {
            let (mut outbox, call) = (Outbox::default(), recording(NOW, 15));
            for name in ["daily", "other"] {
                outbox.add(channel(name));
            }
            assert!(outbox.choose(code(), Some((daily(), chosen)), NOW));
            outbox.enlist(&call, true, NOW);
            assert!(outbox.choose(code(), Some((channel(to).id, then)), NOW));
            let (id, to) = next(&outbox, NOW).unwrap();
            outbox.delivery(&id, &to).unwrap().transcript
        };
        for to in ["daily", "other"] {
            assert!(with(true, true, to) && !with(true, false, to) && !with(false, true, to), "{to}");
        }
    }

    #[test]
    fn one_on_its_way_that_is_asked_for_again_takes_the_new_choice_of_transcript() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.enlist(&call, true, NOW);
        for wanted in [true, false] {
            assert!(outbox.ask(&call.id, &daily(), wanted, NOW));
            assert_eq!(outbox.delivery(&call.id, &daily()).unwrap().transcript, wanted);
        }
        assert_eq!(outbox.deliveries[&call.id].len(), 1);
    }

    #[test]
    fn the_rest_of_a_call_that_was_kept_here_stays_here() {
        let (mut outbox, first) = (outbox(), recording(NOW, 15));
        let after = |minutes: i64| recording(NOW + (15 + minutes) * 60_000, 15);
        assert_eq!(outbox.kept_before(&after(1)), None, "nothing was kept");
        outbox.cancel(&first.id, &daily(), NOW);
        assert_eq!(outbox.kept_before(&after(1)), Some(first.id.clone()));
        assert!(!outbox.keep_out(&after(16), &first, NOW), "another call, later in the day");
        assert!(outbox.wants(&after(16)));
        assert!(outbox.keep_out(&after(15), &first, NOW));
        assert!(!outbox.wants(&after(15)));
        assert_eq!(*state(&outbox, &after(15)), DeliveryState::Held { why: Hold::Cancelled });

        // One that went, or a call of another meeting, says nothing of this one.
        let mut other = after(17);
        other.code = MeetingCode::parse("bbb-bbbb-bbb").unwrap();
        other.id = RecordingId::derive(&other.code, other.started_at);
        assert_eq!(outbox.kept_before(&other), None);
        outbox.ask(&after(15).id, &daily(), false, NOW);
        assert_eq!(outbox.kept_before(&after(17)), None);
    }

    #[test]
    fn the_rest_of_a_call_stays_here_when_its_beginning_went_somewhere_else_by_hand() {
        let (mut outbox, first, rest) = (outbox(), recording(NOW, 15), recording(NOW + 16 * 60_000, 15));
        let other = channel("other");
        outbox.add(other.clone());
        outbox.cancel(&first.id, &daily(), NOW);
        assert!(outbox.ask(&first.id, &other.id, false, NOW + 1));
        outbox.sent(&first.id, &other.id, NOW + 2);
        assert_eq!(outbox.kept_before(&rest), Some(first.id.clone()));
        assert!(outbox.keep_out(&rest, &first, NOW + 3) && !outbox.wants(&rest));
        assert_eq!(
            (outbox.deliveries[&rest.id].len(), state(&outbox, &rest)),
            (1, &DeliveryState::Held { why: Hold::Cancelled })
        );
    }

    #[test]
    fn the_rest_of_a_call_goes_after_a_beginning_that_only_changed_its_channel() {
        let (mut outbox, first, rest) = (outbox(), recording(NOW, 15), recording(NOW + 16 * 60_000, 15));
        outbox.add(channel("other"));
        assert!(outbox.enlist(&first, true, NOW + 1));
        outbox.choose(code(), Some((channel("other").id, false)), NOW + 2);
        assert_eq!((outbox.deliveries[&first.id].len(), outbox.kept_before(&rest)), (2, None));
        assert!(outbox.wants(&rest));
    }

    #[test]
    fn a_call_that_was_kept_here_does_not_go_to_the_meetings_next_channel() {
        let (mut outbox, first) = (outbox(), recording(NOW, 15));
        outbox.add(channel("other"));
        outbox.cancel(&first.id, &daily(), NOW + 1);
        // Chosen in the same call, and meant for the next ones.
        assert!(outbox.choose(code(), Some((channel("other").id, false)), NOW + 2));
        assert!(!outbox.enlist(&first, true, NOW + HOUR));
        let rest = recording(NOW + 16 * 60_000, 15);
        assert!(outbox.kept_before(&rest).is_some() && outbox.keep_out(&rest, &first, NOW + HOUR));
        assert!(!outbox.enlist(&rest, true, NOW + HOUR), "nor does the rest of it");
        assert_eq!((next(&outbox, i64::MAX), outbox.waiting()), (None, vec![]));
        assert!(outbox.enlist(&recording(NOW + 24 * HOUR, 15), true, NOW + 25 * HOUR), "the next day's does");

        // Nor when the meeting went nowhere for a moment, and the user sent the first by hand after.
        assert!(outbox.choose(code(), None, NOW + 3));
        assert!(outbox.ask(&first.id, &daily(), false, NOW + HOUR));
        outbox.sent(&first.id, &daily(), NOW + HOUR);
        assert!(outbox.choose(code(), Some((channel("other").id, false)), NOW + 4));
        assert!(!outbox.wants(&first));
    }

    #[test]
    fn one_kept_here_during_the_call_can_still_go_with_what_its_meeting_has() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.choose(code(), Some((daily(), true)), NOW);
        outbox.cancel(&call.id, &daily(), NOW);
        assert!(outbox.delivery(&call.id, &daily()).unwrap().transcript);
        let other = RecordingId::derive(&MeetingCode::parse("bbb-bbbb-bbb").unwrap(), NOW);
        outbox.cancel(&other, &daily(), NOW);
        assert!(!outbox.delivery(&other, &daily()).unwrap().transcript, "a meeting that did not choose it");
    }

    #[test]
    fn the_last_one_of_a_meeting_is_the_newest_of_it() {
        let (mut outbox, one, two) = (outbox(), recording(NOW, 15), recording(NOW + HOUR, 15));
        assert_eq!(outbox.last_of(&code()), None);
        outbox.enlist(&two, true, NOW);
        outbox.enlist(&one, true, NOW);
        let mut other = recording(NOW + 2 * HOUR, 15);
        other.id = RecordingId::derive(&MeetingCode::parse("bbb-bbbb-bbb").unwrap(), other.started_at);
        outbox.ask(&other.id, &daily(), false, NOW);
        let (id, deliveries) = outbox.last_of(&code()).unwrap();
        assert_eq!((id, deliveries.len()), (&two.id, 1));
    }

    #[test]
    fn a_new_key_is_for_every_channel_of_its_workspace() {
        let slack = |id: &str, key: &str| Channel {
            id: ChannelId(id.into()),
            service: Service::Slack,
            key: Secret::new(key),
            ..channel("x")
        };
        let mut outbox = Outbox::default();
        for id in ["slack-T1-C1", "slack-T1-C2", "slack-T2-C1"] {
            outbox.add(slack(id, "old"));
        }
        outbox.add(channel("daily"));
        // The new one does not open the private channel C2 any more. It is still the workspace's.
        outbox.renew(&[slack("slack-T1-C1", "new"), slack("slack-T1-C9", "new")]);
        let keys: Vec<_> = outbox.channels.iter().map(|channel| channel.key.reveal()).collect();
        assert_eq!(keys, ["new", "new", "old", "hush"]);
        outbox.renew(&[channel("another")]);
        assert_eq!(outbox.channels[3].key.reveal(), "hush", "a webhook opens its own channel and no other");
    }

    #[test]
    fn a_call_can_be_kept_here_before_it_ends() {
        let (mut outbox, call) = (outbox(), recording(NOW, 15));
        outbox.cancel(&call.id, &daily(), NOW);
        assert!(!outbox.enlist(&call, true, NOW + HOUR));
        assert_eq!((next(&outbox, i64::MAX), outbox.waiting()), (None, vec![]));
        assert!(outbox.ask(&call.id, &daily(), false, NOW + HOUR), "and sent after all, when the user asks");
        assert!(next(&outbox, NOW + HOUR).is_some());
        outbox.sent(&call.id, &daily(), NOW + HOUR);
        outbox.cancel(&call.id, &daily(), NOW + HOUR);
        assert_eq!(*state(&outbox, &call), DeliveryState::Sent { at: NOW + HOUR }, "what is there cannot be stopped");
    }

    #[test]
    fn a_channel_taken_away_takes_its_meetings_and_what_was_on_its_way() {
        let (mut outbox, call, done) = (outbox(), recording(NOW, 15), recording(NOW + HOUR, 15));
        outbox.enlist(&call, true, NOW);
        outbox.enlist(&done, true, NOW);
        outbox.sent(&done.id, &daily(), NOW);
        outbox.remove(&daily());
        assert!(outbox.channels.is_empty() && outbox.rules.is_empty() && outbox.waiting().is_empty());
        assert_eq!(*state(&outbox, &done), DeliveryState::Sent { at: NOW }, "what was sent is still known");
    }

    #[test]
    fn a_channel_added_again_keeps_its_meetings_and_its_name() {
        let mut outbox = outbox();
        assert!(outbox.describe(&daily(), " O time ", 5000) && outbox.describe(&daily(), " ", 5000));
        outbox.add(Channel { key: Secret::new("new"), ..channel("daily") });
        assert_eq!((outbox.channels.len(), outbox.channels[0].key.reveal()), (1, "new"));
        assert_eq!((outbox.channels[0].name.as_str(), outbox.channels[0].limit), ("O time", 5000));
        assert_eq!(outbox.rules.len(), 1);
        // Slack's channels have a name of their own.
        outbox.add(Channel { service: Service::Slack, name: "#renamed".into(), ..channel("daily") });
        assert_eq!(outbox.channels[0].name, "#renamed");
        assert!(!outbox.describe(&ChannelId("discord-gone".into()), "x", 1));
    }

    #[test]
    fn a_key_does_not_show() {
        assert!(!format!("{:?}", channel("daily")).contains("hush"));
    }
}
