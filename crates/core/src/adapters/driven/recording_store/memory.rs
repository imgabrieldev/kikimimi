use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::domain::feed::FeedEvent;
use crate::domain::fragments::whole_length;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::domain::transcript::Transcript;
use crate::domain::EpochMs;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::{Content, StorageError};

struct Kept {
    recording: Recording,
    events: Vec<FeedEvent>,
    media: BTreeMap<String, Vec<u8>>,
    last_piece: Option<EpochMs>,
    transcript: Option<Transcript>,
    video: Option<Content>,
}

impl Kept {
    fn new(recording: Recording) -> Self {
        Self { recording, events: Vec::new(), media: BTreeMap::new(), last_piece: None, transcript: None, video: None }
    }
}

pub struct MemoryRecordingStore {
    kept: Mutex<BTreeMap<RecordingId, Kept>>,
    room: Mutex<u64>,
}

impl Default for MemoryRecordingStore {
    fn default() -> Self {
        Self::with_room_for(u64::MAX)
    }
}

impl MemoryRecordingStore {
    /// A disk with this many bytes free for media.
    pub fn with_room_for(bytes: u64) -> Self {
        Self { kept: Mutex::default(), room: Mutex::new(bytes) }
    }

    pub fn media(&self, id: &RecordingId, file: &str) -> Vec<u8> {
        self.with(id, |kept| kept.media.get(file).cloned().unwrap_or_default()).unwrap_or_default()
    }

    /// As a person can do in the folder.
    pub fn throw_away_video(&self, id: &RecordingId) {
        let _ = self.with(id, |kept| kept.video = None);
    }

    fn with<T>(&self, id: &RecordingId, act: impl FnOnce(&mut Kept) -> T) -> Result<T, StorageError> {
        self.kept.lock().expect("the store's lock").get_mut(id).map(act).ok_or(StorageError::Missing)
    }
}

impl RecordingStore for MemoryRecordingStore {
    fn create(&self, recording: &Recording) -> Result<(), StorageError> {
        let mut kept = self.kept.lock().expect("the store's lock");
        if kept.contains_key(&recording.id) {
            return Err(StorageError::AlreadyExists);
        }
        kept.insert(recording.id.clone(), Kept::new(recording.clone()));
        Ok(())
    }

    fn save(&self, recording: &Recording) -> Result<(), StorageError> {
        self.with(&recording.id, |kept| kept.recording = recording.clone())
    }

    fn load(&self, id: &RecordingId) -> Result<Recording, StorageError> {
        self.with(id, |kept| kept.recording.clone())
    }

    fn ids(&self) -> Result<Vec<RecordingId>, StorageError> {
        Ok(self.kept.lock().expect("the store's lock").keys().cloned().collect())
    }

    fn append_event(&self, id: &RecordingId, event: &FeedEvent) -> Result<(), StorageError> {
        self.with(id, |kept| kept.events.push(event.clone()))
    }

    fn events(&self, id: &RecordingId) -> Result<Vec<FeedEvent>, StorageError> {
        self.with(id, |kept| kept.events.clone())
    }

    fn append_piece(&self, id: &RecordingId, track: &Track, at: EpochMs, bytes: &[u8]) -> Result<(), StorageError> {
        let mut room = self.room.lock().expect("the store's lock");
        *room = room.checked_sub(bytes.len() as u64).ok_or(StorageError::Full)?;
        self.with(id, |kept| {
            kept.last_piece = Some(at);
            kept.media.entry(track.file_name()).or_default().extend_from_slice(bytes);
        })
    }

    fn last_piece(&self, id: &RecordingId) -> Result<Option<EpochMs>, StorageError> {
        self.with(id, |kept| kept.last_piece)
    }

    fn mend(&self, id: &RecordingId, track: &Track) -> Result<u64, StorageError> {
        self.with(id, |kept| {
            let media = kept.media.get_mut(&track.file_name()).ok_or(StorageError::Missing)?;
            if track.extension() == "mp4" {
                let whole =
                    whole_length(media.len() as u64, |at| media[at as usize..].iter().take(16).copied().collect());
                media.truncate(whole as usize);
            }
            Ok(media.len() as u64)
        })?
    }

    fn save_transcript(&self, id: &RecordingId, transcript: &Transcript, _markdown: &str) -> Result<(), StorageError> {
        self.with(id, |kept| kept.transcript = Some(transcript.clone()))
    }

    fn transcript(&self, id: &RecordingId) -> Result<Transcript, StorageError> {
        self.with(id, |kept| kept.transcript.clone())?.ok_or(StorageError::Missing)
    }

    fn save_video(&self, id: &RecordingId, video: Content) -> Result<(), StorageError> {
        self.with(id, |kept| kept.video = Some(video))
    }

    fn video(&self, id: &RecordingId) -> Result<Content, StorageError> {
        self.with(id, |kept| kept.video.clone())?.ok_or(StorageError::Missing)
    }

    fn delete(&self, id: &RecordingId) -> Result<(), StorageError> {
        self.kept.lock().expect("the store's lock").remove(id).map(|_| ()).ok_or(StorageError::Missing)
    }
}
