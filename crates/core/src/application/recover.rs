//! What a crash or a closed app left open is mended and finished when the app opens again.

use super::finish::finish;
use crate::domain::recording::{RecordingId, RecordingState};
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// Finishes every recording left open and gives their names. One whose own note cannot be read is passed over.
pub fn recover_interrupted(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    own_name: &str,
) -> Result<Vec<RecordingId>, StorageError> {
    let mut recovered = Vec::new();
    for id in store.ids()? {
        let Ok(mut recording) = store.load(&id) else { continue };
        if recording.state != RecordingState::Open {
            continue;
        }
        // The last events say more than the folder's note, which was last saved when a track began.
        let last_event = store.events(&id)?.last().map_or(0, |event| event.t() - recording.started_at);
        for track in &mut recording.tracks {
            match store.mend(&id, track) {
                Ok(bytes) => track.bytes = bytes,
                Err(StorageError::Missing) => track.bytes = 0,
                Err(error) => return Err(error),
            }
        }
        recording.tracks.retain(|track| track.bytes > 0);
        recording.duration = recording.duration.max(last_event);
        recording.note_problem("The app closed while this was being recorded.");
        finish(store, catalog, &mut recording, own_name)?;
        recovered.push(id);
    }
    Ok(recovered)
}

/// Makes the index again from the recordings.
pub fn rebuild_catalog(store: &dyn RecordingStore, catalog: &dyn Catalog) -> Result<(), StorageError> {
    catalog.clear()?;
    for id in store.ids()? {
        let Ok(recording) = store.load(&id) else { continue };
        if recording.state == RecordingState::Finished {
            catalog.index(&recording, &store.transcript(&id).unwrap_or_default())?;
        }
    }
    Ok(())
}
