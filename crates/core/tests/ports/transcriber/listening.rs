//! What the engine gets of a recording, and what becomes of its answers. The engine is a script here.

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::transcriber::parakeet::Parakeet;
use recorder_core::domain::huddle::Side;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::{Recording, Track};
use recorder_core::domain::speech::{Speech, Word};
use recorder_core::ports::driven::transcriber::{Transcriber, TranscriberError};
use tempfile::TempDir;

use crate::video_maker::ffmpeg;
use crate::{track, START};

/// Notes which process it is and what is in the first folder, keeps each piece in the second one, and hears in every
/// piece which one it is.
const HEARS_ITS_NUMBER: &str = r#"
echo $$ > "$2/process"
ls -A "$1" > "$2/home"
piece=0
while count=$(dd bs=4 count=1 2>/dev/null | od -An -tu4 | tr -d ' ') && [ -n "$count" ]; do
  piece=$((piece + 1))
  dd bs=2 count="$count" > "$2/$piece" 2>/dev/null
  echo '{"words":[{"start":100,"end":300,"text":"'$piece'"}]}'
done
"#;

struct Bench {
    dir: TempDir,
    recording: Recording,
    parakeet: Parakeet,
}

impl Bench {
    /// A recording with the same sound in each of these tracks, by its name and when it begins.
    fn new(sound: &[u8], tracks: &[(&str, i64)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), START);
        let folder = dir.path().join(recording.id.as_str());
        fs::create_dir(&folder).unwrap();
        fs::create_dir(dir.path().join("heard")).unwrap();
        for &(name, offset) in tracks {
            let track = Track { offset, ..track(name) };
            fs::write(folder.join(track.file_name()), sound).unwrap();
            recording.tracks.push(track);
        }
        let parakeet = Parakeet::new(dir.path(), dir.path().join("home"));
        let mut bench = Self { dir, recording, parakeet };
        bench.engine_is(HEARS_ITS_NUMBER);
        bench
    }

    fn engine_is(&mut self, script: &str) {
        let [home, heard] = ["home", "heard"].map(|name| self.dir.path().join(name).into_os_string());
        let [shell, says, name] = ["/bin/sh", "-c", "engine"].map(OsString::from);
        self.parakeet.engine = vec![shell, says, script.into(), name, home, heard];
    }

    fn words(&self) -> Result<Speech, TranscriberError> {
        self.parakeet.words(&self.recording, "pt-BR", &|_| true)
    }

    fn heard(&self, name: &str) -> PathBuf {
        self.dir.path().join("heard").join(name)
    }

    /// What each piece was: how high its tone is in hertz, how long it is silent before that, and how long it is.
    fn pieces(&self) -> Vec<(i64, i64, i64)> {
        let pieces = (1..).map_while(|piece| fs::read(self.heard(&piece.to_string())).ok());
        pieces.map(|bytes| describe(&bytes)).collect()
    }

    /// What is left where it worked.
    fn left(&self) -> Vec<OsString> {
        fs::read_dir(self.dir.path().join("home")).unwrap().map(|file| file.unwrap().file_name()).collect()
    }

    /// How much further than this program the engine lets everything else on the computer go first. `None` when it is gone.
    fn niceness(&self) -> Option<i32> {
        let process = fs::read_to_string(self.heard("process")).unwrap().trim().parse().unwrap();
        // SAFETY: it only reads a number.
        let nice = |process| unsafe { libc::getpriority(libc::PRIO_PROCESS as _, process) };
        (nice(process) != -1).then(|| nice(process) - nice(0))
    }
}

/// In tenths of a second, and tens of hertz.
fn describe(samples: &[u8]) -> (i64, i64, i64) {
    let samples: Vec<i16> = samples.chunks(2).map(|two| i16::from_le_bytes([two[0], two[1]])).collect();
    let from = samples.iter().position(|sample| sample.unsigned_abs() > 2000).unwrap();
    // It goes through zero as often in half a second as it swings in a whole one.
    let crossings = samples[from..from + 8000].windows(2).filter(|two| (two[0] < 0) != (two[1] < 0)).count();
    (nearest(crossings as i64, 10), nearest(from as i64 / 16, 100), nearest(samples.len() as i64 / 16, 100))
}

