use std::f64::consts::TAU;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use recorder_core::adapters::driven::media_finisher::command::CommandFinisher;
use recorder_core::adapters::driven::media_finisher::memory::MemoryFinisher;
use recorder_core::adapters::driven::recording_store::folder::FolderRecordingStore;
use recorder_core::adapters::driven::recording_store::memory::MemoryRecordingStore;
use recorder_core::domain::feed::TrackMedia;
use recorder_core::domain::huddle::Side;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::recording::{Recording, Track};
use recorder_core::ports::driven::media_finisher::MediaFinisher;
use recorder_core::ports::driven::recording_store::RecordingStore;
use recorder_core::ports::driven::StorageError;

use super::video_maker::ffmpeg;
use super::START;

const LENGTH: i64 = 8000;

/// So many seconds of a tone.
fn tone(hertz: f64, rate: u32, ms: i64) -> Vec<u8> {
    let count = i64::from(rate) * ms / 1000;
    let sample = |i: i64| (9000.0 * (TAU * hertz * i as f64 / f64::from(rate)).sin()) as i16;
    (0..count).flat_map(|i| sample(i).to_le_bytes()).collect()
}

/// A huddle of eight seconds, out of these files: whose side, its name, how many samples a second, from when to when, and
/// how it sounds.
fn huddle(store: &dyn RecordingStore, files: &[(Side, &str, u32, i64, i64, f64)]) -> Recording {
    let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), START);
    recording.duration = LENGTH;
    store.create(&recording).unwrap();
    for &(side, name, rate, from, to, hertz) in files {
        let mut track = Track::of_side(side, name.into(), rate, from);
        let bytes = tone(hertz, rate, to - from);
        store.append_piece(&recording.id, &track, START + to, &bytes).unwrap();
        (track.bytes, track.end) = (bytes.len() as u64, to);
        recording.tracks.push(track);
    }
    store.save(&recording).unwrap();
    recording
}

fn contract(finisher: &dyn MediaFinisher, store: &dyn RecordingStore) {
    let files = [(Side::Others, "others", 48_000, 0, LENGTH, 440.0), (Side::User, "own", 48_000, 0, LENGTH, 880.0)];
    let recording = huddle(store, &files);
    let sound = finisher.join(&recording).unwrap();
    assert_eq!((sound.file_name().as_str(), sound.media, sound.side()), ("sound.mp4", TrackMedia::Sound, None));
    assert_eq!((sound.offset, sound.end), (0, LENGTH));
    assert!(sound.bytes > 0);
    for side in &recording.tracks {
        assert_eq!(store.mend(&recording.id, side), Ok(side.bytes), "both sides stay");
    }
    finisher.finish(&recording.id, &sound).unwrap();
    store.delete(&recording.id).unwrap();
}

#[test]
fn memory() {
    let store = Arc::new(MemoryRecordingStore::default());
    contract(&MemoryFinisher(store.clone()), store.as_ref());
}

#[test]
fn command() {
    let dir = tempfile::tempdir().unwrap();
    contract(&CommandFinisher::new(dir.path()), &FolderRecordingStore::open(dir.path()).unwrap());
}

struct Bench {
    dir: tempfile::TempDir,
    store: FolderRecordingStore,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = FolderRecordingStore::open(dir.path()).unwrap();
        Self { dir, store }
    }

    fn file(&self, recording: &Recording, name: &str) -> PathBuf {
        self.dir.path().join(recording.id.as_str()).join(name)
    }

    fn join(&self, recording: &Recording) -> Result<Track, StorageError> {
        CommandFinisher::new(self.dir.path()).join(recording)
    }

    /// What is heard in the joined sound: for each second the tone on the left and the one on the right, and `-` where it
    /// is silent.
    fn heard(&self, recording: &Recording) -> Vec<(String, String)> {
        let sound = self.join(recording).unwrap();
        let file = self.file(recording, &sound.file_name());
        assert_eq!(fs::metadata(&file).unwrap().len(), sound.bytes);
        let file = file.to_str().unwrap();
        let samples = ffmpeg(&["-i", file, "-f", "s16le", "-ar", "48000", "-ac", "2", "-"]);
        let samples: Vec<i16> = samples.chunks(2).map(|two| i16::from_le_bytes([two[0], two[1]])).collect();
        let length = samples.len() as i64 * 1000 / 96_000;
        assert!((LENGTH - 30..=LENGTH + 30).contains(&length), "{length} ms");
        let side = |second: &[i16], side: usize| {
            // The middle of the second, away from where a file begins or ends.
            let samples: Vec<i16> = second[9600..86_400].iter().skip(side).step_by(2).copied().collect();
            let loudest = samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap();
            let crossings = samples.windows(2).filter(|two| (two[0] < 0) != (two[1] < 0)).count();
            match (loudest, (crossings as f64 / 2.0 / 0.8 / 10.0).round() * 10.0) {
                (0..=60, _) => "-".to_string(),
                (7000..=11_000, hertz) => hertz.to_string(),
                (loudest, _) => format!("as loud as {loudest}"),
            }
        };
        samples.as_chunks::<96_000>().0.iter().map(|second| (side(second, 0), side(second, 1))).collect()
    }
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(left, right)| (left.to_string(), right.to_string())).collect()
}

