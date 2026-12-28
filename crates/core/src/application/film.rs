//! The whole call as one video: what a person watches again, keeps or gives to somebody. It is made once, out of the files
//! of the recording, and stays with them.

use super::transcript_of;
use crate::domain::language::Language;
use crate::domain::message::moment;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{RecordingId, RecordingState};
use crate::domain::video::{plan, Stretch};
use crate::domain::voice::own_voice;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::video_maker::{VideoError, VideoMaker, VideoOrder};
use crate::ports::driven::StorageError;

pub struct FilmPorts<'a> {
    pub store: &'a dyn RecordingStore,
    pub clock: &'a dyn Clock,
    pub maker: &'a dyn VideoMaker,
}

/// Notes that the user wants the video of a recording, so that it is made even when the app is closed before that.
pub fn order(store: &dyn RecordingStore, id: &RecordingId) -> Result<(), StorageError> {
    let mut recording = store.load(id)?;
    if recording.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    recording.video_due = true;
    store.save(&recording)
}

/// Makes it, unless it is there. `own_name` is what the user's own picture is called. `go_on` hears how much is done, in
/// hundredths, and its `false` ends the work.
pub fn film(
    ports: &FilmPorts,
    id: &RecordingId,
    own_name: &str,
    language: Language,
    go_on: &dyn Fn(u32) -> bool,
) -> Result<(), VideoError> {
    let made = if ports.store.video(id).is_ok() { Ok(()) } else { make(ports, id, own_name, language, go_on) };
    // A full disk gets room, and a tool that is missing is installed. The rest would go wrong again each time.
    if matches!(made, Ok(()) | Err(VideoError::Failed(Trouble::Other { .. }))) {
        // Read again, since it took minutes: the user may have given the meeting another name.
        let mut recording = ports.store.load(id).map_err(unread)?;
        recording.video_due = false;
        ports.store.save(&recording).map_err(unread)?;
    }
    made
}

fn make(
    ports: &FilmPorts,
    id: &RecordingId,
    own_name: &str,
    language: Language,
    go_on: &dyn Fn(u32) -> bool,
) -> Result<(), VideoError> {
    let recording = ports.store.load(id).map_err(unread)?;
    let transcript = transcript_of(ports.store, id).map_err(unread)?;
    let events = ports.store.events(id).map_err(unread)?;
    let own_voice = own_voice(&recording, &events, &transcript);
    // In one file, whatever its size, and as good as it gets.
    let plan = plan(Stretch { from: 0, to: recording.duration }, u64::MAX);
    // Not the meeting's name: the user can give it another when the video is there already.
    let when = moment(&recording, ports.clock.local_offset(recording.started_at), language);
    let order = VideoOrder { recording: &recording, own_name, when: &when, own_voice: &own_voice, plan: &plan };
    ports.maker.make(&order, go_on)?.into_iter().try_for_each(|video| ports.store.save_video(id, video)).map_err(unread)
}

fn unread(error: StorageError) -> VideoError {
    VideoError::Failed(error.into())
}
