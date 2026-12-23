pub mod command;

use crate::domain::recording::{RecordingId, Track};
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::StorageError;

/// Leaves the files as they were recorded. They play, and take longer to open.
pub struct LeaveAsRecorded;

impl MediaFinisher for LeaveAsRecorded {
    fn finish(&self, _id: &RecordingId, _track: &Track) -> Result<(), StorageError> {
        Ok(())
    }
}