#[test]
fn the_others_are_on_the_left_and_the_user_on_the_right_each_at_their_time() {
    let b = Bench::new();
    let files = [
        (Side::Others, "others", 48_000, 0, 3000, 440.0),
        // The user puts on a headset, and later the others come out of another device.
        (Side::User, "own", 16_000, 2000, LENGTH, 880.0),
        (Side::Others, "others.2", 44_100, 5000, LENGTH, 660.0),
    ];
    let heard = b.heard(&huddle(&b.store, &files));
    let expected = [
        ("440", "-"),
        ("440", "-"),
        ("440", "880"),
        ("-", "880"),
        ("-", "880"),
        ("660", "880"),
        ("660", "880"),
        ("660", "880"),
    ];
    assert_eq!(heard, pairs(&expected));
}

#[test]
fn a_side_that_was_never_heard_is_silent_and_what_comes_after_the_huddle_is_left_out() {
    let b = Bench::new();
    let recording = huddle(&b.store, &[(Side::User, "own", 48_000, 0, LENGTH + 6000, 880.0)]);
    assert_eq!(b.heard(&recording), pairs(&[("-", "880"); 8]));
}

#[test]
fn a_side_that_ends_early_does_not_cut_the_other() {
    let b = Bench::new();
    let files = [(Side::Others, "others", 48_000, 0, LENGTH, 440.0), (Side::User, "own", 48_000, 0, 3000, 880.0)];
    let expected = [&[("440", "880"); 3][..], &[("440", "-"); 5]].concat();
    assert_eq!(b.heard(&huddle(&b.store, &files)), pairs(&expected));
}

#[test]
fn a_file_that_overlaps_the_one_before_it_comes_after_it() {
    let b = Bench::new();
    let files =
        [(Side::Others, "others", 48_000, 0, 4100, 440.0), (Side::Others, "others.2", 48_000, 4000, LENGTH, 660.0)];
    let heard = b.heard(&huddle(&b.store, &files));
    assert_eq!(heard[..3], pairs(&[("440", "-"); 3]));
    assert_eq!(heard[5..], pairs(&[("660", "-"); 3]));
}

#[test]
fn a_side_that_is_not_there_does_not_keep_the_other() {
    let b = Bench::new();
    let files = [(Side::Others, "others", 48_000, 0, LENGTH, 440.0), (Side::User, "own", 48_000, 0, LENGTH, 880.0)];
    let recording = huddle(&b.store, &files);
    fs::remove_file(b.file(&recording, "others.pcm")).unwrap();
    assert_eq!(b.heard(&recording), pairs(&[("-", "880"); 8]));
    fs::write(b.file(&recording, "others.pcm"), [0]).unwrap();
    assert_eq!(b.heard(&recording), pairs(&[("-", "880"); 8]), "nor one that has no sound in it");
    fs::remove_file(b.file(&recording, "own.pcm")).unwrap();
    assert_eq!(b.join(&recording), Err(StorageError::Missing), "and nobody makes a silent one of nothing");
}

#[test]
fn a_side_that_nobody_can_look_at_is_not_taken_for_silence() {
    let b = Bench::new();
    let files = [(Side::Others, "others", 48_000, 0, LENGTH, 440.0), (Side::User, "own", 48_000, 0, LENGTH, 880.0)];
    let recording = huddle(&b.store, &files);
    let own = b.file(&recording, "own.pcm");
    fs::remove_file(&own).unwrap();
    // Something is there, and it leads to itself.
    std::os::unix::fs::symlink(&own, &own).unwrap();
    assert!(matches!(b.join(&recording), Err(StorageError::Broken(_))), "both sides are erased once they are one");
}

#[test]
fn a_side_that_ends_in_half_a_sample_is_whole() {
    let b = Bench::new();
    // At this rate and length nothing but that half is in the last piece that the tool reads.
    let recording = huddle(&b.store, &[(Side::Others, "others", 16_000, 0, LENGTH, 440.0)]);
    fs::OpenOptions::new().append(true).open(b.file(&recording, "others.pcm")).unwrap().write_all(&[1]).unwrap();
    assert_eq!(b.heard(&recording), pairs(&[("440", "-"); 8]));
}

#[test]
fn a_tool_that_outlived_the_app_does_not_spoil_the_sound() {
    let b = Bench::new();
    let recording = huddle(&b.store, &[(Side::Others, "others", 48_000, 0, LENGTH, 440.0)]);
    // It still writes what it had begun when the app was closed.
    let mut old = fs::File::create(b.file(&recording, "sound.joining.mp4")).unwrap();
    let sound = b.join(&recording).unwrap();
    let made = fs::read(b.file(&recording, "sound.mp4")).unwrap();
    old.write_all(&vec![7; 100_000]).unwrap();
    assert_eq!(made.len() as u64, sound.bytes);
    assert!(fs::read(b.file(&recording, "sound.mp4")).unwrap() == made);
}

#[test]
fn a_sound_that_cannot_be_made_leaves_nothing_behind() {
    let b = Bench::new();
    let recording = huddle(&b.store, &[(Side::Others, "others", 48_000, 0, LENGTH, 440.0)]);
    let is_there = |name: &str| b.file(&recording, name).exists();
    // Something else has its name.
    fs::create_dir(b.file(&recording, "sound.mp4")).unwrap();
    assert!(b.join(&recording).is_err());
    assert!(!is_there("sound.joining.mp4"));
    fs::remove_dir(b.file(&recording, "sound.mp4")).unwrap();
    // One that cannot be read, as a folder cannot, is no silence.
    fs::remove_file(b.file(&recording, "others.pcm")).unwrap();
    fs::create_dir(b.file(&recording, "others.pcm")).unwrap();
    fs::write(b.file(&recording, "others.pcm/x"), "x").unwrap();
    assert!(matches!(b.join(&recording), Err(StorageError::Broken(why)) if why.contains("ffmpeg")));
    assert_eq!([is_there("sound.mp4"), is_there("sound.joining.mp4")], [false, false]);
}
