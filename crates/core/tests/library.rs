//! What happens to a recording after it is in the library.

use std::sync::atomic::{AtomicUsize, Ordering};

use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::application::complete::{complete, finished, BackupState};
use recorder_core::application::library;
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::transcript::Transcript;
use recorder_core::ports::driven::catalog::Catalog;
use recorder_core::ports::driven::media_finisher::MediaFinisher;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::StorageError;

struct Finisher(AtomicUsize, bool);

impl MediaFinisher for Finisher {
    fn finish(&self, _: &RecordingId, _: &Track) -> Result<(), StorageError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        if self.1 {
            Ok(())
        } else {
            Err(StorageError::Broken("sound.mp4 was left as recorded".into()))
        }
    }
}

fn kept(state: RecordingState) -> (MemoryRecordingStore, Recording) {
    let store = MemoryRecordingStore::default();
    let mut recording =
        Recording::begin(MeetingCode::parse("aaa-aaaa-aaa").unwrap(), "Weekly".into(), 1_798_036_200_000);
    recording.state = state;
    recording.tracks.push(Track {
        name: "sound".into(),
        media: TrackMedia::Sound,
        mime: "audio/mp4".into(),
        offset: 0,
        width: 0,
        height: 0,
        bytes: 1,
        end: 1,
    });
    store.create(&recording).unwrap();
    (store, recording)
}

#[test]
fn a_recording_is_completed_once_and_the_backup_waits_for_its_folder() {
    let (store, recording) = kept(RecordingState::Finished);
    let (finisher, backup) = (Finisher(AtomicUsize::new(0), true), MemoryBackup::default());
    backup.set_away(true);
    assert_eq!(complete(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Waiting));
    backup.set_away(false);
    assert_eq!(complete(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Done));
    assert_eq!(complete(&store, &finisher, None, &recording.id), Ok(BackupState::Off));
    assert_eq!(finisher.0.load(Ordering::SeqCst), 1, "a file is rewritten once");
    assert!(store.load(&recording.id).unwrap().seekable);
}

#[test]
fn a_tool_that_fails_is_noted_and_the_recording_is_still_copied() {
    let (store, recording) = kept(RecordingState::Finished);
    let backup = MemoryBackup::default();
    let finisher = Finisher(AtomicUsize::new(0), false);
    assert_eq!(complete(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Done));
    assert_eq!(store.load(&recording.id).unwrap().problems, ["sound.mp4 was left as recorded"]);
}

#[test]
fn a_recording_under_way_is_not_touched() {
    let (store, recording) = kept(RecordingState::Open);
    let catalog = MemoryCatalog::default();
    assert!(finished(&store).unwrap().is_empty());
    assert!(complete(&store, &Finisher(AtomicUsize::new(0), true), None, &recording.id).is_err());
    assert!(library::delete(&store, &catalog, &recording.id).is_err());
    assert!(library::rename(&store, &catalog, &recording.id, "x").is_err());
    assert!(store.load(&recording.id).is_ok());
}

#[test]
fn renaming_and_deleting_reach_the_list() {
    let (store, recording) = kept(RecordingState::Finished);
    let catalog = MemoryCatalog::default();
    catalog.index(&recording, &Transcript::default()).unwrap();
    library::rename(&store, &catalog, &recording.id, " Planning ").unwrap();
    assert_eq!(catalog.list().unwrap()[0].title, "Planning");
    assert!(library::export_text(&store, &recording.id).unwrap().starts_with("# Planning"));
    library::delete(&store, &catalog, &recording.id).unwrap();
    assert!(catalog.list().unwrap().is_empty());
    assert_eq!(store.load(&recording.id), Err(StorageError::Missing));
}
