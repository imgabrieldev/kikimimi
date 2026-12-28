//! What a crash or a closed app left open is mended and finished when the app opens again.

use super::finish::finish;
use crate::domain::feed::FeedEvent;
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// Finishes every recording left open and gives their names. One that cannot be mended keeps neither the others nor the app
/// waiting: it is tried again when the app opens the next time.
pub fn recover_interrupted(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    own_name: &str,
) -> Result<Vec<RecordingId>, StorageError> {
    let mut recovered = Vec::new();
    for id in store.ids()? {
        let Ok(recording) = store.load(&id) else { continue };
        if recording.state != RecordingState::Open {
            continue;
        }
        if recording.code.is_huddle() {
            // It was being brought in, and is brought in again from where it was recorded.
            let _ = store.delete(&id);
        } else if mend(store, catalog, recording, own_name).is_ok() {
            recovered.push(id);
        }
    }
    Ok(recovered)
}

fn mend(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    mut recording: Recording,
    own_name: &str,
) -> Result<(), StorageError> {
    let id = recording.id.clone();
    // The folder's note was last saved when a track began. The last thing that came says how long the call was, and in one
    // without captions that is a piece of media.
    let last_event = store.events(&id)?.last().map(FeedEvent::t);
    let last = last_event.max(store.last_piece(&id)?).map_or(0, |at| at - recording.started_at);
    for track in &mut recording.tracks {
        match store.mend(&id, track) {
            Ok(bytes) => track.bytes = bytes,
            Err(StorageError::Missing) => track.bytes = 0,
            Err(error) => return Err(error),
        }
    }
    recording.tracks.retain(|track| track.bytes > 0);
    recording.duration = recording.duration.max(last);
    recording.note_problem("The app closed while this was being recorded.");
    finish(store, catalog, &mut recording, own_name)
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
