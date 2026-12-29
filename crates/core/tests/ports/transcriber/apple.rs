//! What macOS's recogniser is asked, by way of a program that is a script here, and what becomes of its answers.

use std::cell::{Cell, RefCell};
use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use recorder_core::adapters::driven::transcriber::apple::Apple;
use recorder_core::domain::meeting::MeetingCode;
use recorder_core::domain::outbox::Trouble;
use recorder_core::domain::recording::Recording;
use recorder_core::ports::driven::transcriber::{Obstacle, Readiness, Transcriber, TranscriberError};
use tempfile::TempDir;

use super::contract;
use super::listening::talk;
use crate::{track, START};

/// Notes in a folder what it is asked, and has there what it says of each language and what it does to fetch it.
const HELPER: &str = r#"
echo "$2 $3" >> "$1/asked"
case $2 in
  about) cat "$1/$3" ;;
  fetch) . "$1/fetch" ;;
  words)
    if [ -e "$1/gone" ]; then echo 'it is gone' >&2; exit 1; fi
    while count=$(dd bs=4 count=1 2>/dev/null | od -An -tu4 | tr -d ' ') && [ -n "$count" ]; do
      dd bs=2 count="$count" > /dev/null 2>&1
      echo '{"words":[{"start":100,"end":300,"text":"sim"}]}'
    done ;;
esac
"#;

struct Bench {
    dir: TempDir,
    apple: Apple,
}

impl Bench {
    /// One that says this of Portuguese.
    fn new(says: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut apple = Apple::new(dir.path(), dir.path().join("home"));
        let folder = dir.path().to_str().unwrap();
        apple.helper = ["/bin/sh", "-c", HELPER, "helper", folder].map(Into::into).into();
        // The computer that the tests run on may be busy.
        apple.hesitation = Duration::from_secs(30);
        let bench = Self { dir, apple };
        bench.says("pt-BR", says);
        bench
    }

    fn says(&self, language: &str, word: &str) {
        fs::write(self.dir.path().join(language), word).unwrap();
    }

    /// What it does to fetch a language, as a script that has the folder in `$1`.
    fn fetches(self, script: &str) -> Self {
        fs::write(self.dir.path().join("fetch"), script).unwrap();
        self
    }

    fn fetch(&self) -> Result<(), TranscriberError> {
        self.apple.fetch("pt-BR", &|_| true)
    }

    /// What it was asked since the last time.
    fn asked(&self) -> Vec<String> {
        let notes = self.dir.path().join("asked");
        let asked = fs::read_to_string(&notes).unwrap_or_default();
        let _ = fs::remove_file(notes);
        asked.lines().map(String::from).collect()
    }
}

/// One of a talk, in the bench's folder.
fn with_sound(bench: &Bench) -> Recording {
    let mut recording = Recording::begin(MeetingCode::huddle(), String::new(), START);
    let folder = bench.dir.path().join(recording.id.as_str());
    fs::create_dir(&folder).unwrap();
    let sound = track("sound");
    fs::write(folder.join(sound.file_name()), talk()).unwrap();
    recording.tracks.push(sound);
    recording
}

fn until(what: &str, is: impl Fn() -> bool) {
    let start = Instant::now();
    while !is() {
        assert!(start.elapsed() < Duration::from_secs(30), "not within thirty seconds: {what}");
        sleep(Duration::from_millis(5));
    }
}

fn failed(said: &str) -> TranscriberError {
    TranscriberError::Failed(Trouble::Other { said: said.into() })
}