fn nearest(number: i64, step: i64) -> i64 {
    (number + step / 2) / step * step
}

/// Each word, and when it begins and ends, in tenths of a second.
fn at(words: &[Word]) -> Vec<(&str, i64, i64)> {
    words.iter().map(|word| (word.text.as_str(), nearest(word.start, 100), nearest(word.end, 100))).collect()
}

/// Eight seconds. The others are at 440 Hz in the second and in the seventh of them, and the user is at 880 Hz in the
/// fourth.
pub(super) fn talk() -> &'static [u8] {
    static TALK: OnceLock<Vec<u8>> = OnceLock::new();
    TALK.get_or_init(|| {
        let tone = |hertz, from, to| format!("0.3*sin({hertz}*2*PI*t)*between(t,{from},{to})");
        let (others, own) = (format!("{}+{}", tone(440, 1, 2), tone(440, 6, 7)), tone(880, 3, 4));
        made(&["-f", "lavfi", "-i", &format!("aevalsrc='{others}|{own}':s=48000:d=8"), "-c:a", "aac", "-b:a", "128k"])
    })
}

/// A tone on the side of the others that goes on for this many seconds.
fn tone(seconds: u32) -> Vec<u8> {
    let tone = format!("aevalsrc='0.3*sin(440*2*PI*t)|0':s=48000:d={seconds}");
    made(&["-f", "lavfi", "-i", &tone, "-c:a", "aac"])
}

/// The `sound.mp4` that `ffmpeg` makes of this.
fn made(from: &[&str]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let sound = dir.path().join("sound.mp4");
    ffmpeg(&[from, &[sound.to_str().unwrap()]].concat());
    fs::read(sound).unwrap()
}

fn failed(said: &str) -> Result<Speech, TranscriberError> {
    Err(TranscriberError::Failed(Trouble::Other { said: said.into() }))
}

#[test]
fn the_others_are_on_the_left_and_the_user_on_the_right_and_every_word_is_at_its_time() {
    let bench = Bench::new(talk(), &[("sound", 1500)]);
    let (shares, nice) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let hear = |share| {
        shares.borrow_mut().push(share);
        // After the first piece the engine is at work.
        if share > 0 {
            nice.borrow_mut().push(bench.niceness());
        }
        true
    };
    let speech = bench.parakeet.words(&bench.recording, "pt-BR", &hear).unwrap();
    assert_eq!(nice.into_inner(), [Some(10); 3], "a call that is going on comes first");
    // A piece begins a little before what is heard in it, and the engine hears its word a tenth of a second later.
    assert_eq!(bench.pieces(), [(440, 300, 1600), (440, 300, 1600), (880, 300, 1600)]);
    assert_eq!(at(&speech.others), [("1", 2300, 2500), ("2", 7300, 7500)]);
    assert_eq!(at(&speech.user), [("3", 4300, 4500)]);
    let mut shares = shares.into_inner();
    assert_eq!(shares[..2], [0, 0], "it is asked while the sound is taken apart too");
    shares.dedup();
    assert!(matches!(shares[..], [0, 32..=34, 65..=67, 100]), "{shares:?}");
}

#[test]
fn nothing_that_was_said_can_be_seen_on_the_disk() {
    let bench = Bench::new(talk(), &[("sound", 0)]);
    let look = |_| {
        assert_eq!(bench.left(), [""; 0], "not even while the sound is taken apart");
        true
    };
    bench.parakeet.words(&bench.recording, "pt-BR", &look).unwrap();
    assert_eq!(fs::read_to_string(bench.heard("home")).unwrap(), "", "not even while the engine listens");
    assert_eq!(bench.left(), [""; 0]);
}

