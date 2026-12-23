use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::domain::recording::RecordingState;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::StorageError;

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

    assert_eq!(store.transcript(&first.id), Err(StorageError::Missing));
    let transcript = said(&[(0, "Ana", "Oi")]);
    store.save_transcript(&first.id, &transcript, "# Oi").unwrap();
    assert_eq!(store.transcript(&first.id).unwrap(), transcript);

    store.delete(&first.id).unwrap();
    assert_eq!(store.load(&first.id), Err(StorageError::Missing));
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
fn a_folder_is_read_again_after_a_crash_in_the_middle_of_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    store.create(&one).unwrap();
    store.append_event(&one.id, &captions(START)).unwrap();
    let file = dir.path().join(one.id.as_str()).join("events.jsonl");
    let mut torn = std::fs::read(&file).unwrap();
    torn.extend_from_slice(b"{\"kind\":\"capt");
    std::fs::write(&file, torn).unwrap();
    std::fs::create_dir(dir.path().join("something of the user's")).unwrap();

    let again = FolderRecordingStore::open(dir.path()).unwrap();
    assert_eq!(again.events(&one.id).unwrap(), [captions(START)]);
    assert_eq!(again.ids().unwrap(), [one.id]);
}