#[test]
fn apple() {
    let bench = Bench::new("lacks\n").fetches(r#"echo 0; echo 40; echo 100; echo ready > "$1/pt-BR""#);
    contract(&bench.apple);
}

#[test]
fn each_word_it_says_of_a_language_is_understood() {
    let says = |word: &str| Bench::new(word).apple.readiness("pt-BR");
    assert_eq!([says("ready\n"), says("lacks\n")], [Readiness::Ready, Readiness::Lacks(None)]);
    let cannot = [says("system\n"), says("computer\n"), says("language\n")];
    assert_eq!(cannot, [Obstacle::System, Obstacle::Computer, Obstacle::Language].map(Readiness::Cannot));
}

#[test]
fn it_is_asked_once_for_each_language() {
    let bench = Bench::new("ready\n");
    bench.says("ja-JP", "language\n");
    for _ in 0..3 {
        assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
        assert_eq!(bench.apple.readiness("ja-JP"), Readiness::Cannot(Obstacle::Language));
    }
    assert_eq!(bench.asked(), ["about pt-BR", "about ja-JP"]);
}

#[test]
fn one_that_falls_over_is_asked_once_more_and_then_left_alone() {
    let bench = Bench::new("");
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Cannot(Obstacle::Computer));
    assert_eq!(bench.asked(), ["about pt-BR"; 2]);
    bench.says("pt-BR", "ready\n");
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Cannot(Obstacle::Computer));
    assert_eq!(bench.asked(), [""; 0]);

    // Nobody distrusts it for ever.
    let mut bench = Bench::new("");
    bench.apple.distrust = Duration::ZERO;
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Cannot(Obstacle::Computer));
    bench.says("pt-BR", "ready\n");
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);

    // It is well again the second time.
    let bench = Bench::new("$");
    let helper = r#"if [ -e "$1/again" ]; then echo ready; else touch "$1/again"; exit 1; fi"#;
    let mut apple = bench.apple;
    apple.helper[2] = helper.into();
    assert_eq!(apple.readiness("pt-BR"), Readiness::Ready);
}

#[test]
fn where_there_is_no_such_program_the_computer_has_no_recogniser() {
    let dir = tempfile::tempdir().unwrap();
    // As it is beside these tests.
    let mut apple = Apple::new(dir.path(), dir.path());
    assert_eq!(apple.helper, [std::env::current_exe().unwrap().with_file_name("kikimimi-speech").into_os_string()]);
    apple.hesitation = Duration::from_secs(30);
    assert_eq!(apple.readiness("pt-BR"), Readiness::Cannot(Obstacle::Computer));
    assert_eq!(apple.fetch("pt-BR", &|_| true), Ok(()), "there is nothing to fetch for it");
}

#[test]
fn whoever_asks_first_waits_a_moment_for_the_answer() {
    let mut bench = Bench::new("ready\n");
    bench.apple.helper[2] = "sleep 0.3; echo ready".into();
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
}

#[test]
fn an_answer_that_takes_long_holds_up_nobody_but_whoever_fetches_the_language() {
    let mut bench = Bench::new("ready\n");
    let slow = HELPER.replace("about)", "about) while [ ! -e \"$1/go\" ]; do sleep 0.02; done;");
    bench.apple.helper[2] = slow.into();
    bench.apple.hesitation = Duration::from_millis(200);
    let began = Instant::now();
    for _ in 0..20 {
        assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Lacks(None), "it can be something to fetch");
    }
    assert!(began.elapsed() < Duration::from_secs(2), "each of them waits as long as the first: {:?}", began.elapsed());
    assert_eq!(bench.apple.fetch("pt-BR", &|_| false), Err(TranscriberError::Stopped), "also while nobody knows");
    let asked = Cell::new(0);
    let hear = |share| {
        asked.set(asked.get() + 1);
        if asked.get() == 3 {
            bench.says("go", "");
        }
        share == 0
    };
    assert_eq!(bench.apple.fetch("pt-BR", &hear), Ok(()));
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
    assert_eq!(bench.asked(), ["about pt-BR"], "it was here all the time");
}

#[test]
fn an_answer_that_comes_when_it_was_asked_again_does_not_count() {
    let mut bench = Bench::new("ready\n");
    let first_is_slow = r#"
        case $2 in
          about)
            if mkdir "$1/first" 2>/dev/null; then
              while [ ! -e "$1/go" ]; do sleep 0.02; done
              echo lacks
              touch "$1/came"
            else
              echo ready
            fi ;;
          *) exit 1 ;;
        esac"#;
    bench.apple.helper[2] = first_is_slow.into();
    bench.apple.hesitation = Duration::from_millis(50);
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Lacks(None), "nobody knows yet");
    let first = bench.dir.path().join("first");
    until("the first one was asked", || first.exists());
    assert!(bench.apple.words(&with_sound(&bench), "pt-BR", &|_| true).is_err());
    bench.apple.hesitation = Duration::from_secs(30);
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
    bench.says("go", "");
    until("the first one answered", || bench.dir.path().join("came").exists());
    sleep(Duration::from_millis(100));
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
}