#[test]
fn another_copy_of_the_app_can_be_at_work_in_the_same_folder() {
    let bench = Bench::new(talk(), &[("sound", 0)]);
    let mut other = Bench::new(&tone(2), &[("sound", 0)]);
    other.parakeet.home = bench.parakeet.home.clone();
    let words = RefCell::new(None);
    // The other one does all of its work while the sound of this one is taken apart.
    let meanwhile = |_| {
        words.borrow_mut().get_or_insert_with(|| other.words());
        true
    };
    let speech = bench.parakeet.words(&bench.recording, "pt-BR", &meanwhile).unwrap();
    assert_eq!((speech.others.len(), speech.user.len()), (2, 1));
    let speech = words.into_inner().unwrap().unwrap();
    assert_eq!((speech.others.len(), speech.user.len()), (1, 0));
}

/// Whatever is written to `/dev/full` finds no room, and only Linux has it.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_with_no_room_for_the_samples_is_told_as_full() {
    let bench = Bench::new(talk(), &[("sound", 0)]);
    let home = bench.dir.path().join("home");
    fs::create_dir(&home).unwrap();
    std::os::unix::fs::symlink("/dev/full", home.join(format!("listening.{}", std::process::id()))).unwrap();
    assert_eq!(bench.words(), Err(TranscriberError::Failed(Trouble::DiskFull)));
}

#[test]
fn the_words_of_a_side_are_in_order_whichever_track_they_come_from() {
    let bench = Bench::new(talk(), &[("sound.2", 3000), ("sound", 0)]);
    let speech = bench.words().unwrap();
    assert_eq!(at(&speech.others), [("4", 800, 1000), ("1", 3800, 4000), ("5", 5800, 6000), ("2", 8800, 9000)]);
    assert_eq!(at(&speech.user), [("6", 2800, 3000), ("3", 5800, 6000)]);
}

#[test]
fn a_sound_that_begins_late_is_heard_at_its_time_and_so_is_what_comes_after_a_hole() {
    let dir = tempfile::tempdir().unwrap();
    let sound = dir.path().join("talk.mp4");
    fs::write(&sound, talk()).unwrap();
    let sound = sound.to_str().unwrap();
    let words = |changed: Vec<u8>| Bench::new(&changed, &[("sound", 0)]).words().unwrap();
    let late = words(made(&["-itsoffset", "2", "-i", sound, "-c", "copy"]));
    assert_eq!(at(&late.others), [("1", 2800, 3000), ("2", 7800, 8000)]);
    assert_eq!(at(&late.user), [("3", 4800, 5000)]);
    let with_a_hole = words(made(&["-i", sound, "-af", "aselect='not(between(t,4.4,5.4))'", "-c:a", "aac"]));
    assert_eq!(at(&with_a_hole.others), [("1", 800, 1000), ("2", 5800, 6000)]);
}

#[test]
fn silence_has_no_words() {
    let silence = made(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "8", "-c:a", "aac"]);
    let bench = Bench::new(&silence, &[("sound", 0)]);
    assert_eq!(bench.words(), Ok(Speech::default()));
    assert_eq!(bench.left(), [""; 0]);
}

#[test]
fn what_the_sound_was_made_of_is_not_heard_a_second_time() {
    let mut bench = Bench::new(talk(), &[("sound", 0)]);
    bench.recording.tracks.push(Track::of_side(Side::User, "own".into(), 16_000, 0));
    assert_eq!(at(&bench.words().unwrap().user), [("3", 2800, 3000)]);
}

#[test]
fn who_does_not_want_it_any_more_gets_nothing_and_the_engine_is_gone() {
    let bench = Bench::new(talk(), &[("sound", 0)]);
    let stop_after = |most| bench.parakeet.words(&bench.recording, "pt-BR", &|share| share <= most);
    assert_eq!(stop_after(0), Err(TranscriberError::Stopped));
    assert_eq!(bench.pieces().len(), 1, "and no other piece");
    assert_eq!(bench.niceness(), None);
    assert_eq!(bench.left(), [""; 0]);

    fs::remove_file(bench.heard("process")).unwrap();
    assert_eq!(bench.parakeet.words(&bench.recording, "pt-BR", &|_| false), Err(TranscriberError::Stopped));
    assert!(!bench.heard("process").exists(), "it was not wanted from the beginning");
    assert_eq!(bench.left(), [""; 0]);
}

