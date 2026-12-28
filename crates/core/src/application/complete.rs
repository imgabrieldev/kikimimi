//! The slow work after a recording: files a player opens at once, and the copy outside the computer.
//! Every step can be done again, so what an interruption left undone is found and finished later.

use crate::domain::recording::{RecordingId, RecordingState};
use crate::ports::driven::backup::Backup;
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupState {
    Done,
    /// No folder was chosen.
    Off,
    /// The folder is not there now.
    Waiting,
}

pub fn complete(
    store: &dyn RecordingStore,
    finisher: &dyn MediaFinisher,
    backup: Option<&dyn Backup>,
    id: &RecordingId,
) -> Result<BackupState, StorageError> {
    let recording = store.load(id)?;
    if recording.state != RecordingState::Finished {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    if !recording.seekable {
        // The recorded file still plays, so a tool that failed is noted and not an end.
        let failed: Vec<_> = recording.tracks.iter().filter_map(|track| finisher.finish(id, track).err()).collect();
        // Read again: the user may have given it another name meanwhile.
        let mut recording = store.load(id)?;
        failed.iter().for_each(|error| recording.note_problem(&error.to_string()));
        recording.seekable = true;
        store.save(&recording)?;
    }
    let Some(backup) = backup else { return Ok(BackupState::Off) };
    let copied = backup.has(id).and_then(|there| if there { Ok(()) } else { backup.copy(id) });
    match copied {
        Ok(()) => Ok(BackupState::Done),
        Err(StorageError::Missing) => Ok(BackupState::Waiting),
        Err(error) => Err(error),
    }
}

/// The finished recordings, for the app to complete whatever is left of each.
pub fn finished(store: &dyn RecordingStore) -> Result<Vec<RecordingId>, StorageError> {
    let is_finished = |id: &RecordingId| store.load(id).is_ok_and(|r| r.state == RecordingState::Finished);
    Ok(store.ids()?.into_iter().filter(is_finished).collect())
}
