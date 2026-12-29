//! Reading what was recorded.

use std::path::PathBuf;

use serde::Serialize;

use super::{show_again, transcript_of};
use crate::domain::export::told;
use crate::domain::faces::{faces, Face};
use crate::domain::language::Language;
use crate::domain::meeting::MeetingCode;
use crate::domain::message::{file_name, who_recorded};
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::domain::series::{self, Occurrence, Series};
use crate::domain::settings::Scribe;
use crate::domain::speech::written_by;
use crate::domain::transcript::Transcript;
use crate::domain::voice::heard_by_all;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::downloads::Downloads;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opened {
    pub recording: Recording,
    pub transcript: Transcript,
}

pub fn open(store: &dyn RecordingStore, id: &RecordingId) -> Result<Opened, StorageError> {
    Ok(Opened { recording: store.load(id)?, transcript: transcript_of(store, id)? })
}

/// Everybody who was in it and when each of them spoke, and who wrote it down.
pub fn who(
    store: &dyn RecordingStore,
    opened: &Opened,
    own_name: &str,
) -> Result<(Vec<Face>, Option<Scribe>), StorageError> {
    let Opened { recording, transcript } = opened;
    let events = store.events(&recording.id)?;
    Ok((faces(recording, &events, transcript, own_name), written_by(&events, transcript)))
}

/// The transcript, to paste somewhere else. Like all that leaves the computer it has only what the others heard.
pub fn copied(
    store: &dyn RecordingStore,
    clock: &dyn Clock,
    id: &RecordingId,
    own_name: &str,
    language: Language,
) -> Result<String, StorageError> {
    let Opened { recording, transcript } = open(store, id)?;
    let heard = heard_by_all(&recording, &store.events(id)?, transcript).told_by(who_recorded(own_name, language));
    Ok(told(&recording, &heard, clock.local_offset(recording.started_at), language))
}

/// Puts a copy of the recording's video where the user looks for files, and says where.
pub fn download(
    store: &dyn RecordingStore,
    downloads: &dyn Downloads,
    clock: &dyn Clock,
    id: &RecordingId,
) -> Result<PathBuf, StorageError> {
    let (recording, video) = (store.load(id)?, store.video(id)?);
    let name = file_name(&recording, clock.local_offset(recording.started_at));
    downloads.put(&format!("{name}.mp4"), &video)
}

/// The meetings that repeat, and the ones the user chose. The latest first. Huddles are not among them: nothing tells the
/// one of every morning from a private one, and what goes to a channel by itself has to be the right one.
pub fn repeated(catalog: &dyn Catalog, clock: &dyn Clock, chose: &[MeetingCode]) -> Result<Vec<Series>, StorageError> {
    let held = catalog.list()?.into_iter().filter_map(|summary| {
        Some(Occurrence {
            code: MeetingCode::parse(&summary.code)?,
            title: summary.title,
            at: summary.started_at,
            local: summary.started_at + clock.local_offset(summary.started_at),
        })
    });
    Ok(series::find(held.collect(), chose))
}

/// Takes the recording away for good. The copy in the backup is the user's to delete.
pub fn delete(store: &dyn RecordingStore, catalog: &dyn Catalog, id: &RecordingId) -> Result<(), StorageError> {
    match store.load(id) {
        Ok(recording) if recording.state == RecordingState::Open => {
            return Err(StorageError::Broken("it is still being recorded".into()));
        }
        // The one before may have broken off, and what cannot be read any more goes too.
        Ok(_) | Err(StorageError::Missing) => {}
        Err(why) => return Err(why),
    }
    // The index goes last: if the folder stays, the recording is still listed and can be deleted again.
    match store.delete(id) {
        Ok(()) | Err(StorageError::Missing) => catalog.remove(id),
        Err(why) => Err(why),
    }
}

pub fn rename(
    store: &dyn RecordingStore,
    catalog: &dyn Catalog,
    id: &RecordingId,
    title: &str,
) -> Result<(), StorageError> {
    if store.load(id)?.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    store.change(id, &|recording| recording.title = title.trim().to_string())?;
    show_again(store, catalog, id)
}
