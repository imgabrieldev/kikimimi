//! A recording that is over becomes one the library shows. Shared by the call that ends and by the one a
//! crash cut, so both give the same transcript.

use super::live::Notice;
use super::show_again;
use crate::domain::export::kept;
use crate::domain::feed::FeedEvent;
use crate::domain::recording::{Recording, RecordingState};
use crate::domain::transcript::Transcript;
use crate::domain::EpochMs;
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
    let is_of_another = |name: &str| recording.is_of_another(name);
    let transcript = Transcript::from_changes(captions, recording.started_at, own_name, &is_of_another);
    // A window that was out of sight when it ended was so until then.
    recording.sees_window(recording.duration, true);
    recording.state = RecordingState::Finished;
    store.save_transcript(&recording.id, &transcript)?;
    store.save_text(&recording.id, &kept(recording, &transcript))?;
    store.save(recording)?;
    catalog.index(recording, &transcript)
}

/// How long until a disk that was full is tried again.
const TRY_AGAIN_MS: i64 = 20_000;

/// The recordings that are over and found no room for their last notes. All that was recorded is on the disk, but only a
/// finished one gets into the list.
#[derive(Default)]
pub(super) struct Unfinished {
    waiting: Vec<Recording>,
    tried: EpochMs,
}

impl Unfinished {
    /// Finishes one, or keeps it until there is room.
    pub(super) fn finish(
        &mut self,
        (store, catalog): (&dyn RecordingStore, &dyn Catalog),
        mut recording: Recording,
        own_name: &str,
        notices: &mut Vec<Notice>,
    ) {
        let Err(error) = finish(store, catalog, &mut recording, own_name) else {
            notices.push(Notice::Saved { id: recording.id });
            return;
        };
        let failed = Notice::Failed { id: Some(recording.id.clone()), what: error.to_string() };
        if notices.last() != Some(&failed) {
            notices.push(failed);
        }
        if error == StorageError::Full {
            self.waiting.push(recording);
        }
    }

    /// Tries those that are left, now and then.
    pub(super) fn again(
        &mut self,
        (store, catalog): (&dyn RecordingStore, &dyn Catalog),
        now: EpochMs,
        own_name: &str,
    ) -> Vec<Notice> {
        let mut notices = Vec::new();
        if self.waiting.is_empty() || (0..TRY_AGAIN_MS).contains(&(now - self.tried)) {
            return notices;
        }
        self.tried = now;
        let again = |recording: &mut Recording| match store.load(&recording.id) {
            // It lacks no more than its place in the list, and can have changed since: its words are written down by now.
            Ok(now) if now.state == RecordingState::Finished => show_again(store, catalog, &recording.id),
            _ => finish(store, catalog, recording, own_name),
        };
        self.waiting.retain_mut(|recording| match again(recording) {
            Ok(()) => {
                notices.push(Notice::Saved { id: recording.id.clone() });
                false
            }
            // Anything else is for the next time the app opens.
            Err(error) => error == StorageError::Full,
        });
        notices
    }
}
