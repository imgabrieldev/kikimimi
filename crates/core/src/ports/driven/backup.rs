use super::StorageError;
use crate::domain::recording::RecordingId;

/// A copy of finished recordings somewhere that survives the computer.
pub trait Backup: Send + Sync {
    /// Copies a recording, or brings the copy that is there up to date. One that did not finish is never seen by `has`.
    fn copy(&self, id: &RecordingId) -> Result<(), StorageError>;
    fn has(&self, id: &RecordingId) -> Result<bool, StorageError>;
}
