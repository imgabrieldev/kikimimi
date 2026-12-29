use std::io::Read;

use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::domain::huddle::Side;
use recorder_core::domain::portrait::Portrait;
use recorder_core::domain::recording::{Recording, RecordingState, Track};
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
    let called = |title: &'static str| move |recording: &mut Recording| recording.title = title.into();
    changed.title = "A third".into();
    assert_eq!(store.change(&first.id, &called("A third")).unwrap(), changed);
    assert_eq!(store.load(&first.id).unwrap(), changed);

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

    let own = Track::of_side(Side::User, "own".into(), 48_000, 0);
    store.append_piece(&first.id, &own, START + 4000, &[1, 2, 3]).unwrap();
    assert_eq!(store.mend(&first.id, &own).unwrap(), 2, "half a sample is none");
    store.append_piece(&first.id, &own, START + 5000, &[4, 5]).unwrap();
    assert_eq!(store.mend(&first.id, &own).unwrap(), 4);
    for _ in 0..2 {
        store.drop_track(&first.id, &own).unwrap();
        assert_eq!(store.mend(&first.id, &own), Err(StorageError::Missing));
    }
    assert!(store.mend(&first.id, &sound).is_ok(), "the others stay");

    assert_eq!(store.transcript(&first.id), Err(StorageError::Missing));
    let transcript = said(&[(0, "Ana", "Oi")]);
    store.save_transcript(&first.id, &transcript).unwrap();
    store.save_text(&first.id, "# Oi").unwrap();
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

    let [ana, bia] = ["face-00.jpg", "face-01.png"].map(|file| Portrait { name: "Ana".into(), file: file.into() });
    assert_eq!(store.portrait(&first.id, &ana), Err(StorageError::Missing));
    for picture in [&b"one"[..], b"two"] {
        store.save_portrait(&first.id, &ana, picture).unwrap();
        assert_eq!(bytes(store.portrait(&first.id, &ana).unwrap()), picture);
    }
    store.save_portrait(&first.id, &bia, b"three").unwrap();
    assert_eq!(bytes(store.portrait(&first.id, &ana).unwrap()), b"two");
    assert_eq!(bytes(store.portrait(&first.id, &bia).unwrap()), b"three");
    assert_eq!(store.portrait(&second.id, &ana), Err(StorageError::Missing));

    store.delete(&first.id).unwrap();
    assert_eq!(store.load(&first.id), Err(StorageError::Missing));
    assert_eq!(store.video(&first.id), Err(StorageError::Missing));
    assert_eq!(store.portrait(&first.id, &ana), Err(StorageError::Missing));
    let late = [
        store.save_portrait(&first.id, &ana, b"late"),
        store.save_video(&first.id, Content::Here(b"late".to_vec())),
        store.save(&changed),
        store.change(&first.id, &called("Late")).map(|_| ()),
        store.save_transcript(&first.id, &transcript),
        store.save_text(&first.id, "# Late"),
    ];
    assert!(late.iter().all(Result::is_err), "nothing comes back: {late:?}");
    assert_eq!(store.delete(&first.id), Err(StorageError::Missing));
    assert_eq!(store.ids().unwrap(), [second.id]);
}

/// A name comes for a recording while its sound is put together and its words are written down.
fn many_at_once(store: &(dyn RecordingStore + Sync)) {
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    const TIMES: i64 = 25;
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for i in 0..TIMES {
                    store.change(&one.id, &|recording| recording.duration += 1).unwrap();
                    store.save_transcript(&one.id, &said(&[(i, "Ana", "Oi")])).unwrap();
                }
            });
        }
    });
    assert_eq!(
        store.load(&one.id).unwrap().duration,
        one.duration + 4 * TIMES,
        "nobody takes back what another one said"
    );
    assert_eq!(store.transcript(&one.id).unwrap(), said(&[(TIMES - 1, "Ana", "Oi")]));
}

