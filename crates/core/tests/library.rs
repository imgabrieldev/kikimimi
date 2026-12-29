//! What happens to a recording after it is in the library.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use recorder_core::adapters::driven::backup::memory::MemoryBackup;
use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::clock::ManualClock;
use recorder_core::adapters::driven::media_finisher::memory::MemoryFinisher;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::application::complete::{complete, finished, BackupState};
use recorder_core::application::{library, write_down};
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::huddle::Side;
use recorder_core::domain::language::Language;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, RecordingId, RecordingState, Track};
use recorder_core::domain::transcript::{Line, Transcript};
use recorder_core::ports::driven::backup::Backup;
use recorder_core::ports::driven::catalog::{Catalog, Hit, Summary};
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

    fn join(&self, _: &Recording) -> Result<Track, StorageError> {
        unreachable!("a call has one sound from the beginning")
    }
}

/// Completes it, and says nothing to a catalog that nobody looks at.
fn completed(
    store: &MemoryRecordingStore,
    finisher: &dyn MediaFinisher,
    backup: Option<&dyn Backup>,
    id: &RecordingId,
) -> Result<BackupState, StorageError> {
    complete(store, &MemoryCatalog::default(), finisher, backup, id)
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
    assert_eq!(completed(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Waiting));
    backup.set_away(false);
    assert_eq!(completed(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Done));
    assert_eq!(completed(&store, &finisher, None, &recording.id), Ok(BackupState::Off));
    assert_eq!(finisher.0.load(Ordering::SeqCst), 1, "a file is rewritten once");
    assert!(store.load(&recording.id).unwrap().seekable);
}

#[test]
fn a_tool_that_fails_is_noted_and_the_recording_is_still_copied() {
    let (store, recording) = kept(RecordingState::Finished);
    let backup = MemoryBackup::default();
    let finisher = Finisher(AtomicUsize::new(0), false);
    assert_eq!(completed(&store, &finisher, Some(&backup), &recording.id), Ok(BackupState::Done));
    assert_eq!(store.load(&recording.id).unwrap().problems, ["sound.mp4 was left as recorded"]);
}

#[test]
fn a_recording_under_way_is_not_touched() {
    let (store, recording) = kept(RecordingState::Open);
    let catalog = MemoryCatalog::default();
    assert!(finished(&store).unwrap().is_empty());
    assert!(completed(&store, &Finisher(AtomicUsize::new(0), true), None, &recording.id).is_err());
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
    library::delete(&store, &catalog, &recording.id).unwrap();
    assert!(catalog.list().unwrap().is_empty());
    assert_eq!(store.load(&recording.id), Err(StorageError::Missing));
    // Its folder can go and its place in the list not. Then it is deleted a second time.
    catalog.index(&recording, &Transcript::default()).unwrap();
    library::delete(&store, &catalog, &recording.id).unwrap();
    assert!(catalog.list().unwrap().is_empty());
}

#[test]
fn what_is_copied_says_which_call_it_was_and_not_where_it_meets() {
    let (store, recording) = kept(RecordingState::Finished);
    let line = Line { start: 0, end: 900, speaker: "Ana".into(), is_self: false, text: "Oi.".into() };
    store.save_transcript(&recording.id, &Transcript { lines: vec![line] }).unwrap();
    let copied = library::copied(&store, &ManualClock::at(0), &recording.id, "", Language::English).unwrap();
    assert_eq!(copied, "# Weekly\n\nWednesday, December 23, 11:30 · 0 s · Ana\n\n\n**Ana** [00:00:00]\nOi.\n");
}

#[test]
fn whoever_reads_what_is_copied_is_not_you() {
    let (store, recording) = kept(RecordingState::Finished);
    let line =
        |speaker: &str, is_self| Line { start: 0, end: 900, speaker: speaker.into(), is_self, text: "Oi.".into() };
    let lines = vec![line("You", true), line("Ana", false)];
    store.save_transcript(&recording.id, &Transcript { lines }).unwrap();
    for (own_name, name) in [("", "Quem gravou"), ("Davi", "Davi")] {
        let clock = ManualClock::at(0);
        let copied = library::copied(&store, &clock, &recording.id, own_name, Language::Portuguese).unwrap();
        assert!(copied.contains(&format!(" · {name} e Ana\n")) && copied.contains(&format!("**{name}**")), "{copied}");
    }
}

