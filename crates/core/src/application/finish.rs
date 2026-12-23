//! A recording that is over becomes one the library shows. Shared by the call that ends and by the one a
//! crash cut, so both give the same transcript.

use crate::domain::export::markdown;
use crate::domain::feed::FeedEvent;
use crate::domain::recording::{Recording, RecordingState};
use crate::domain::transcript::Transcript;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

pub(super) fn finish(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    recording: &mut Recording,
    own_name: &str,
) -> Result<(), StorageError> {
    let events = store.events(&recording.id)?;
    let captions = events.iter().filter_map(|event| match event {
        FeedEvent::Captions(change) => Some(change),
        _ => None,
    });
    let transcript = Transcript::from_changes(captions, recording.started_at, own_name);
    recording.state = RecordingState::Finished;
    store.save_transcript(&recording.id, &transcript, &markdown(recording, &transcript))?;
    store.save(recording)?;
    catalog.index(recording, &transcript)
}
