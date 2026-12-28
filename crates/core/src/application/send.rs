//! A recording on its way to a channel: its video, made for the size the channel takes, and a message for each file of it.

use super::transcript_of;
use crate::domain::export::markdown;
use crate::domain::language::Language;
use crate::domain::message::{details, file_name, headline, moment, which, who_recorded, Part};
use crate::domain::outbox::{Channel, Progress, Trouble};
use crate::domain::recording::{Recording, RecordingId};
use crate::domain::transcript::Transcript;
use crate::domain::video::{plan, Stretch};
use crate::domain::voice::{heard_by_all, own_voice};
use crate::ports::driven::clock::Clock;
use crate::ports::driven::messenger::{Attachment, Messenger, MessengerError, Post};
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::video_maker::{VideoError, VideoMaker, VideoOrder};
use crate::ports::driven::{Content, StorageError};

/// A channel that takes less than this in a file is one no video fits.
const LEAST_LIMIT: u64 = 2 * 1024 * 1024;

pub struct SendPorts<'a> {
    pub store: &'a dyn RecordingStore,
    pub clock: &'a dyn Clock,
    pub maker: &'a dyn VideoMaker,
    pub messenger: &'a dyn Messenger,
}

pub struct Errand<'a> {
    pub id: &'a RecordingId,
    pub channel: &'a Channel,
    pub transcript: bool,
    /// What the user's own picture is called.
    pub own_name: &'a str,
    /// What the message is written in.
    pub language: Language,
    /// What an earlier try left in the channel.
    pub progress: Progress,
}

/// How a sending goes. Shares are in hundredths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    Making(u32),
    Posting(u32),
    /// There is more of it in the channel, or its files have to be made for another size.
    Moved(Progress),
}

/// Hears the news. Its `false` ends the sending.
pub type Tell<'a> = &'a (dyn Fn(News) -> bool + Sync);

/// Sends what is not in the channel yet.
pub fn send(ports: &SendPorts, errand: &Errand, tell: Tell) -> Result<(), MessengerError> {
    let recording = ports.store.load(errand.id).map_err(unread)?;
    let transcript = transcript_of(ports.store, errand.id).map_err(unread)?;
    let events = ports.store.events(errand.id).map_err(unread)?;
    let own_voice = own_voice(&recording, &events, &transcript);
    let transcript = heard_by_all(&recording, transcript).told_by(who_recorded(errand.own_name, errand.language));
    let offset = ports.clock.local_offset(recording.started_at);
    let when = moment(&recording, offset, errand.language);
    let mut progress = errand.progress;
    // The user may have said meanwhile that the channel takes less.
    progress.limit = match progress.limit {
        0 => errand.channel.limit,
        before => before.min(errand.channel.limit),
    };
    while progress.posted == 0 || progress.until < recording.duration {
        let rest = Stretch { from: progress.until, to: recording.duration };
        let mut plan = plan(rest, progress.limit);
        let ready = ready(ports.store, errand.id, progress);
        if ready.is_some() {
            plan.parts = vec![rest];
        }
        progress.parts = progress.posted + plan.parts.len() as u32;
        if !tell(News::Moved(progress)) {
            return Err(MessengerError::Stopped);
        }
        let files = match ready {
            Some(video) => vec![video],
            None => {
                let order = VideoOrder {
                    recording: &recording,
                    own_name: errand.own_name,
                    when: &when,
                    own_voice: &own_voice,
                    plan: &plan,
                };
                ports.maker.make(&order, &|share| tell(News::Making(share))).map_err(|error| match error {
                    VideoError::Failed(why) => why.into(),
                    VideoError::Stopped => MessengerError::Stopped,
                })?
            }
        };
        for (stretch, video) in plan.parts.iter().zip(files) {
            let size = video.length().map_err(|e| MessengerError::from(Trouble::Other { said: e.to_string() }))?;
            let part = Part { number: progress.posted + 1, of: progress.parts, stretch: *stretch };
            let with_transcript = errand.transcript && !progress.transcript && !transcript.lines.is_empty();
            let with = with_transcript.then_some(&transcript);
            let details = details(&recording, &transcript, offset, part, errand.language);
            let files = files_of(&recording, offset, part, errand.language, video, with);
            let post = Post { headline: headline(&recording).into(), details, files };
            let going = |sent: u64| tell(News::Posting((sent * 100 / size.max(1)).min(100) as u32));
            match ports.messenger.post(errand.channel, &post, &going) {
                Ok(()) => {
                    (progress.posted, progress.until) = (progress.posted + 1, stretch.to);
                    progress.transcript |= with_transcript;
                }
                Err(MessengerError::Failed { why: Trouble::TooBig, .. }) if smaller(progress.limit, size) > 0 => {
                    progress.limit = smaller(progress.limit, size);
                    break;
                }
                Err(error) => return Err(error),
            }
            // What is there is noted even when nobody wants the rest.
            if !tell(News::Moved(progress)) && progress.until < recording.duration {
                return Err(MessengerError::Stopped);
            }
        }
    }
    Ok(())
}

/// The recording's own video, when the channel takes it as it is: nothing better can be made, and it is there already.
fn ready(store: &dyn RecordingStore, id: &RecordingId, progress: Progress) -> Option<Content> {
    let video = store.video(id).ok().filter(|_| progress.posted == 0)?;
    video.length().is_ok_and(|length| length <= progress.limit).then_some(video)
}

/// The size to try after a file was refused for its own. Zero when there is none left to try.
fn smaller(limit: u64, refused: u64) -> u64 {
    let next = (limit / 2).min(refused / 4 * 3);
    if next < LEAST_LIMIT {
        0
    } else {
        next
    }
}

fn files_of(
    recording: &Recording,
    local_offset: i64,
    part: Part,
    language: Language,
    video: Content,
    transcript: Option<&Transcript>,
) -> Vec<Attachment> {
    let name = file_name(recording, local_offset);
    // The one on the disk begins with the recording's own name, which has the meeting's code in it.
    let words = |transcript: &Transcript| {
        let whole = Part { number: 1, of: 1, ..part };
        markdown(headline(recording), &details(recording, transcript, local_offset, whole, language), transcript)
    };
    let video = Attachment { name: format!("{name}{}.mp4", which(part, language)), kind: "video/mp4", content: video };
    let text = transcript.map(|transcript| Attachment {
        name: format!("{name}.md"),
        kind: "text/markdown",
        content: Content::Here(words(transcript).into_bytes()),
    });
    std::iter::once(video).chain(text).collect()
}

fn unread(error: StorageError) -> MessengerError {
    Trouble::from(error).into()
}