type Act<'a> = Box<dyn FnOnce(&MemoryCatalog) + Send + 'a>;

/// Somebody else who comes in between, once, just before something is indexed.
struct Interrupted<'a> {
    catalog: MemoryCatalog,
    between: Mutex<Option<Act<'a>>>,
}

impl<'a> Interrupted<'a> {
    fn by(act: impl FnOnce(&MemoryCatalog) + Send + 'a) -> Self {
        Self { catalog: MemoryCatalog::default(), between: Mutex::new(Some(Box::new(act))) }
    }
}

impl Catalog for Interrupted<'_> {
    fn index(&self, recording: &Recording, transcript: &Transcript) -> Result<(), StorageError> {
        if let Some(act) = self.between.lock().unwrap().take() {
            act(&self.catalog);
        }
        self.catalog.index(recording, transcript)
    }

    fn remove(&self, id: &RecordingId) -> Result<(), StorageError> {
        self.catalog.remove(id)
    }

    fn clear(&self) -> Result<(), StorageError> {
        self.catalog.clear()
    }

    fn list(&self) -> Result<Vec<Summary>, StorageError> {
        self.catalog.list()
    }

    fn search(&self, text: &str) -> Result<Vec<Hit>, StorageError> {
        self.catalog.search(text)
    }
}

#[test]
fn what_is_found_is_what_came_last_when_two_change_a_recording_at_once() {
    let (store, recording) = kept(RecordingState::Finished);
    let id = &recording.id;
    let line = Line { start: 0, end: 1, speaker: "Ana".into(), is_self: false, text: "Bom dia".into() };
    let words = Transcript { lines: vec![line] };
    // Its words come while the user gives it a name, and then the other way round.
    let catalog = Interrupted::by(|catalog| {
        store.save_transcript(id, &words).unwrap();
        catalog.index(&store.load(id).unwrap(), &words).unwrap();
    });
    library::rename(&store, &catalog, id, "Planning").unwrap();
    assert_eq!((catalog.list().unwrap()[0].title.as_str(), catalog.search("bom dia").unwrap().len()), ("Planning", 1));
    assert_eq!(store.transcript(id).unwrap(), words);
    let catalog = Interrupted::by(|catalog| library::rename(&store, catalog, id, "Retro").unwrap());
    library::rename(&store, &catalog, id, "Daily").unwrap();
    assert_eq!(catalog.list().unwrap()[0].title, "Retro");
}

#[test]
fn a_recording_that_is_deleted_while_it_changes_is_not_in_the_list_again() {
    let (store, recording) = kept(RecordingState::Finished);
    let catalog = Interrupted::by(|catalog| library::delete(&store, catalog, &recording.id).unwrap());
    assert_eq!(library::rename(&store, &catalog, &recording.id, "Planning"), Err(StorageError::Missing));
    assert!(catalog.list().unwrap().is_empty());
}

/// A huddle right after it: the others came in two files, because their device was changed.
fn huddle() -> (Arc<MemoryRecordingStore>, Recording) {
    let store = Arc::new(MemoryRecordingStore::default());
    let mut recording = Recording::begin(MeetingCode::huddle(), "#deploy".into(), 1_798_036_200_000);
    (recording.state, recording.duration) = (RecordingState::Finished, 60_000);
    store.create(&recording).unwrap();
    for (side, name, bytes) in
        [(Side::Others, "others", b"one "), (Side::User, "own", b"user"), (Side::Others, "others.2", b"two ")]
    {
        let mut track = Track::of_side(side, name.into(), 48_000, 0);
        store.append_piece(&recording.id, &track, 0, bytes).unwrap();
        track.bytes = 4;
        recording.tracks.push(track);
    }
    store.save(&recording).unwrap();
    (store, recording)
}

fn files(store: &MemoryRecordingStore, id: &RecordingId) -> Vec<String> {
    let all = ["others.pcm", "own.pcm", "others.2.pcm", "sound.mp4"];
    all.into_iter().filter(|file| !store.media(id, file).is_empty()).map(String::from).collect()
}

