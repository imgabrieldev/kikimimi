//! A huddle that another program recorded becomes a recording of this app, like the ones of calls.

use crate::domain::export::kept;
use crate::domain::feed::TrackMedia;
use crate::domain::huddle::HuddleKey;
use crate::domain::language::Language;
use crate::domain::recording::{Recording, RecordingId, RecordingState, Track};
use crate::domain::transcript::Transcript;
use crate::domain::OffsetMs;
use crate::ports::driven::catalog::{Catalog, Summary};
use crate::ports::driven::huddle_log::HuddleLog;
use crate::ports::driven::huddle_recorder::{HuddleRecorder, SoundError};
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

pub struct HuddlePorts<'a> {
    pub recorder: &'a dyn HuddleRecorder,
    pub log: &'a dyn HuddleLog,
    pub store: &'a dyn RecordingStore,
    pub catalog: &'a dyn Catalog,
}

/// The huddles that are over and were never brought in, the oldest first.
pub fn waiting(ports: &HuddlePorts) -> Result<Vec<HuddleKey>, StorageError> {
    let brought = ports.log.load()?;
    Ok(ports.recorder.finished()?.into_iter().filter(|key| !brought.contains(key)).collect())
}

/// Brings one in, and notes that it was. It is asked again and again whether to `go_on`.
pub fn bring_in(
    ports: &HuddlePorts,
    key: &HuddleKey,
    own_name: &str,
    language: Language,
    go_on: &dyn Fn() -> bool,
) -> Result<RecordingId, SoundError> {
    let huddle = ports.recorder.read(key)?;
    let (mut recording, transcript) = huddle.recorded(own_name, language);
    let id = recording.id.clone();
    if ports.catalog.list()?.iter().any(|other| is_a_call_during(other, &recording)) {
        recording.note_problem("Another call was recorded at the same time, and can be in this sound.");
    }
    // It can be here already, when the app was closed before that was noted.
    if !ports.store.load(&id).is_ok_and(|there| there.state == RecordingState::Finished) {
        // The long part comes before anything is written: an app that is closed meanwhile leaves nothing half done.
        let sound = ports.recorder.sound(key, go_on)?;
        if let Err(error) = keep(ports, recording, &transcript, &sound, huddle.length) {
            let _ = ports.store.delete(&id);
            return Err(error.into());
        }
    }
    let mut brought = ports.log.load()?;
    brought.insert(key.clone());
    ports.log.save(&brought)?;
    Ok(id)
}

/// Whoever records huddles hears all that the computer plays, and that call too.
fn is_a_call_during(other: &Summary, huddle: &Recording) -> bool {
    other.code != huddle.code.as_str()
        && other.started_at < huddle.started_at + huddle.duration
        && huddle.started_at < other.started_at + other.duration
}

fn keep(
    ports: &HuddlePorts,
    mut recording: Recording,
    transcript: &Transcript,
    sound: &[u8],
    length: OffsetMs,
) -> Result<(), StorageError> {
    let HuddlePorts { store, catalog, .. } = ports;
    let track = Track {
        name: "sound".into(),
        media: TrackMedia::Sound,
        mime: "audio/mp4".into(),
        offset: 0,
        width: 0,
        height: 0,
        bytes: sound.len() as u64,
        end: length,
    };
    store.create(&recording)?;
    store.append_piece(&recording.id, &track, recording.started_at + length, sound)?;
    recording.tracks.push(track);
    (recording.state, recording.seekable) = (RecordingState::Finished, true);
    store.save_transcript(&recording.id, transcript, &kept(&recording, transcript))?;
    store.save(&recording)?;
    catalog.index(&recording, transcript)
}