#[test]
fn memory() {
    contract(&MemoryRecordingStore::default());
    many_at_once(&MemoryRecordingStore::default());
}

#[test]
fn folder() {
    let dir = tempfile::tempdir().unwrap();
    contract(&FolderRecordingStore::open(dir.path().join("one")).unwrap());
    many_at_once(&FolderRecordingStore::open(dir.path().join("other")).unwrap());
}

#[test]
fn a_disk_in_memory_that_is_full_has_no_room_for_a_note_either() {
    let store = MemoryRecordingStore::default();
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    store.set_room(0);
    let refused = [
        store.create(&recording("bbb-bbbb-bbb", 5)),
        store.save(&one),
        store.change(&one.id, &|_| ()).map(|_| ()),
        store.append_event(&one.id, &captions(START)),
        store.append_piece(&one.id, &track("sound"), START, b"x"),
        store.save_transcript(&one.id, &said(&[])),
        store.save_text(&one.id, ""),
        store.save_portrait(&one.id, &Portrait { name: "Ana".into(), file: "face-00.jpg".into() }, b"x"),
    ];
    assert_eq!(refused, [const { Err(StorageError::Full) }; 8]);
    store.set_room(1);
    store.save(&one).unwrap();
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
fn what_is_left_of_a_folder_that_did_not_go_as_a_whole_goes_too() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    store.save_video(&one.id, Content::Here(b"video".to_vec())).unwrap();
    std::fs::remove_file(store.folder(&one.id).join("recording.json")).unwrap();
    store.delete(&one.id).unwrap();
    assert!(!store.folder(&one.id).exists());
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
    assert_eq!(again.ids().unwrap(), std::slice::from_ref(&one.id));
    // What is written after it is whole. The words of a huddle are.
    again.append_event(&one.id, &captions(START + 9000)).unwrap();
    again.append_piece(&one.id, &track("sound"), START + 9000, b"x").unwrap();
    assert_eq!(again.events(&one.id).unwrap(), [captions(START), captions(START + 9000)]);
    assert_eq!(again.last_piece(&one.id).unwrap(), Some(START + 9000));
}

#[test]
fn the_text_and_the_words_do_not_get_into_each_others_way() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    let words = said(&[(0, "Ana", "Oi")]);
    std::thread::scope(|scope| {
        scope.spawn(|| (0..100).for_each(|_| store.save_transcript(&one.id, &words).unwrap()));
        scope.spawn(|| (0..100).for_each(|_| store.save_text(&one.id, "# Oi").unwrap()));
    });
    assert_eq!(store.transcript(&one.id).unwrap(), words);
}

#[test]
fn one_that_is_saved_while_it_changes_keeps_what_was_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    let one = recording("aaa-aaaa-aaa", 0);
    store.create(&one).unwrap();
    let called = |i: u8| Recording { title: format!("Weekly {i}"), ..one.clone() };
    let longer = |recording: &mut Recording| recording.duration += 1;
    std::thread::scope(|scope| {
        scope.spawn(|| (1..=25).for_each(|i| store.save(&called(i)).unwrap()));
        scope.spawn(|| (1..=25).for_each(|_| store.change(&one.id, &longer).map(|_| ()).unwrap()));
    });
    assert_eq!(store.load(&one.id).unwrap().title, "Weekly 25");
}

#[test]
fn one_that_is_deleted_while_it_changes_does_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = FolderRecordingStore::open(dir.path()).unwrap();
    for minute in 0..60 {
        let one = recording("aaa-aaaa-aaa", minute);
        store.create(&one).unwrap();
        std::thread::scope(|scope| {
            let changing = || store.change(&one.id, &|recording| recording.duration += 1);
            scope.spawn(move || (0..20).take_while(|_| changing().is_ok()).count());
            std::thread::sleep(std::time::Duration::from_millis(minute as u64 % 8));
            store.delete(&one.id).unwrap();
        });
        assert!(!store.folder(&one.id).exists());
    }
}