#[test]
fn the_two_sides_of_a_huddle_become_one_sound() {
    let (store, recording) = huddle();
    let (catalog, id) = (MemoryCatalog::default(), &recording.id);
    let state = complete(store.as_ref(), &catalog, &MemoryFinisher(store.clone()), None, id);
    assert_eq!(state, Ok(BackupState::Off));
    let joined = store.load(id).unwrap();
    let tracks: Vec<_> = joined.tracks.iter().map(|track| (track.file_name(), track.media, track.end)).collect();
    assert_eq!(tracks, [("sound.mp4".into(), TrackMedia::Sound, 60_000)]);
    assert_eq!((store.media(id, "sound.mp4"), files(&store, id).len()), (b"one usertwo ".to_vec(), 1));
    assert!(joined.seekable);
    assert_eq!(catalog.list().unwrap()[0].bytes, 12, "the list says what it takes now");
}

/// Something happens to a recording just when its sound is there.
struct Then<'a>(MemoryFinisher, &'a (dyn Fn() + Send + Sync));

impl MediaFinisher for Then<'_> {
    fn finish(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError> {
        self.0.finish(id, track)
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        let sound = self.0.join(recording)?;
        self.1();
        Ok(sound)
    }
}

#[test]
fn both_sides_stay_as_long_as_their_sound_is_not_noted() {
    let (store, recording) = huddle();
    let is_full = || store.set_room(0);
    assert!(completed(&store, &Then(MemoryFinisher(store.clone()), &is_full), None, &recording.id).is_err());
    assert_eq!(files(&store, &recording.id).len(), 4);
    store.set_room(1000);
    assert_eq!(completed(&store, &MemoryFinisher(store.clone()), None, &recording.id), Ok(BackupState::Off));
    assert_eq!(store.media(&recording.id, "sound.mp4"), b"one usertwo ");
}

#[test]
fn a_huddle_can_be_given_a_name_while_its_sound_is_made() {
    let (store, recording) = huddle();
    let rename = || library::rename(store.as_ref(), &MemoryCatalog::default(), &recording.id, "Deploy").unwrap();
    completed(&store, &Then(MemoryFinisher(store.clone()), &rename), None, &recording.id).unwrap();
    let kept = store.load(&recording.id).unwrap();
    assert_eq!((kept.title.as_str(), kept.tracks.len(), kept.seekable), ("Deploy", 1, true));
}

/// Makes no sound of two sides, for as long as it is told so.
struct Broken(MemoryFinisher, AtomicBool);

impl MediaFinisher for Broken {
    fn finish(&self, id: &RecordingId, track: &Track) -> Result<(), StorageError> {
        self.0.finish(id, track)
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        if self.1.load(Ordering::SeqCst) {
            return Err(StorageError::Broken("there is no ffmpeg on this computer".into()));
        }
        self.0.join(recording)
    }
}

#[test]
fn both_sides_stay_until_their_sound_is_there() {
    let (store, recording) = huddle();
    let finisher = Broken(MemoryFinisher(store.clone()), AtomicBool::new(true));
    let try_it = || completed(&store, &finisher, None, &recording.id);
    let note = "The two sides are not one sound yet: there is no ffmpeg on this computer.";
    let before = "The two sides are not one sound yet: the disk is full.";
    for problems in [&[] as &[&str], &["Another one."], &["Another one.", note], &["Another one.", before]] {
        let problems = problems.iter().map(|what| what.to_string()).collect();
        store.save(&Recording { problems, ..recording.clone() }).unwrap();
        assert_eq!(try_it(), Ok(BackupState::Later), "nothing is wrong with the copy");
        let kept = store.load(&recording.id).unwrap();
        assert_eq!(kept.problems.last().unwrap(), note);
        let notes = kept.problems.iter().filter(|what| what.starts_with("The two sides"));
        assert_eq!(notes.count(), 1, "the last one, however often it is tried");
        assert_eq!(Recording { problems: Vec::new(), ..kept }, recording, "to be tried again");
        assert_eq!(files(&store, &recording.id).len(), 3);
    }
    finisher.1.store(false, Ordering::SeqCst);
    assert_eq!(try_it(), Ok(BackupState::Off));
    assert_eq!(files(&store, &recording.id), ["sound.mp4"]);
    assert_eq!(store.load(&recording.id).unwrap().problems, ["Another one."]);
}

