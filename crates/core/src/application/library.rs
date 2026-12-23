//! Reading what was recorded.

use serde::Serialize;

use crate::domain::export::markdown;
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::domain::transcript::Transcript;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opened {
    pub recording: Recording,
    pub transcript: Transcript,
}

pub fn open(store: &dyn RecordingStore, id: &RecordingId) -> Result<Opened, StorageError> {
    let recording = store.load(id)?;
    let transcript = store.transcript(id).or_else(|error| match error {
        StorageError::Missing => Ok(Transcript::default()),
        other => Err(other),
    })?;
    Ok(Opened { recording, transcript })
}

pub fn export_text(store: &dyn RecordingStore, id: &RecordingId) -> Result<String, StorageError> {
    let opened = open(store, id)?;
    Ok(markdown(&opened.recording, &opened.transcript))
}

/// Takes the recording away for good. The copy in the backup is the user's to delete.
pub fn delete(store: &dyn RecordingStore, catalog: &dyn Catalog, id: &RecordingId) -> Result<(), StorageError> {
    if store.load(id)?.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    // The index goes last: if the folder stays, the recording is still listed and can be deleted again.
    store.delete(id)?;
    catalog.remove(id)
}

pub fn rename(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    id: &RecordingId,
    title: &str,
) -> Result<(), StorageError> {
    let mut opened = open(store, id)?;
    if opened.recording.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    opened.recording.title = title.trim().to_string();
    store.save(&opened.recording)?;
    store.save_transcript(id, &opened.transcript, &markdown(&opened.recording, &opened.transcript))?;
    catalog.index(&opened.recording, &opened.transcript)
}
