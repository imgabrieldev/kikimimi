use std::sync::Arc;

use crate::adapters::driven::recording_store::memory::MemoryRecordingStore;
use crate::domain::feed::TrackMedia;
use crate::domain::recording::{Recording, RecordingId, Track};
use crate::ports::driven::media_finisher::MediaFinisher;
use crate::ports::driven::recording_store::RecordingStore;
use crate::ports::driven::StorageError;

/// Works on recordings that are in memory. The sound it makes of two sides has the bytes of one and then of the other, and
/// nobody can play it.
pub struct MemoryFinisher(pub Arc<MemoryRecordingStore>);

impl MediaFinisher for MemoryFinisher {
    fn finish(&self, _id: &RecordingId, _track: &Track) -> Result<(), StorageError> {
        Ok(())
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        let of_a_side = recording.tracks.iter().filter(|track| track.side().is_some());
        let sides: Vec<u8> = of_a_side.flat_map(|side| self.0.media(&recording.id, &side.file_name())).collect();
        let sound = Track {
            name: "sound".into(),
            media: TrackMedia::Sound,
            mime: "audio/mp4".into(),
            offset: 0,
            width: 0,
            height: 0,
            bytes: sides.len() as u64,
            end: recording.duration,
        };
        // There may be one that was never noted.
        self.0.drop_track(&recording.id, &sound)?;
        self.0.append_piece(&recording.id, &sound, recording.started_at + recording.duration, &sides)?;
        Ok(sound)
    }
}
