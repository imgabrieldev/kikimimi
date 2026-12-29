//! What was said in a huddle, written down after it. Nobody does that while it goes on, as Meet does in a call.

use super::show_again;
use crate::domain::feed::FeedEvent;
use crate::domain::huddle::{are_others_unheard, transcript, OTHERS_UNHEARD};
use crate::domain::language::Language;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::domain::voice::heard_by_all;
use crate::ports::driven::catalog::Catalog;
use crate::ports::driven::clock::Clock;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::transcriber::{Transcriber, TranscriberError};
use crate::ports::driven::StorageError;

const USER_UNSEEN: &str = "Slack did not show the user as speaking in all they said.";
const NOT_WRITTEN: &str = "What was said could not be written down.";

pub struct WritePorts<'a> {
    pub store: &'a dyn RecordingStore,
    pub catalog: &'a dyn Catalog,
    pub clock: &'a dyn Clock,
    pub transcriber: &'a dyn Transcriber,
}

/// Notes that the user wants it once more, so that it is done even when the app is closed before that.
pub fn order(store: &dyn RecordingStore, id: &RecordingId) -> Result<(), StorageError> {
    let recording = store.load(id)?;
    if recording.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    if !recording.code.is_huddle() {
        return Err(StorageError::Broken("Meet has written it down already".into()));
    }
    let once_more = |recording: &mut Recording| {
        recording.words_due = true;
        // A copy is made without them when they cannot be written down.
        recording.copy_due = true;
        recording.problems.retain(|problem| problem != NOT_WRITTEN);
    };
    store.change(id, &once_more).map(|_| ())
}

/// Writes it down, unless that is done. `own_name` is what the user goes by. `go_on` hears how much is done, in hundredths,
/// and its `false` ends the work.
pub fn write_down(
    ports: &WritePorts,
    id: &RecordingId,
    own_name: &str,
    language: Language,
    go_on: &dyn Fn(u32) -> bool,
) -> Result<(), TranscriberError> {
    let recording = ports.store.load(id).map_err(unread)?;
    if !recording.words_due {
        return Ok(());
    }
    let speech = match ports.transcriber.words(&recording, go_on) {
        Ok(speech) => speech,
        // A full disk gets room, and what is missing is fetched. The rest would go wrong again each time.
        Err(TranscriberError::Failed(why @ Trouble::Other { .. })) => {
            let give_up = |recording: &mut Recording| {
                recording.words_due = false;
                recording.note_problem(NOT_WRITTEN);
            };
            ports.store.change(id, &give_up).map_err(unread)?;
            return Err(TranscriberError::Failed(why));
        }
        Err(other) => return Err(other),
    };
    ports.store.append_event(id, &FeedEvent::Speech { t: ports.clock.now(), speech }).map_err(unread)?;
    let events = ports.store.events(id).map_err(unread)?;
    let transcript = transcript(&recording, &events, own_name, language);
    let is_unseen = heard_by_all(&recording, &events, transcript.clone()) != transcript;
    let is_unheard = are_others_unheard(&recording, &events);
    let done = |recording: &mut Recording| {
        recording.words_due = false;
        if is_unseen {
            recording.note_problem(USER_UNSEEN);
        }
        // Its end notes the same when there was not even a sound.
        if is_unheard && !recording.problems.iter().any(|problem| problem == OTHERS_UNHEARD) {
            recording.note_problem(OTHERS_UNHEARD);
        }
    };
    ports.store.save_transcript(id, &transcript).map_err(unread)?;
    // As long as this finds no room it is still to be done.
    show_again(ports.store, ports.catalog, id).map_err(unread)?;
    ports.store.change(id, &done).map(|_| ()).map_err(unread)
}

fn unread(error: StorageError) -> TranscriberError {
    TranscriberError::Failed(error.into())
}
