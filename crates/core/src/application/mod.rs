//! What the app does. Each use case gets its ports; none makes an adapter, and only `finish` is called by others.

pub mod complete;
pub mod film;
pub mod finish;
pub mod huddles;
pub mod library;
pub mod live;
pub mod recover;
pub mod send;
pub mod write_down;

use crate::domain::export::kept;
use crate::domain::feed::FeedEvent;
use crate::domain::language::Language;
use crate::domain::recording::{Recording, RecordingId};
use crate::domain::transcript::Transcript;
use crate::domain::{call, huddle};
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// What was said in a recording, out of its log. `language` is that of the user, for whoever has no name.
pub fn said(recording: &Recording, events: &[FeedEvent], own_name: &str, language: Language) -> Transcript {
    let made = if recording.code.is_huddle() { huddle::transcript } else { call::transcript };
    made(recording, events, own_name, language)
}

/// A recording may have none.
fn transcript_of(store: &dyn RecordingStore, id: &RecordingId) -> Result<Transcript, StorageError> {
    match store.transcript(id) {
        Err(StorageError::Missing) => Ok(Transcript::default()),
        read => read,
    }
}

/// Makes again what is made out of a finished recording that has changed: the text in its folder, and what it is found by.
/// Somebody else can change it at the same time, or delete it, and whoever is the last to come by here has it right.
fn show_again(store: &dyn RecordingStore, catalog: &dyn Catalog, id: &RecordingId) -> Result<(), StorageError> {
    let read = || store.load(id).and_then(|recording| Ok((recording, transcript_of(store, id)?)));
    let mut now = read()?;
    loop {
        let (recording, transcript) = &now;
        store.save_text(id, &kept(recording, transcript))?;
        catalog.index(recording, transcript)?;
        let after = read();
        if after == Err(StorageError::Missing) {
            catalog.remove(id)?;
        }
        let after = after?;
        if after == now {
            return Ok(());
        }
        now = after;
    }
}
