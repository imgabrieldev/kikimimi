use super::{Content, StorageError};
use crate::domain::feed::FeedEvent;
use crate::domain::portrait::Portrait;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::transcript::Transcript;
use crate::domain::EpochMs;

/// The recordings themselves: media, what the page told, and the transcript made from it.
///
/// What is appended is safe once the call returns: closing the app or a crash loses nothing before it.
pub trait RecordingStore: Send + Sync {
    /// Makes room for a new recording. Fails when there is one by that name.
    fn create(&self, recording: &Recording) -> Result<(), StorageError>;
    /// Replaces what is known about a recording, all of it or nothing. That is for whoever makes it. A finished one is
    /// changed, since a name can come for it while its sound is put together.
    fn save(&self, recording: &Recording) -> Result<(), StorageError>;
    /// Changes what is known about a recording, with nobody else in between, and says what is known then. `act` asks
    /// nothing of the store.
    fn change(&self, id: &RecordingId, act: &dyn Fn(&mut Recording)) -> Result<Recording, StorageError>;
    fn load(&self, id: &RecordingId) -> Result<Recording, StorageError>;
    /// Every recording, oldest first.
    fn ids(&self) -> Result<Vec<RecordingId>, StorageError>;
    fn append_event(&self, id: &RecordingId, event: &FeedEvent) -> Result<(), StorageError>;
    /// The events as they were appended. A last one cut short by a crash is left out.
    fn events(&self, id: &RecordingId) -> Result<Vec<FeedEvent>, StorageError>;
    fn append_piece(&self, id: &RecordingId, track: &Track, at: EpochMs, bytes: &[u8]) -> Result<(), StorageError>;
    /// When the last piece of any track came.
    fn last_piece(&self, id: &RecordingId) -> Result<Option<EpochMs>, StorageError>;
    /// Cuts what a crash left half written off the end of a track, and says how long it is now.
    fn mend(&self, id: &RecordingId, track: &Track) -> Result<u64, StorageError>;
    /// Erases the file of a track. One that is gone already is no error.
    fn drop_track(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError>;
    /// Keeps somebody's picture in the file it names, in place of the one there was.
    fn save_portrait(&self, id: &RecordingId, portrait: &Portrait, picture: &[u8]) -> Result<(), StorageError>;
    /// `Missing` when there is no such file.
    fn portrait(&self, id: &RecordingId, portrait: &Portrait) -> Result<Content, StorageError>;
    fn save_transcript(&self, id: &RecordingId, transcript: &Transcript) -> Result<(), StorageError>;
    fn transcript(&self, id: &RecordingId) -> Result<Transcript, StorageError>;
    /// The transcript once more, for a person who looks into the folder. The app never reads it.
    fn save_text(&self, id: &RecordingId, markdown: &str) -> Result<(), StorageError>;
    /// Keeps the whole call as one video, in place of the one there was. A file on the disk is moved, and not copied.
    fn save_video(&self, id: &RecordingId, video: Content) -> Result<(), StorageError>;
    /// `Missing` when none was made.
    fn video(&self, id: &RecordingId) -> Result<Content, StorageError>;
    fn delete(&self, id: &RecordingId) -> Result<(), StorageError>;
}
