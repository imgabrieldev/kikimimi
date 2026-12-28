//! What the app does. Each use case gets its ports; none makes an adapter, and only `finish` is called by others.

pub mod complete;
pub mod film;
pub mod finish;
pub mod huddles;
pub mod library;
pub mod live;
pub mod recover;
pub mod send;

use crate::domain::recording::RecordingId;
use crate::domain::transcript::Transcript;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// A recording may have none.
fn transcript_of(store: &dyn RecordingStore, id: &RecordingId) -> Result<Transcript, StorageError> {
    match store.transcript(id) {
        Err(StorageError::Missing) => Ok(Transcript::default()),
        read => read,
    }
}
