use std::io::Read;

use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::domain::recording::RecordingState;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::{Content, StorageError};

use super::{captions, recording, said, track, START};

fn boxed(kind: &[u8; 4], body: usize) -> Vec<u8> {
    let mut out = ((body + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.resize(body + 8, 7);
    out
}

fn contract(store: &dyn RecordingStore) {
    let (first, second) = (recording("aaa-aaaa-aaa", 0), recording("bbb-bbbb-bbb", 5));
    assert_eq!(store.load(&first.id), Err(StorageError::Missing));
    store.create(&second).unwrap();
    store.create(&first).unwrap();
    assert_eq!(store.create(&first), Err(StorageError::AlreadyExists));
    assert_eq!(store.ids().unwrap(), [first.id.clone(), second.id.clone()], "oldest first");

    let mut changed = first.clone();
    changed.state = RecordingState::Finished;
    changed.title = "Another".into();
    store.save(&changed).unwrap();
    assert_eq!(store.load(&first.id).unwrap(), changed);
    assert_eq!(store.load(&second.id).unwrap(), second);

    assert_eq!(store.events(&first.id).unwrap(), []);
    store.append_event(&first.id, &captions(START)).unwrap();
    store.append_event(&first.id, &captions(START + 1)).unwrap();
    assert_eq!(store.events(&first.id).unwrap(), [captions(START), captions(START + 1)]);
    assert_eq!(store.events(&second.id).unwrap(), []);

    let sound = track("sound");
    assert_eq!(store.last_piece(&first.id).unwrap(), None);
    assert_eq!(store.mend(&first.id, &sound), Err(StorageError::Missing));
    let whole = [boxed(b"moov", 20), boxed(b"moof", 10), boxed(b"mdat", 50)].concat();
    store.append_piece(&first.id, &sound, START, &whole[..40]).unwrap();
    store.append_piece(&first.id, &sound, START + 1000, &whole[40..]).unwrap();
    assert_eq!(store.mend(&first.id, &sound).unwrap(), whole.len() as u64);
    store.append_piece(&first.id, &sound, START + 2000, &whole[28..60]).unwrap();
    assert_eq!(store.mend(&first.id, &sound).unwrap(), whole.len() as u64, "the torn end is cut");
    let next = [boxed(b"moof", 10), boxed(b"mdat", 5)].concat();
    store.append_piece(&first.id, &sound, START + 3000, &next).unwrap();
    assert_eq!(store.mend(&first.id, &sound).unwrap(), (whole.len() + next.len()) as u64, "it left the file");
    store.append_piece(&first.id, &track("camera-00"), START + 3500, b"x").unwrap();
    assert_eq!(store.last_piece(&first.id).unwrap(), Some(START + 3500), "of any track");
    assert_eq!(store.last_piece(&second.id).unwrap(), None);

    assert_eq!(store.transcript(&first.id), Err(StorageError::Missing));
    let transcript = said(&[(0, "Ana", "Oi")]);
    store.save_transcript(&first.id, &transcript, "# Oi").unwrap();
    assert_eq!(store.transcript(&first.id).unwrap(), transcript);

    let bytes = |content: Content| {
        let mut bytes = Vec::new();
        content.read().unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    };
    assert_eq!(store.video(&first.id), Err(StorageError::Missing));
    for video in [b"one", b"two"] {
        store.save_video(&first.id, Content::Here(video.to_vec())).unwrap();
        assert_eq!(bytes(store.video(&first.id).unwrap()), video, "the last one stays");
    }

    store.delete(&first.id).unwrap();
    assert_eq!(store.load(&first.id), Err(StorageError::Missing));
    assert_eq!(store.video(&first.id), Err(StorageError::Missing));
    assert!(store.save_video(&first.id, Content::Here(b"late".to_vec())).is_err(), "nothing comes back");
    assert_eq!(store.delete(&first.id), Err(StorageError::Missing));
    assert_eq!(store.ids().unwrap(), [second.id]);
}

#[test]
fn memory() {
    contract(&MemoryRecordingStore::default());
}

#[test]
fn folder() {
    let dir = tempfile::tempdir().unwrap();
    contract(&FolderRecordingStore::open(dir.path()).unwrap());
}

#[test]
fn a_folder_that_a_crash_left_without_its_note_is_not_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    std::fs::create_dir(dir.path().join(one.id.as_str())).unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    assert_eq!(store.ids().unwrap(), []);
    store.create(&one).unwrap();
    assert_eq!(store.load(&one.id).unwrap(), one);
}

#[test]
fn a_video_that_was_made_on_the_disk_is_moved_and_not_copied() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path().join("recordings")).unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    let made = dir.path().join("made.mp4");
    std::fs::write(&made, b"video").unwrap();
    store.save_video(&one.id, Content::OnDisk(made.clone())).unwrap();
    assert!(!made.exists());
    let kept = store.folder(&one.id).join("video.mp4");
    assert_eq!(store.video(&one.id).unwrap(), Content::OnDisk(kept.clone()));
    assert_eq!(std::fs::read(kept).unwrap(), b"video");
}

#[test]
fn a_folder_is_read_again_after_a_crash_in_the_middle_of_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    store.create(&one).unwrap();
    store.append_event(&one.id, &captions(START)).unwrap();
    store.append_piece(&one.id, &track("sound"), START + 1000, b"x").unwrap();
    for (name, half) in [("events.jsonl", "{\"kind\":\"capt"), ("pieces.jsonl", "{\"track\":\"sound\",\"at\":17")] {
        let file = dir.path().join(one.id.as_str()).join(name);
        let mut torn = std::fs::read(&file).unwrap();
        torn.extend_from_slice(half.as_bytes());
        std::fs::write(&file, torn).unwrap();
    }
    std::fs::create_dir(dir.path().join("something of the user's")).unwrap();

    let again = FolderRecordingStore::open(dir.path()).unwrap();
    assert_eq!(again.events(&one.id).unwrap(), [captions(START)]);
    assert_eq!(again.last_piece(&one.id).unwrap(), Some(START + 1000));
    assert_eq!(again.ids().unwrap(), [one.id]);
}