#[test]
fn one_that_never_answers_is_given_up() {
    let mut bench = Bench::new("ready\n");
    bench.apple.helper[2] = "exec sleep 60".into();
    bench.apple.search = Duration::from_millis(100);
    let began = Instant::now();
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Cannot(Obstacle::Computer));
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
}

#[test]
fn how_much_is_here_is_told_as_it_comes_and_what_means_nothing_is_not() {
    let script = r#"echo 0; echo 40; echo '40 of 1'; echo 30; echo 80; sleep 0.3; echo ready > "$1/pt-BR""#;
    let bench = Bench::new("lacks\n").fetches(script);
    let heard = RefCell::new(Vec::new());
    let hear = |share| {
        heard.borrow_mut().push(share);
        true
    };
    assert_eq!(bench.apple.fetch("pt-BR", &hear), Ok(()));
    let mut heard = heard.into_inner();
    assert!(heard.len() > 5, "it is asked also while nothing comes: {heard:?}");
    heard.dedup();
    assert_eq!(heard, [0, 40, 80]);
    assert_eq!(bench.asked(), ["about pt-BR", "fetch pt-BR", "about pt-BR"]);
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
}

#[test]
fn what_goes_wrong_with_the_fetching_is_told_for_what_it_is() {
    let fetch = |script: &str| Bench::new("lacks\n").fetches(script).fetch().unwrap_err();
    assert_eq!(fetch("echo 'no network' >&2; exit 3"), TranscriberError::Failed(Trouble::Offline));
    assert_eq!(fetch("echo 'no room' >&2; exit 4"), TranscriberError::Failed(Trouble::DiskFull));
    let broken = "echo 12; echo 'the asset is not there' >&2; exit 1";
    assert_eq!(fetch(broken), failed("speech: it ended, exit status: 1: the asset is not there"));
    // It says that it is done, and the language is as far away as before.
    assert_eq!(fetch("echo 100"), failed("speech: macOS fetched the language and does not have it"));
}

#[test]
fn a_fetching_that_gets_no_further_is_given_up() {
    let mut bench = Bench::new("lacks\n").fetches("while echo 7; do sleep 0.05; done");
    bench.apple.silence = Duration::from_millis(400);
    let began = Instant::now();
    let shares = Cell::new(0);
    let hear = |share| {
        shares.set(share);
        began.elapsed() < Duration::from_secs(10)
    };
    assert_eq!(bench.apple.fetch("pt-BR", &hear), Err(failed("speech: macOS did not get any further with it")));
    assert_eq!(shares.get(), 7);
    assert!(began.elapsed() >= Duration::from_millis(400), "{:?}", began.elapsed());
}

#[test]
fn one_that_is_not_wanted_any_more_is_ended() {
    let bench = Bench::new("lacks\n").fetches(r#"echo $$ > "$1/process"; echo 3; exec sleep 60"#);
    let is_wanted = |share| share < 3;
    assert_eq!(bench.apple.fetch("pt-BR", &is_wanted), Err(TranscriberError::Stopped));
    let process: i32 = fs::read_to_string(bench.dir.path().join("process")).unwrap().trim().parse().unwrap();
    // SAFETY: with zero it only looks whether there is such a process.
    assert_eq!(unsafe { libc::kill(process, 0) }, -1, "it goes on");
}

#[test]
fn it_listens_as_every_engine_does_and_is_asked_anew_after_it_went_wrong() {
    let bench = Bench::new("ready\n");
    let recording = with_sound(&bench);
    assert_eq!(bench.apple.readiness("en-US"), Readiness::Cannot(Obstacle::Computer), "nobody said anything of it");
    assert_eq!(bench.asked(), ["about en-US"; 2]);

    let speech = bench.apple.words(&recording, "pt-BR", &|_| true).unwrap();
    assert_eq!((speech.others.len(), speech.user.len()), (2, 1));
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready);
    assert_eq!(bench.asked(), ["words pt-BR", "about pt-BR"]);

    bench.says("pt-BR", "lacks\n");
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Ready, "nobody knows better yet");
    bench.says("gone", "");
    let gone = bench.apple.words(&recording, "pt-BR", &|_| true);
    assert_eq!(gone, Err(failed("speech: it ended, exit status: 1: it is gone")));
    assert_eq!(bench.apple.readiness("pt-BR"), Readiness::Lacks(None));
}
