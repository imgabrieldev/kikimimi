use super::{Content, StorageError};
use crate::domain::feed::FeedEvent;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::transcript::Transcript;
use crate::domain::EpochMs;

/// The recordings themselves: media, what the page told, and the transcript made from it.
///
/// What is appended is safe once the call returns: closing the app or a crash loses nothing before it.
pub trait RecordingStore: Send + Sync {
    /// Makes room for a new recording. Fails when there is one by that name.
    fn create(&self, recording: &Recording) -> Result<(), StorageError>;
    /// Replaces what is known about a recording, all of it or nothing.
    fn save(&self, recording: &Recording) -> Result<(), StorageError>;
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
    fn save_transcript(&self, id: &RecordingId, transcript: &Transcript, markdown: &str) -> Result<(), StorageError>;
    fn transcript(&self, id: &RecordingId) -> Result<Transcript, StorageError>;
    /// Keeps the whole call as one video, in place of the one there was. A file on the disk is moved, and not copied.
    fn save_video(&self, id: &RecordingId, video: Content) -> Result<(), StorageError>;
    /// `Missing` when none was made.
    fn video(&self, id: &RecordingId) -> Result<Content, StorageError>;
    fn delete(&self, id: &RecordingId) -> Result<(), StorageError>;
}