#[test]
fn a_sound_that_was_there_before_the_app_closed_is_not_made_again() {
    let (store, mut recording) = huddle();
    let sound = MemoryFinisher(store.clone()).join(&recording).unwrap();
    // One side was gone already.
    store.drop_track(&recording.id, &recording.tracks[0]).unwrap();
    recording.tracks.insert(0, sound);
    recording.seekable = true;
    store.save(&recording).unwrap();
    let finisher = Broken(MemoryFinisher(store.clone()), AtomicBool::new(true));
    assert_eq!(completed(&store, &finisher, None, &recording.id), Ok(BackupState::Off));
    assert_eq!(files(&store, &recording.id), ["sound.mp4"]);
    assert_eq!(store.load(&recording.id).unwrap().tracks.len(), 1);
}

/// Something happens while the copy is made.
struct Meanwhile<'a>(&'a (dyn Fn() + Sync), MemoryBackup);

impl Backup for Meanwhile<'_> {
    fn copy(&self, id: &RecordingId) -> Result<(), StorageError> {
        self.1.copy(id)?;
        self.0();
        Ok(())
    }

    fn has(&self, id: &RecordingId) -> Result<bool, StorageError> {
        self.1.has(id)
    }
}

#[test]
fn a_huddle_is_copied_at_once_and_its_words_once_they_are_there() {
    let (store, recording) = huddle();
    let (finisher, backup, id) = (MemoryFinisher(store.clone()), MemoryBackup::default(), &recording.id);
    let try_it = || completed(&store, &finisher, Some(&backup), id).unwrap();
    let is_settled = || {
        store.change(id, &|recording| recording.words_due = false).unwrap();
    };
    assert_eq!([try_it(), try_it()], [BackupState::Done; 2]);
    assert_eq!(backup.copies(id), 1);
    is_settled();
    backup.set_away(true);
    assert_eq!(try_it(), BackupState::Waiting);
    backup.set_away(false);
    assert_eq!([try_it(), try_it()], [BackupState::Done; 2]);
    assert_eq!(backup.copies(id), 2);
    // The user wants them once more.
    write_down::order(store.as_ref(), id).unwrap();
    assert_eq!((try_it(), backup.copies(id)), (BackupState::Done, 2));
    is_settled();
    assert_eq!([try_it(), try_it()], [BackupState::Done; 2]);
    assert_eq!(backup.copies(id), 3);

    // They come while it is copied without them, or are wanted once more while it is copied with them.
    let order = || write_down::order(store.as_ref(), id).unwrap();
    for (lacks_them, meanwhile) in [(true, &is_settled as &(dyn Fn() + Sync)), (false, &order)] {
        store.change(id, &|recording| (recording.words_due, recording.copy_due) = (lacks_them, !lacks_them)).unwrap();
        let copying = Meanwhile(meanwhile, MemoryBackup::default());
        assert_eq!(completed(&store, &finisher, Some(&copying), id), Ok(BackupState::Done));
        assert!(store.load(id).unwrap().copy_due, "it has not the last of them");
    }
}

#[test]
fn a_copy_that_left_no_room_for_a_note_gets_its_words_all_the_same() {
    let (store, recording) = huddle();
    let (finisher, id) = (MemoryFinisher(store.clone()), &recording.id);
    let fill = || store.set_room(0);
    let copying = Meanwhile(&fill, MemoryBackup::default());
    // Whether that is told as an error or not, the copy is there.
    let _ = completed(&store, &finisher, Some(&copying), id);
    assert_eq!(copying.1.copies(id), 1);
    store.set_room(1000);
    store.change(id, &|recording| recording.words_due = false).unwrap();
    for _ in 0..2 {
        assert_eq!(completed(&store, &finisher, Some(&copying.1), id), Ok(BackupState::Done));
    }
    assert_eq!(copying.1.copies(id), 2);
}

#[test]
fn words_that_the_user_wants_once_more_come_into_the_copy() {
    let (store, recording) = huddle();
    let (finisher, backup, id) = (MemoryFinisher(store.clone()), MemoryBackup::default(), &recording.id);
    let copies_once_they_are_there = || {
        store.change(id, &|recording| recording.words_due = false).unwrap();
        completed(&store, &finisher, Some(&backup), id).unwrap();
        backup.copies(id)
    };
    assert_eq!(copies_once_they_are_there(), 1);
    // They are written down at once, and the app looks at its copy after that.
    write_down::order(store.as_ref(), id).unwrap();
    assert_eq!(copies_once_they_are_there(), 2);
}
