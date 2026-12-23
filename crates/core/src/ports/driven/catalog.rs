use serde::Serialize;

use super::StorageError;
use crate::domain::recording::{Recording, RecordingId};
use crate::domain::transcript::{Line, Transcript};
use crate::domain::{EpochMs, OffsetMs};

/// A recording as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub id: RecordingId,
    pub title: String,
    pub code: String,
    pub started_at: EpochMs,
    pub duration: OffsetMs,
    pub bytes: u64,
    pub people: Vec<String>,
    pub first_words: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub id: RecordingId,
    pub line: Line,
}

/// The index of recordings and of what was said. It can always be made again from the recordings.
pub trait Catalog: Send + Sync {
    /// Adds a recording, or replaces what was indexed of it.
    fn index(&self, recording: &Recording, transcript: &Transcript) -> Result<(), StorageError>;
    fn remove(&self, id: &RecordingId) -> Result<(), StorageError>;
    fn clear(&self) -> Result<(), StorageError>;
    /// Newest first.
    fn list(&self) -> Result<Vec<Summary>, StorageError>;
    /// Lines whose words or speaker contain the text, without case or accents. Newest recording first,
    /// then in the order they were said.
    fn search(&self, text: &str) -> Result<Vec<Hit>, StorageError>;
}

/// What a list shows, worked out once for every implementation.
pub fn summarise(recording: &Recording, transcript: &Transcript) -> Summary {
    Summary {
        id: recording.id.clone(),
        title: recording.title.clone(),
        code: recording.code.as_str().to_string(),
        started_at: recording.started_at,
        duration: recording.duration,
        bytes: recording.bytes(),
        people: transcript.speakers(),
        first_words: transcript.lines.first().map(|l| l.text.clone()).unwrap_or_default(),
    }
}
