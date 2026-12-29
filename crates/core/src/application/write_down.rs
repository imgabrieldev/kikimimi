//! What was said in a recording, written down after it by something that listens to its sound. Nobody else does that in a
//! huddle. In a call Meet does while it goes on, and what is written here takes the place of its captions.

use super::{said, show_again};
use crate::domain::feed::FeedEvent;
use crate::domain::huddle::{are_others_unheard, OTHERS_UNHEARD};
use crate::domain::language::Language;
use crate::domain::outbox::Trouble;
use crate::domain::recording::{Recording, RecordingId, RecordingState};
use crate::domain::speech::Engine;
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

/// How it is to be written down.
pub struct Wishes<'a> {
    /// What the transcriber is.
    pub by: Engine,
    /// The language that is spoken in it, as Meet writes it.
    pub spoken: &'a str,
    /// What the user goes by.
    pub own_name: &'a str,
    /// The one that the user reads, for whoever has no name.
    pub language: Language,
}

/// Notes that the user wants it once more, so that it is done even when the app is closed before that.
pub fn order(store: &dyn RecordingStore, id: &RecordingId) -> Result<(), StorageError> {
    if store.load(id)?.state == RecordingState::Open {
        return Err(StorageError::Broken("it is still being recorded".into()));
    }
    let once_more = |recording: &mut Recording| {
        recording.words_due = true;
        // A copy is made without them when they cannot be written down.
        recording.copy_due = true;
        recording.problems.retain(|problem| problem != NOT_WRITTEN);
    };
    store.change(id, &once_more).map(|_| ())
}

/// Leaves a call with the captions it has, when nothing listens to it.
pub fn leave(store: &dyn RecordingStore, id: &RecordingId) -> Result<(), StorageError> {
    store.change(id, &|recording| recording.words_due = false).map(|_| ())
}

/// Writes it down, unless that is done. `go_on` hears how much is done, in hundredths, and its `false` ends the work.
pub fn write_down(
    ports: &WritePorts,
    id: &RecordingId,
    wishes: &Wishes,
    go_on: &dyn Fn(u32) -> bool,
) -> Result<(), TranscriberError> {
    let recording = ports.store.load(id).map_err(unread)?;
    if !recording.words_due {
        return Ok(());
    }
    let is_huddle = recording.code.is_huddle();
    let speech = match ports.transcriber.words(&recording, wishes.spoken, go_on) {
        Ok(speech) => speech,
        // A full disk gets room, and what is missing is fetched. The rest would go wrong again each time.
        Err(TranscriberError::Failed(why @ Trouble::Other { .. })) => {
            let give_up = |recording: &mut Recording| {
                recording.words_due = false;
                // A call still has what Meet wrote down.
                if is_huddle {
                    recording.note_problem(NOT_WRITTEN);
                }
            };
            ports.store.change(id, &give_up).map_err(unread)?;
            return Err(TranscriberError::Failed(why));
        }
        Err(other) => return Err(other),
    };
    let heard = FeedEvent::Speech { t: ports.clock.now(), speech, by: wishes.by };
    ports.store.append_event(id, &heard).map_err(unread)?;
    let events = ports.store.events(id).map_err(unread)?;
    let transcript = said(&recording, &events, wishes.own_name, wishes.language);
    // Meet says itself when the user is muted, and nobody wonders why the others did not hear them then.
    let is_unseen = is_huddle && heard_by_all(&recording, &events, transcript.clone()) != transcript;
    let is_unheard = is_huddle && are_others_unheard(&recording, &events);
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
