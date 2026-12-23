use super::StorageError;
use crate::domain::recording::{RecordingId, Track};

/// Rewrites a finished track, without encoding it again, so that a player opens it at once.
pub trait MediaFinisher: Send + Sync {
    fn finish(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError>;
}
