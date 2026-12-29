use super::StorageError;
use crate::domain::recording::{Recording, RecordingId, Track};

/// Makes the files of a recording that is over into ones that a player opens at once.
pub trait MediaFinisher: Send + Sync {
    /// Rewrites a track without encoding it again.
    fn finish(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError>;
    /// Makes one sound of the two sides of a huddle, like the one of a call: everybody else on the left, the user on the
    /// right. It is as long as the recording, and both sides stay where they are.
    fn join(&self, recording: &Recording) -> Result<Track, StorageError>;
}
