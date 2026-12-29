//! The slow work after a recording: files a player opens at once, and the copy outside the computer.
//! Every step can be done again, so what an interruption left undone is found and finished later.

use super::show_again;
use crate::domain::feed::TrackMedia;
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::ports::driven::backup::Backup;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// How a recording says that its two sides could not be put together.
const APART: &str = "The two sides are not one sound yet";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupState {
    Done,
    /// No folder was chosen.
    Off,
    /// The folder is not there now.
    Waiting,
    /// Its sound is not there yet, and the copy waits for that.
    Later,
}

pub fn complete(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    finisher: &dyn MediaFinisher,
    backup: Option<&dyn Backup>,
    id: &RecordingId,
) -> Result<BackupState, StorageError> {
    let mut recording = store.load(id)?;
    if recording.state != RecordingState::Finished {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    if recording.tracks.iter().any(|track| track.side().is_some()) {
        recording = match join(store, finisher, recording) {
            Ok(joined) => joined,
            Err(error) => {
                note_apart(store, id, &error)?;
                return Ok(BackupState::Later);
            }
        };
        show_again(store, catalog, id)?;
    }
    if !recording.seekable {
        // The recorded file still plays, so a tool that failed is noted and not an end.
        let failed: Vec<_> = recording.tracks.iter().filter_map(|track| finisher.finish(id, track).err()).collect();
        recording = store.change(id, &|recording| {
            failed.iter().for_each(|error| recording.note_problem(&error.to_string()));
            recording.seekable = true;
        })?;
    }
    let Some(backup) = backup else { return Ok(BackupState::Off) };
    // The words of a huddle come after it, and maybe never. Its copy does not wait for them, and gets them once they are
    // there.
    let lacks_words = recording.words_due;
    let is_whole = |there: bool| there && (lacks_words || !recording.copy_due);
    let copied = backup.has(id).and_then(|there| if is_whole(there) { Ok(()) } else { backup.copy(id) });
    match copied {
        Ok(()) => {
            if recording.copy_due != lacks_words {
                // By now they may be there, or the user may want them once more.
                store.change(id, &|recording| recording.copy_due = lacks_words || recording.words_due)?;
            }
            Ok(BackupState::Done)
        }
        Err(StorageError::Missing) => Ok(BackupState::Waiting),
        Err(error) => Err(error),
    }
}

/// The two sides of a huddle become one sound. They go only when that is noted: whatever happens before, they are there to
/// begin again with.
fn join(
    store: &dyn RecordingStore,
    finisher: &dyn MediaFinisher,
    recording: Recording,
) -> Result<Recording, StorageError> {
    let id = &recording.id;
    if !recording.tracks.iter().any(|track| track.media == TrackMedia::Sound) {
        let sound = finisher.join(&recording)?;
        store.change(id, &|recording| {
            recording.tracks.insert(0, sound.clone());
            recording.seekable = true;
        })?;
    }
    for side in recording.tracks.iter().filter(|track| track.side().is_some()) {
        store.drop_track(id, side)?;
    }
    store.change(id, &|recording| {
        recording.tracks.retain(|track| track.side().is_none());
        recording.drop_problem(APART);
    })
}

/// It is tried again each time the app looks at what is left to do, and says once why there is no sound until then.
fn note_apart(store: &dyn RecordingStore, id: &RecordingId, error: &StorageError) -> Result<(), StorageError> {
    let say = |recording: &mut Recording| {
        recording.drop_problem(APART);
        recording.note_problem(&format!("{APART}: {error}."));
    };
    store.change(id, &say).map(|_| ())
}

/// The finished recordings, for the app to complete whatever is left of each.
pub fn finished(store: &dyn RecordingStore) -> Result<Vec<RecordingId>, StorageError> {
    let is_finished = |id: &RecordingId| store.load(id).is_ok_and(|r| r.state == RecordingState::Finished);
    Ok(store.ids()?.into_iter().filter(is_finished).collect())
}