#[test]
fn an_engine_that_waits_for_long_ends_and_another_one_goes_on() {
    let mut bench = Bench::new(talk(), &[("sound", 0)]);
    bench.parakeet.idle = Duration::from_millis(50);
    // After each piece the work is held up until the engine is gone.
    let hear = |share| {
        let began = Instant::now();
        while share > 0 && bench.niceness().is_some() && began.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(10));
        }
        share == 0 || bench.niceness().is_none()
    };
    let speech = bench.parakeet.words(&bench.recording, "pt-BR", &hear).unwrap();
    assert_eq!(at(&speech.others), [("1", 800, 1000), ("1", 5800, 6000)], "to each of them it is the first piece");
    assert_eq!(at(&speech.user), [("1", 2800, 3000)]);
}

#[test]
fn an_engine_that_gives_up_says_why() {
    let mut bench = Bench::new(talk(), &[("sound", 0)]);
    let mut words = |script| {
        bench.engine_is(script);
        let words = bench.words();
        assert_eq!(bench.left(), [""; 0]);
        words
    };
    assert_eq!(
        // The `é` of this one is no UTF-8.
        words("printf 'caf\\351\\n' >&2; echo 'the model is broken' >&2; exit 3"),
        failed("speech: it ended, exit status: 3: the model is broken")
    );
    assert_eq!(words("kill -9 $$"), failed("speech: it ended, signal: 9 (SIGKILL)"));
    assert_eq!(words("echo ready; exec sleep 60"), failed("speech: its answer cannot be read"));
    let one = HEARS_ITS_NUMBER.replace("done", "exit 0; done");
    assert_eq!(words(&one), failed("speech: it ended, exit status: 0"), "the words of one piece are not all of them");
}

#[test]
fn an_engine_that_does_not_answer_is_given_up_and_ended() {
    // No pipe takes all of a piece this long, and this engine reads nothing of it.
    let mut bench = Bench::new(&tone(5), &[("sound", 0)]);
    bench.parakeet.patience = Duration::from_secs(1);
    let busy = r#"echo $$ > "$2/process"; for i in $(seq 60); do echo 'the model is large' >&2; sleep 0.2; done"#;
    bench.engine_is(busy);
    let began = Instant::now();
    assert_eq!(bench.words(), failed("speech: it did not answer: the model is large"));
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    assert_eq!(bench.niceness(), None);
}

#[test]
fn a_sound_that_cannot_be_read_is_said() {
    let bench = Bench::new(b"no sound at all", &[("sound", 0)]);
    match bench.words() {
        Err(TranscriberError::Failed(Trouble::Other { said })) => {
            assert!(said.starts_with("ffmpeg: ") && said.contains("Invalid data"), "{said}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(bench.left(), [""; 0]);
}

#[test]
fn the_program_is_the_engine_and_says_what_it_lacks() {
    let mut bench = Bench::new(talk(), &[("sound", 0)]);
    let home = bench.dir.path().join("home");
    bench.parakeet.engine = Parakeet::new(bench.dir.path(), &home).engine;
    // It starts itself once more, and here that is a test.
    bench.parakeet.engine[0] = env!("CARGO_BIN_EXE_recorder").into();
    match bench.words() {
        Err(TranscriberError::Failed(Trouble::Other { said })) => {
            assert!(said.starts_with("speech: it ended, exit status: 2: ") && said.contains("o such file"), "{said}");
            assert!(!said.contains(home.to_str().unwrap()), "there is no room for the reason after it: {said}");
        }
        other => panic!("{other:?}"),
    }
}
